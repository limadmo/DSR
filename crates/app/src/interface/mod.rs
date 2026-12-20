//! A janela do aplicativo: barra lateral com as páginas e o conteúdo.
//!
//! A interface guarda só o que a pessoa escolheu. Cada mudança vira um
//! [`Comando`] para o serviço, que fala com o controle.
//!
//! Com o ícone na bandeja, a janela começa escondida e fechar a janela só a
//! esconde: o serviço segue rodando até a pessoa escolher "Sair" no menu do
//! ícone.
//!
//! A janela só se redesenha quando algo que ela mostra muda (issue 47). O
//! serviço diz o que mudou ([`Mudanca`]) e [`quadro_do_aviso`] decide se
//! vale um quadro; o que se move sozinho na tela pede os próprios quadros.
//! Em segundo plano os enfeites param ([`desenho::animar_enfeite`]) e o que
//! segue o controle ao vivo cai para 10 quadros por segundo
//! ([`desenho::animar_ao_vivo`]).

mod gatilhos;
mod guardados;
mod paginas;

use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use eframe::egui::{self, Align2, Color32, FontId, RichText, ViewportCommand, pos2};

use ds_nucleo::Transporte;
use ds_nucleo::entrada::EstadoDaBateria;
use ds_nucleo::toque::Ajustes;

use crate::bandeja::{Bandeja, Pedido};
use crate::controle3d;
use crate::desenho::{self, Rastros};
use crate::icones::Icone;
use crate::inicio;
use crate::instancia;
use crate::sensores;
use crate::servico::{Audio, Comando, Conexao, Desejado, Estado, Mudanca, Servico, teclas_mudaram};
use crate::tema::{self, Tema};

use gatilhos::EscolhaDeGatilho;
use guardados::Guardados;

/// Largura da barra lateral.
const LARGURA_DA_LATERAL: f32 = 228.0;
/// Margem de dentro da barra lateral.
const MARGEM_DA_LATERAL: i8 = 14;
/// Menor passo dos itens da barra lateral, quando falta altura.
const MENOR_PASSO_DO_ITEM: f32 = 34.0;
/// Margem do conteúdo das páginas. A da direita fica dentro da rolagem, e a
/// barra fina de rolagem é desenhada sobre ela.
const MARGEM_DO_CONTEUDO: i8 = 30;
/// Vão entre a barra fina de rolagem e a borda da janela.
const FOLGA_DA_BARRA: i8 = 6;
/// Por quanto tempo a barra de rolagem fica à vista depois de rolar, em
/// segundos, e quanto leva para sumir.
const BARRA_A_VISTA: f64 = 0.9;
const BARRA_SUMINDO: f64 = 0.4;
/// Intervalo entre quadros quando algo na tela se anima sozinho.
const QUADRO_DA_ANIMACAO: Duration = Duration::from_millis(33);
/// Depois que uma tecla, um analógico ou um toque muda, por quanto tempo a
/// janela segue desenhando cada quadro, em segundos: o movimento sai liso e
/// os rastros têm tempo de se desfazer.
const CAUDA_DO_USO: f64 = 0.75;

/// Um aviso do serviço vale um quadro? Devolve em quanto tempo o quadro deve
/// sair, ou `None` se o aviso não muda nada que apareça.
///
/// A situação (conexão, bateria, mudo) vale sempre e na hora, porque a
/// bandeja também a mostra. As teclas só valem com a janela à vista: na hora
/// com ela em foco, e sem pressa em segundo plano, onde ela pode estar atrás
/// de um jogo em tela cheia.
fn quadro_do_aviso(mudanca: Mudanca, a_vista: bool, em_foco: bool) -> Option<Duration> {
    match mudanca {
        Mudanca::Situacao => Some(Duration::ZERO),
        Mudanca::Teclas if !a_vista => None,
        Mudanca::Teclas if em_foco => Some(Duration::ZERO),
        Mudanca::Teclas => Some(desenho::QUADRO_EM_SEGUNDO_PLANO),
    }
}

/// Tamanho da janela ao abrir, em pontos.
const TAMANHO_DA_JANELA: egui::Vec2 = egui::vec2(1040.0, 720.0);
/// Menor tamanho que a janela aceita, em pontos.
const MENOR_JANELA: egui::Vec2 = egui::vec2(760.0, 520.0);

/// A janela começa só na bandeja, a menos que peçam `--janela`.
fn comeca_na_bandeja(argumentos: &[String]) -> bool {
    !argumentos.iter().any(|a| a == "--janela")
}

/// Como criar a janela.
///
/// Para começar na bandeja, ela nasce com um pixel e sem moldura: o eframe a
/// mostra depois do primeiro quadro, sem opção de evitar, e assim o que
/// aparece por esse instante é invisível. No primeiro quadro ela se esconde e
/// ganha moldura, tamanho e posição ([`arrumar_a_janela`]).
pub fn janela(argumentos: &[String]) -> egui::ViewportBuilder {
    let janela = egui::ViewportBuilder::default()
        .with_title("DSR")
        .with_app_id("dsr")
        .with_icon(Arc::new(crate::bandeja::icone_da_janela()));
    if comeca_na_bandeja(argumentos) {
        janela
            .with_decorations(false)
            .with_inner_size([1.0, 1.0])
            .with_min_inner_size([1.0, 1.0])
    } else {
        janela
            .with_inner_size(TAMANHO_DA_JANELA)
            .with_min_inner_size(MENOR_JANELA)
    }
}

/// Dá à janela que nasceu com um pixel a moldura, o tamanho e o lugar de
/// verdade: no meio da tela, como o eframe faria.
fn arrumar_a_janela(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::Decorations(true));
    ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MENOR_JANELA));
    ctx.send_viewport_cmd(ViewportCommand::InnerSize(TAMANHO_DA_JANELA));
    if let Some(tela) = ctx.input(|i| i.viewport().monitor_size) {
        let canto = ((tela - TAMANHO_DA_JANELA) * 0.5).max(egui::Vec2::ZERO);
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(canto.to_pos2()));
    }
}

/// As páginas da barra lateral.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pagina {
    Controle,
    Luz,
    Gatilhos,
    Touchpad,
    Sensores,
    Audio,
    Temas,
    Configuracoes,
    Sobre,
}

impl Pagina {
    const TODAS: [Self; 9] = [
        Self::Controle,
        Self::Luz,
        Self::Gatilhos,
        Self::Touchpad,
        Self::Sensores,
        Self::Audio,
        Self::Temas,
        Self::Configuracoes,
        Self::Sobre,
    ];

    const fn icone(self) -> Icone {
        match self {
            Self::Controle => Icone::Controle,
            Self::Luz => Icone::Luz,
            Self::Gatilhos => Icone::Gatilhos,
            Self::Touchpad => Icone::Touchpad,
            Self::Sensores => Icone::Sensores,
            Self::Audio => Icone::Audio,
            Self::Temas => Icone::Temas,
            Self::Configuracoes => Icone::Configuracoes,
            Self::Sobre => Icone::Sobre,
        }
    }

    const fn nome(self) -> &'static str {
        match self {
            Self::Controle => "Controle",
            Self::Luz => "Luz",
            Self::Gatilhos => "Gatilhos",
            Self::Touchpad => "Touchpad",
            Self::Sensores => "Sensores",
            Self::Audio => "Áudio",
            Self::Temas => "Temas",
            Self::Configuracoes => "Configurações",
            Self::Sobre => "Sobre",
        }
    }
}

/// O aplicativo inteiro.
pub struct Aplicativo {
    servico: Servico,
    pagina: Pagina,
    tema: Tema,
    desejado: Desejado,
    gatilhos: [EscolhaDeGatilho; 2],
    audio: Audio,
    mouse_ligado: bool,
    ajustes_do_mouse: Ajustes,
    rastros: Rastros,
    /// Sequência e marca de tempo do último estado posto nos rastros.
    ultimo_estado_visto: Option<(u8, u32)>,
    /// O estado em que as teclas mudaram pela última vez, e até quando a
    /// janela segue desenhando cada quadro por causa disso (relógio da
    /// interface).
    teclas_vistas: Option<ds_nucleo::entrada::Entrada>,
    em_uso_ate: f64,
    /// Até quando o desenho treme (relógio da interface).
    vibrando_ate: f64,
    /// Lado do teste de vibração: -1 esquerdo, 1 direito, 0 os dois.
    lado_da_vibracao: f32,
    /// O controle em 3D.
    vista3d: controle3d::Vista,
    /// Leituras dos sensores dos últimos segundos, para o gráfico.
    historico_dos_sensores: sensores::Historico,
    /// Ícone na bandeja. Sem ele, a janela fica sempre à vista e fechar
    /// encerra o aplicativo, como antes.
    bandeja: Option<Bandeja>,
    /// Por que o ícone da bandeja não apareceu.
    aviso_da_bandeja: Option<String>,
    /// Modo demonstração: nada do sistema é tocado.
    demonstracao: bool,
    /// O aplicativo abre sozinho ao entrar no sistema.
    com_o_sistema: bool,
    /// Por que não deu para ler ou mudar o começo com o sistema.
    aviso_do_inicio: Option<String>,
    /// Pedidos do ícone da bandeja e de cópias do aplicativo abertas depois.
    pedidos: mpsc::Receiver<Pedido>,
    /// A janela está fora da bandeja. Escondida, ela não é desenhada.
    janela_visivel: Arc<AtomicBool>,
    /// A janela está fora da bandeja e não está minimizada: só assim as
    /// teclas do controle valem um quadro. O serviço lê daqui.
    a_vista: Arc<AtomicBool>,
    /// Ainda não passou o primeiro quadro.
    primeiro_quadro: bool,
    /// A janela nasceu com um pixel, para começar na bandeja sem piscar.
    nasceu_minuscula: bool,
    /// A pessoa escolheu "Sair": o próximo fechamento encerra de vez.
    saindo: bool,
    /// Fechar a janela deixa o aplicativo na bandeja (chave da página
    /// Configurações). Desligada, fechar encerra.
    manter_na_bandeja: bool,
    /// Problema ao guardar a escolha da chave acima.
    aviso_da_escolha_da_bandeja: Option<String>,
    /// Deslocamento da página e quando ele mudou pela última vez (relógio da
    /// interface), para mostrar a barra de rolagem só depois de rolar.
    ultima_rolagem: (f32, f64),
    /// Ajustes como estão no arquivo (issue 26).
    guardados: Guardados,
    /// Quando gravar os ajustes que mudaram (relógio da interface). Espera um
    /// pouco, para não gravar a cada passo de um deslizante.
    gravar_em: Option<f64>,
    /// Problema ao ler ou gravar os ajustes.
    aviso_dos_ajustes: Option<String>,
    /// Trocas de mudo pelo botão do controle que a interface já acompanhou.
    apertos_do_mudo_vistos: u32,
    /// Quedas com o medidor de voz ligado que a interface já acompanhou.
    quedas_com_o_medidor_vistas: u32,
    /// O medidor foi desligado por uma queda do controle.
    aviso_do_medidor: bool,
    /// Quando se olhou se a Steam estava aberta (relógio da interface), e a
    /// resposta.
    steam_aberta: (f64, bool),
}

impl Aplicativo {
    /// Aplica o tema, põe o ícone na bandeja e começa o serviço do controle.
    ///
    /// Argumentos aceitos: `--demonstracao` (controle de mentira, sem HID),
    /// `--janela` (começa com a janela à vista, em vez de só na bandeja),
    /// `--tema=PS5` e `--pagina=Luz` (nomes como aparecem na tela).
    ///
    /// `escuta` é a porta da cópia única: por ela chegam os pedidos das
    /// cópias abertas depois desta.
    ///
    /// # Errors
    ///
    /// O sistema não deixou criar a thread do serviço.
    pub fn novo(
        cc: &eframe::CreationContext<'_>,
        argumentos: &[String],
        escuta: Option<TcpListener>,
    ) -> std::io::Result<Self> {
        let demonstracao = argumentos.iter().any(|a| a == "--demonstracao");
        // Os ajustes da última vez (issue 26). Antes de ler, traz o que ficou
        // guardado com o nome antigo do aplicativo (issue 48). Na demonstração,
        // nada é lido nem trazido.
        let (guardados, aviso_dos_ajustes) = if demonstracao {
            (Guardados::default(), None)
        } else {
            let aviso_do_nome_antigo = inicio::trazer_do_nome_antigo().err();
            match Guardados::ler() {
                Ok(guardados) => (guardados, aviso_do_nome_antigo),
                Err(erro) => (Guardados::default(), Some(erro)),
            }
        };
        let comecar_a_vista = !comeca_na_bandeja(argumentos);
        let valor = |chave: &str| {
            argumentos
                .iter()
                .find_map(|a| a.strip_prefix(chave)?.strip_prefix('='))
        };
        let tema = valor("--tema")
            .and_then(|nome| {
                Tema::TODOS
                    .into_iter()
                    .find(|t| t.nome().eq_ignore_ascii_case(nome))
            })
            .unwrap_or(guardados.tema);
        let pagina = valor("--pagina")
            .and_then(|nome| {
                Pagina::TODAS
                    .into_iter()
                    .find(|p| p.nome().eq_ignore_ascii_case(nome))
            })
            .unwrap_or(Pagina::Controle);
        tema::aplicar(&cc.egui_ctx, tema);

        let (envio, pedidos) = mpsc::channel();
        // Na primeira abertura, liga o começo com o sistema (padrão: ligado).
        // Na demonstração, a chave só existe na tela.
        let (com_o_sistema, aviso_do_inicio) = if demonstracao {
            (true, None)
        } else {
            match inicio::preparar() {
                Ok(ligado) => (ligado, None),
                Err(erro) => (false, Some(erro)),
            }
        };
        let (bandeja, aviso_da_bandeja) = match Bandeja::nova(&cc.egui_ctx, envio.clone()) {
            Ok(bandeja) => (Some(bandeja), None),
            Err(erro) => (None, Some(erro)),
        };
        // Com o ícone na bandeja, a janela começa escondida.
        let janela_visivel = Arc::new(AtomicBool::new(bandeja.is_none() || comecar_a_vista));
        let a_vista = Arc::new(AtomicBool::new(janela_visivel.load(Ordering::Relaxed)));
        if let Some(escuta) = escuta {
            let ctx = cc.egui_ctx.clone();
            let atendida = instancia::atender(escuta, move |pedido| {
                let _ = envio.send(pedido);
                ctx.request_repaint();
            });
            // Sem a thread, as cópias abertas depois só não acham esta.
            drop(atendida);
        }

        let ctx = cc.egui_ctx.clone();
        let vista = Arc::clone(&a_vista);
        let desejado = guardados.desejado();
        let servico = Servico::iniciar(desejado, demonstracao, move |mudanca| {
            let a_vista = vista.load(Ordering::Relaxed);
            let em_foco = ctx.input(|i| i.focused);
            if let Some(espera) = quadro_do_aviso(mudanca, a_vista, em_foco) {
                ctx.request_repaint_after(espera);
            }
        })?;
        let aplicativo = Self {
            servico,
            pagina,
            tema,
            desejado,
            gatilhos: guardados.gatilhos,
            audio: guardados.audio.unwrap_or(guardados::AUDIO_PADRAO),
            mouse_ligado: guardados.mouse_ligado,
            ajustes_do_mouse: guardados.ajustes_do_mouse,
            rastros: Rastros::default(),
            ultimo_estado_visto: None,
            teclas_vistas: None,
            em_uso_ate: f64::NEG_INFINITY,
            vibrando_ate: 0.0,
            lado_da_vibracao: 0.0,
            vista3d: controle3d::Vista::nova(cc),
            historico_dos_sensores: sensores::Historico::default(),
            bandeja,
            aviso_da_bandeja,
            demonstracao,
            com_o_sistema,
            aviso_do_inicio,
            pedidos,
            janela_visivel,
            a_vista,
            primeiro_quadro: true,
            nasceu_minuscula: !comecar_a_vista,
            saindo: false,
            manter_na_bandeja: demonstracao || crate::preferencias::manter_na_bandeja(),
            aviso_da_escolha_da_bandeja: None,
            ultima_rolagem: (0.0, f64::NEG_INFINITY),
            guardados,
            gravar_em: None,
            aviso_dos_ajustes,
            apertos_do_mudo_vistos: 0,
            quedas_com_o_medidor_vistas: 0,
            aviso_do_medidor: false,
            steam_aberta: (f64::NEG_INFINITY, false),
        };
        // O mouse ligado da última vez já começa ligado.
        if aplicativo.mouse_ligado {
            aplicativo.aplicar_mouse();
        }
        Ok(aplicativo)
    }

    /// Traz a janela de volta da bandeja.
    fn mostrar_janela(&self, ctx: &egui::Context) {
        self.janela_visivel.store(true, Ordering::Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    /// Esconde a janela; o aplicativo segue na bandeja.
    fn esconder_janela(&self, ctx: &egui::Context) {
        self.janela_visivel.store(false, Ordering::Relaxed);
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    /// Manda ao serviço o que o controle deve refletir.
    fn aplicar(&self) {
        self.servico.enviar(Comando::Aplicar(self.desejado));
    }

    /// Acompanha o botão de mudo do controle. O serviço já trocou o mudo e
    /// a luz na hora; aqui a interface troca o seu lado, para mostrar e
    /// guardar, e confirma com o serviço.
    /// Acompanha as quedas do controle com o medidor de voz ligado: o
    /// serviço já desligou o medidor; aqui a chave da interface desliga junto
    /// e o aviso aparece.
    fn acompanhar_o_medidor(&mut self) {
        let quedas = self.servico.estado().quedas_com_o_medidor;
        if quedas != self.quedas_com_o_medidor_vistas {
            self.quedas_com_o_medidor_vistas = quedas;
            self.desejado.medidor_de_voz = false;
            self.aviso_do_medidor = true;
        }
    }

    fn acompanhar_o_mudo(&mut self) {
        let apertos = self.servico.estado().apertos_do_mudo;
        let novos = apertos.wrapping_sub(self.apertos_do_mudo_vistos);
        self.apertos_do_mudo_vistos = apertos;
        if novos % 2 == 1 {
            self.desejado.microfone_no_mudo = !self.desejado.microfone_no_mudo;
            self.aplicar();
        }
    }

    /// Os ajustes como estão agora na interface.
    fn ajustes_agora(&self) -> Guardados {
        Guardados {
            tema: self.tema,
            luz: self.desejado.luz,
            leds_de_jogador: self.desejado.leds_de_jogador,
            microfone_no_mudo: self.desejado.microfone_no_mudo,
            gatilhos: self.gatilhos,
            audio: self.desejado.audio,
            som_do_pc: self.desejado.som_do_pc,
            para_jogos: self.desejado.para_jogos,
            mouse_ligado: self.mouse_ligado,
            ajustes_do_mouse: self.ajustes_do_mouse,
        }
    }

    /// Grava os ajustes que mudaram, meio segundo depois da primeira mudança
    /// ainda não gravada. Na demonstração, nada é gravado. Ao fechar, o
    /// [`eframe::App::on_exit`] grava o que faltar.
    fn guardar_quando_mudar(&mut self, ctx: &egui::Context) {
        const ESPERA: f64 = 0.5;
        if self.demonstracao {
            return;
        }
        let ajustes = self.ajustes_agora();
        if ajustes == self.guardados {
            self.gravar_em = None;
            return;
        }
        let agora = ctx.input(|i| i.time);
        let quando = *self.gravar_em.get_or_insert(agora + ESPERA);
        if agora >= quando {
            self.aviso_dos_ajustes = ajustes.gravar().err();
            // Mesmo com erro, não insiste a cada quadro: tenta de novo na
            // próxima mudança.
            self.guardados = ajustes;
            self.gravar_em = None;
        } else {
            ctx.request_repaint_after(Duration::from_secs_f64(quando - agora));
        }
    }

    /// Manda ao serviço o estado do mouse.
    fn aplicar_mouse(&self) {
        self.servico.enviar(Comando::Mouse {
            ligado: self.mouse_ligado,
            ajustes: self.ajustes_do_mouse,
        });
    }

    /// Cor da barra de luz agora, como o controle mostra. Pede o próximo
    /// quadro quando a luz se anima.
    fn cor_da_luz(&self, ui: &egui::Ui, estado: &Estado) -> Color32 {
        let luz = self.desejado.luz;
        if luz.efeito.animado() {
            desenho::animar_medidor(ui.ctx());
        }
        let bateria = estado
            .entrada
            .as_ref()
            .map_or(100, |e| e.bateria.percentual.min(100));
        let cor = luz.cor_em(ui.input(|i| i.time), bateria);
        Color32::from_rgb(cor.vermelho, cor.verde, cor.azul)
    }

    /// Acompanha o estado novo: rastros dos dedos no touchpad e, quando as
    /// teclas mudam, a marca de que o controle está em uso em `agora`.
    fn acompanhar(&mut self, estado: &Estado, agora: f64) {
        let Some(entrada) = estado.entrada.as_ref() else {
            self.rastros.atualizar(None);
            self.ultimo_estado_visto = None;
            self.teclas_vistas = None;
            return;
        };
        if self
            .teclas_vistas
            .as_ref()
            .is_none_or(|antes| teclas_mudaram(antes, entrada))
        {
            self.teclas_vistas = Some(*entrada);
            self.em_uso_ate = agora + CAUDA_DO_USO;
        }
        let marca = (entrada.sequencia, entrada.marca_de_tempo_dos_sensores);
        if self.ultimo_estado_visto == Some(marca) {
            return;
        }
        self.ultimo_estado_visto = Some(marca);
        self.rastros.atualizar(Some(entrada));
    }

    fn lateral(&mut self, ui: &mut egui::Ui, estado: &Estado) {
        let p = tema::paleta(ui);
        egui::Panel::bottom("situacao")
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new())
            .show(ui, |ui| situacao(ui, estado));
        ui.add_space(10.0);
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::hover());
        let pintor = ui.painter();
        tema::brilho(
            pintor,
            pos2(rect.left() + 30.0, rect.center().y),
            60.0,
            p.destaque,
            0.35,
        );
        let galeria =
            pintor.layout_no_wrap("DS".to_owned(), FontId::proportional(24.0), p.destaque);
        let largura_do_ds = galeria.size().x;
        pintor.galley(
            pos2(rect.left() + 6.0, rect.center().y - galeria.size().y / 2.0),
            galeria,
            p.destaque,
        );
        pintor.text(
            pos2(rect.left() + 8.0 + largura_do_ds, rect.center().y),
            Align2::LEFT_CENTER,
            "R",
            FontId::proportional(24.0),
            p.texto,
        );
        // Com folga, subtítulo e itens no passo cheio. Com pouca altura, o
        // subtítulo sai e os itens encolhem até as páginas todas caberem acima
        // do cartão do controle; no tamanho mínimo da janela elas cabem.
        let espaco = ui.spacing().item_spacing.y;
        let paginas = Pagina::TODAS.len() as f32;
        let subtitulo = ui.text_style_height(&egui::TextStyle::Small) + espaco + 22.0;
        let com_folga = subtitulo + paginas * desenho::PASSO_DO_ITEM <= ui.available_height();
        if com_folga {
            ui.label(
                RichText::new("   seu DualSense no PC")
                    .small()
                    .color(p.texto_fraco),
            );
            ui.add_space(22.0);
        } else {
            ui.add_space(4.0);
        }
        let passo = if com_folga {
            desenho::PASSO_DO_ITEM
        } else {
            ((ui.available_height() - 4.0) / paginas)
                .clamp(MENOR_PASSO_DO_ITEM, desenho::PASSO_DO_ITEM)
        };
        // Se nem assim couber (letra muito grande, por exemplo), a lista rola,
        // sem barra à vista.
        egui::ScrollArea::vertical()
            .id_salt("paginas")
            .auto_shrink(false)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                // O brilho do item escolhido pode ocupar a margem da barra; só
                // em cima e embaixo o corte da rolagem vale.
                let margem = f32::from(MARGEM_DA_LATERAL);
                ui.set_clip_rect(ui.clip_rect().expand2(egui::vec2(margem, 0.0)));
                ui.spacing_mut().item_spacing.y = 0.0;
                for pagina in Pagina::TODAS {
                    if desenho::item_de_navegacao(
                        ui,
                        pagina.icone(),
                        pagina.nome(),
                        self.pagina == pagina,
                        passo,
                    )
                    .clicked()
                    {
                        self.pagina = pagina;
                    }
                }
            });
    }
}

/// Resumo da conexão no pé da barra lateral.
fn situacao(ui: &mut egui::Ui, estado: &Estado) {
    let p = tema::paleta(ui);
    egui::Frame::new()
        .fill(p.cartao.gamma_multiply(0.8))
        .stroke(egui::Stroke::new(1.0, p.borda))
        .corner_radius(14)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            match &estado.conexao {
                Conexao::Conectado(aparelho) => {
                    ui.horizontal(|ui| {
                        desenho::ponto(ui, tema::VERDE, false);
                        ui.label(RichText::new(aparelho.nome).strong());
                    });
                    let via = if aparelho.imaginario {
                        "demonstração"
                    } else {
                        nome_do_transporte(aparelho.transporte)
                    };
                    egui::Sides::new().show(
                        ui,
                        |ui| {
                            ui.label(RichText::new(via).small().color(p.texto_fraco));
                        },
                        |ui| {
                            if let Some(entrada) = &estado.entrada {
                                let percentual = entrada.bateria.percentual.min(100);
                                desenho::bateria(ui, percentual);
                                ui.label(RichText::new(format!("{percentual}%")).small());
                            }
                        },
                    );
                }
                Conexao::Procurando => {
                    ui.horizontal(|ui| {
                        desenho::ponto(ui, tema::AMBAR, true);
                        ui.label("Procurando o controle");
                    });
                }
                Conexao::SemHid(_) => {
                    ui.horizontal(|ui| {
                        desenho::ponto(ui, tema::VERMELHO, false);
                        ui.label("HID indisponível");
                    });
                }
            }
        });
}

const fn nome_do_transporte(transporte: Transporte) -> &'static str {
    match transporte {
        Transporte::Usb => "USB",
        Transporte::Bluetooth => "Bluetooth",
    }
}

const fn nome_do_estado_da_bateria(estado: EstadoDaBateria) -> &'static str {
    match estado {
        EstadoDaBateria::Descarregando => "em uso",
        EstadoDaBateria::Carregando => "carregando",
        EstadoDaBateria::Cheia => "cheia",
        EstadoDaBateria::ForaDaFaixa => "fora da temperatura de carga",
        EstadoDaBateria::Desconhecido => "estado desconhecido",
    }
}

/// Quanto a barra de rolagem aparece, de 0 a 1, `desde` segundos depois da
/// última rolagem.
fn barra_a_vista(desde: f64) -> f32 {
    let sumindo = (desde - BARRA_A_VISTA) / BARRA_SUMINDO;
    (1.0 - sumindo.clamp(0.0, 1.0)) as f32
}

/// Barra de rolagem flutuante e fina sobre a margem do conteúdo. Parada, ela
/// some; `a_vista` a acende depois de rolar. Com o ponteiro em cima, ela
/// engrossa para dar para arrastar.
fn estilo_da_rolagem(a_vista: f32) -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        bar_width: 8.0,
        floating_width: 4.0,
        bar_inner_margin: 0.0,
        dormant_background_opacity: 0.0,
        dormant_handle_opacity: 0.6 * a_vista,
        active_background_opacity: 0.0,
        active_handle_opacity: 0.6 * a_vista,
        interact_background_opacity: 0.15,
        interact_handle_opacity: 0.85,
        ..egui::style::ScrollStyle::floating()
    }
}

/// Se há controle e a dica do ícone da bandeja.
fn situacao_na_bandeja(estado: &Estado) -> (bool, String) {
    match &estado.conexao {
        Conexao::Conectado(aparelho) => {
            let como = if aparelho.imaginario {
                "demonstração".to_owned()
            } else {
                format!("por {}", nome_do_transporte(aparelho.transporte))
            };
            let bateria = estado
                .entrada
                .as_ref()
                .map(|e| format!(", bateria {}%", e.bateria.percentual.min(100)))
                .unwrap_or_default();
            (true, format!("DSR\n{} ({como}){bateria}", aparelho.nome))
        }
        Conexao::Procurando => (false, "DSR\nProcurando o controle".to_owned()),
        Conexao::SemHid(_) => (false, "DSR\nSem acesso ao controle".to_owned()),
    }
}

impl eframe::App for Aplicativo {
    /// Roda sempre, até com a janela escondida: atende a bandeja e as outras
    /// cópias do aplicativo, e troca o fechar da janela por esconder.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // O eframe mostra a janela depois do primeiro quadro, sem perguntar.
        // Na bandeja, ela nasce com um pixel e sem moldura (ver [`janela`]),
        // então ninguém a vê; aqui ela se esconde e ganha o tamanho de verdade.
        if std::mem::take(&mut self.primeiro_quadro) {
            if !self.janela_visivel.load(Ordering::Relaxed) {
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
            if self.nasceu_minuscula {
                arrumar_a_janela(ctx);
            }
        }
        while let Ok(pedido) = self.pedidos.try_recv() {
            match pedido {
                Pedido::Abrir => self.mostrar_janela(ctx),
                Pedido::Sair => {
                    self.saindo = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    ctx.request_repaint();
                }
            }
        }
        if self.bandeja.is_some()
            && self.manter_na_bandeja
            && !self.saindo
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.esconder_janela(ctx);
        }
        self.acompanhar_o_mudo();
        self.acompanhar_o_medidor();
        if let Some(bandeja) = &mut self.bandeja {
            let (conectado, dica) = situacao_na_bandeja(&self.servico.estado());
            bandeja.mostrar(conectado, &dica);
        }
        self.guardar_quando_mudar(ctx);
        // Minimizada, a janela também não é desenhada: as teclas do controle
        // não precisam acordá-la.
        let minimizada = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        self.a_vista.store(
            self.janela_visivel.load(Ordering::Relaxed) && !minimizada,
            Ordering::Relaxed,
        );
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Escondida, a janela não é desenhada. No Windows o eframe não sabe
        // que ela está escondida e seguiria desenhando o controle em 3D.
        if !self.janela_visivel.load(Ordering::Relaxed) {
            return;
        }
        let estado = self.servico.estado();
        let agora = ui.input(|i| i.time);
        self.acompanhar(&estado, agora);
        // Com o controle em uso e a janela em foco, cada quadro da tela: o
        // serviço avisa das teclas no máximo 30 vezes por segundo, e a tela
        // mostra mais.
        if agora < self.em_uso_ate {
            desenho::animar_ao_vivo(ui.ctx());
        }
        let p = tema::paleta(ui);
        tema::pintar_fundo(ui.painter(), ui.max_rect(), &p);
        egui::Panel::left("navegacao")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(LARGURA_DA_LATERAL)
            .frame(
                egui::Frame::new()
                    .fill(p.lateral.gamma_multiply(if p.escura { 0.82 } else { 0.9 }))
                    .stroke(egui::Stroke::new(1.0, p.borda))
                    .inner_margin(egui::Margin::same(MARGEM_DA_LATERAL)),
            )
            .show(ui, |ui| self.lateral(ui, &estado));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: MARGEM_DO_CONTEUDO,
                right: FOLGA_DA_BARRA,
                top: 22,
                bottom: 22,
            }))
            .show(ui, |ui| {
                // Barra de rolagem fina, só depois de rolar ou com o ponteiro
                // sobre ela, desenhada na margem direita: não toma espaço.
                let agora = ui.input(|i| i.time);
                let a_vista = barra_a_vista(agora - self.ultima_rolagem.1);
                if a_vista > 0.0 {
                    ui.ctx().request_repaint_after(QUADRO_DA_ANIMACAO);
                }
                ui.spacing_mut().scroll = estilo_da_rolagem(a_vista);
                let saida = egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .content_margin(egui::Margin {
                        right: MARGEM_DO_CONTEUDO - FOLGA_DA_BARRA,
                        ..egui::Margin::ZERO
                    })
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width().min(900.0));
                        match self.pagina {
                            Pagina::Controle => self.pagina_controle(ui, &estado),
                            Pagina::Luz => self.pagina_luz(ui, &estado),
                            Pagina::Gatilhos => self.pagina_gatilhos(ui, &estado),
                            Pagina::Touchpad => self.pagina_touchpad(ui, &estado),
                            Pagina::Sensores => self.pagina_sensores(ui, &estado),
                            Pagina::Audio => self.pagina_audio(ui, &estado),
                            Pagina::Temas => self.pagina_temas(ui),
                            Pagina::Configuracoes => self.pagina_configuracoes(ui, &estado),
                            Pagina::Sobre => self.pagina_sobre(ui),
                        }
                    });
                let deslocamento = saida.state.clamped_offset().y;
                if (deslocamento - self.ultima_rolagem.0).abs() > 0.5 {
                    self.ultima_rolagem = (deslocamento, agora);
                    ui.ctx().request_repaint();
                }
            });
    }

    fn on_exit(&mut self) {
        // O que mudou no último meio segundo ainda não foi gravado.
        if !self.demonstracao && self.ajustes_agora() != self.guardados {
            self.aviso_dos_ajustes = self.ajustes_agora().gravar().err();
        }
        self.servico.encerrar();
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn escondida_a_janela_so_acorda_com_o_que_a_bandeja_mostra() {
        for em_foco in [false, true] {
            assert_eq!(
                quadro_do_aviso(Mudanca::Situacao, false, em_foco),
                Some(Duration::ZERO)
            );
            assert_eq!(quadro_do_aviso(Mudanca::Teclas, false, em_foco), None);
        }
    }

    #[test]
    fn a_vista_as_teclas_saem_na_hora_em_foco_e_sem_pressa_em_segundo_plano() {
        assert_eq!(
            quadro_do_aviso(Mudanca::Teclas, true, true),
            Some(Duration::ZERO)
        );
        assert_eq!(
            quadro_do_aviso(Mudanca::Teclas, true, false),
            Some(desenho::QUADRO_EM_SEGUNDO_PLANO)
        );
        // A situação não espera nem em segundo plano.
        assert_eq!(
            quadro_do_aviso(Mudanca::Situacao, true, false),
            Some(Duration::ZERO)
        );
    }
}
