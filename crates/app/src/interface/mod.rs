//! A janela do aplicativo: a situação do controle no alto, a página no meio
//! e, no pé, as teclas do controle que navegam.
//!
//! A janela é feita para a TV, com o DualSense na mão (issue 56): começa na
//! página Início, o direcional anda pelo foco, ✕ escolhe, ○ volta à tela
//! anterior com o foco onde estava, △ vai ao início e □ abre o menu rápido
//! ([`navegacao`]). O teclado faz o mesmo com as setas, Enter, Esc, Home e
//! Q, e o mouse segue valendo. Numa janela grande tudo cresce junto
//! ([`ampliacao`]), para dar para ler do sofá; numa pequena, na mesa, fica
//! compacto.
//!
//! A interface é um processo à parte, que só existe enquanto a janela está
//! aberta (issue 51). Quem a abre é o residente ([`crate::residente`]), que
//! fica com o controle, os ajustes e a bandeja. A interface não fala com o
//! controle nem grava os ajustes: ela mostra o estado que o residente manda e
//! diz a ele o que a pessoa escolheu, pela [`Ligacao`]. Fechar a janela
//! encerra só este processo; o residente segue na bandeja até a pessoa
//! escolher "Sair" no menu do ícone.
//!
//! A janela só se redesenha quando algo que ela mostra muda (issue 47). O
//! serviço diz o que mudou ([`Mudanca`]) e [`quadro_do_aviso`] decide se
//! vale um quadro; o que se move sozinho na tela pede os próprios quadros.
//! A cada quadro desenhado a janela pede ao residente o estado mais novo, e
//! é assim que as páginas ao vivo se atualizam.
//! Em segundo plano os enfeites param ([`desenho::animar_enfeite`]) e o que
//! segue o controle ao vivo cai para 10 quadros por segundo
//! ([`desenho::animar_ao_vivo`]).

pub mod aviso;
mod cena;
mod congelado;
mod ligacao;
mod monitores;
mod navegacao;
mod paginas;
mod refazer;

use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Color32, RichText, ViewportCommand};

use ds_nucleo::entrada::EstadoDaBateria;
use ds_nucleo::toque::Ajustes;

use crate::canal::{Escolhido, Ola, ParaOResidente};
use crate::controle3d;
use crate::desenho::{self, Rastros, TeclaDeFace};
use crate::gatilhos::EscolhaDeGatilho;
use crate::guardados::{self, Guardados};
use crate::icones::Icone;
use crate::idioma::{self, Idioma, Textos, com, t};
use crate::inicio;
use crate::preferencias::{self, Modo};
use crate::sensores;
use crate::servico::{
    Audio, Conexao, Desejado, Estado, Mudanca, nome_do_transporte, teclas_mudaram,
};
use crate::sistema::TEM_MONITORES;
use crate::tema::{self, Tema};

pub use ligacao::Ligacao;
use ligacao::Recado;
use navegacao::{Comando, Direcao};
pub use refazer::{Lugar, NaJanela};

/// Menor margem do conteúdo das páginas. A da direita fica dentro da
/// rolagem, e a barra fina de rolagem é desenhada sobre ela.
const MARGEM_DO_CONTEUDO: f32 = 30.0;
/// Largura da barra lateral, à esquerda.
const LARGURA_DA_LATERAL: f32 = 232.0;
/// Margem de dentro da barra lateral.
const MARGEM_DA_LATERAL: i8 = 14;
/// Menor passo de um item da barra lateral, com a janela baixa.
const MENOR_PASSO_DO_ITEM: f32 = 32.0;
/// Maior largura do conteúdo das páginas. Numa janela mais larga, ele fica
/// no meio.
const LARGURA_DO_CONTEUDO: f32 = 1100.0;
/// Quantas telas o caminho de volta guarda.
const MAIOR_HISTORICO: usize = 32;
/// Até quanto a janela amplia o que mostra, e de quanto em quanto.
const MAIOR_AMPLIACAO: f32 = 2.0;
const PASSO_DA_AMPLIACAO: f32 = 0.05;
/// Quanto o modo TV amplia além do que a janela pediria.
const AMPLIACAO_DA_TV: f32 = 1.25;
/// Quantos quadros a ampliação fica quieta antes de ser conferida de novo.
const QUADROS_PARA_A_AMPLIACAO_ASSENTAR: u8 = 4;
/// Quantos quadros seguidos a janela desenha depois de um comando ou de um
/// pedido de foco, para o foco assentar e o anel aparecer.
const QUADROS_PARA_O_FOCO_ASSENTAR: u8 = 4;
/// Por quantos quadros se tenta devolver o foco depois de a ampliação mudar.
const QUADROS_PARA_DEVOLVER_O_FOCO: u8 = 6;
/// Por quanto tempo um aviso fica no pé da janela, em segundos.
const DURACAO_DO_AVISO: f64 = 4.0;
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
/// A situação (conexão, bateria, mudo) vale sempre e na hora. As teclas só
/// valem com a janela à vista, e não minimizada: na hora com ela em foco, e
/// sem pressa em segundo plano, onde ela pode estar atrás de um jogo em tela
/// cheia.
fn quadro_do_aviso(mudanca: Mudanca, a_vista: bool, em_foco: bool) -> Option<Duration> {
    match mudanca {
        Mudanca::Situacao => Some(Duration::ZERO),
        Mudanca::Teclas if !a_vista => None,
        Mudanca::Teclas if em_foco => Some(Duration::ZERO),
        Mudanca::Teclas => Some(desenho::QUADRO_EM_SEGUNDO_PLANO),
    }
}

/// Quanto ampliar o que a janela mostra, para o `tamanho` dela em pontos do
/// sistema: 1 no tamanho de abrir ou menor, e mais conforme ela cresce, para
/// a tela cheia na TV se ler do sofá (issue 56). Anda em passos, para não
/// mudar a cada ponto do arrasto da borda.
///
/// O `modo` é a escolha da pessoa em Aparência: na mesa nada amplia, e na TV
/// tudo fica um quarto maior do que a janela pediria, em qualquer tamanho.
fn ampliacao(tamanho: egui::Vec2, modo: Modo) -> f32 {
    let folga = (tamanho.x / TAMANHO_DA_JANELA.x).min(tamanho.y / TAMANHO_DA_JANELA.y);
    let pela_janela =
        ((folga / PASSO_DA_AMPLIACAO).floor() * PASSO_DA_AMPLIACAO).clamp(1.0, MAIOR_AMPLIACAO);
    match modo {
        Modo::Automatico => pela_janela,
        Modo::Tv => (pela_janela * AMPLIACAO_DA_TV).min(MAIOR_AMPLIACAO),
        Modo::Mesa => 1.0,
    }
}

/// Tamanho da janela ao abrir, em pontos.
const TAMANHO_DA_JANELA: egui::Vec2 = egui::vec2(1040.0, 720.0);
/// Menor tamanho que a janela aceita, em pontos.
const MENOR_JANELA: egui::Vec2 = egui::vec2(760.0, 520.0);

/// Como criar a janela. Com `lugar`, onde estava a que ela substitui.
pub fn janela(lugar: Option<&Lugar>) -> egui::ViewportBuilder {
    let nova = nova_janela();
    match lugar {
        Some(lugar) => lugar.aplicar(nova),
        None => nova,
    }
}

fn nova_janela() -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_title("DSR")
        .with_app_id("dsr")
        .with_icon(Arc::new(crate::bandeja::icone_da_janela()))
        .with_inner_size(TAMANHO_DA_JANELA)
        .with_min_inner_size(MENOR_JANELA)
}

/// As telas da janela.
///
/// A organização (dono, 21/12/2026, issue 56): todas as telas ficam na barra
/// da esquerda, em grupos ([`Pagina::GRUPOS`]), e a da direita mostra a tela
/// em que o foco está. Nenhuma tela leva a outra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pagina {
    /// O controle e como ele está, por onde se começa.
    Inicio,
    /// O menu rápido, que abre com □ de qualquer tela.
    Atalhos,
    /// O que os jogos reconhecem.
    Jogar,
    /// As cenas de monitor: imagem, som e HDR (cartão DIE-229).
    Monitores,
    /// Testar teclas, vibração e movimento, com um controle só na tela
    /// (dono, 21/12/2026, issue 56: antes o movimento tinha tela própria).
    Controle,
    Luz,
    Gatilhos,
    Touchpad,
    Audio,
    Temas,
    Configuracoes,
    Sobre,
}

impl Pagina {
    const TODAS: [Self; 12] = [
        Self::Inicio,
        Self::Atalhos,
        Self::Jogar,
        Self::Monitores,
        Self::Controle,
        Self::Luz,
        Self::Gatilhos,
        Self::Touchpad,
        Self::Audio,
        Self::Temas,
        Self::Configuracoes,
        Self::Sobre,
    ];

    /// A barra da esquerda: os grupos, com o nome (vazio para tela solta) e
    /// as telas, na ordem em que aparecem.
    const GRUPOS: [(Option<NomeDoGrupo>, &'static [Self]); 4] = [
        (None, &[Self::Inicio]),
        (
            Some(|t| t.grupo_controle),
            &[
                Self::Luz,
                Self::Gatilhos,
                Self::Audio,
                Self::Touchpad,
                Self::Controle,
            ],
        ),
        (
            Some(|t| t.grupo_jogos),
            if TEM_MONITORES {
                &[Self::Jogar, Self::Monitores]
            } else {
                &[Self::Jogar]
            },
        ),
        (
            Some(|t| t.grupo_aplicativo),
            &[Self::Temas, Self::Configuracoes, Self::Sobre],
        ),
    ];

    const fn icone(self) -> Icone {
        match self {
            Self::Inicio | Self::Jogar => Icone::Controle,
            Self::Controle => Icone::Sensores,
            Self::Luz => Icone::Luz,
            Self::Gatilhos => Icone::Gatilhos,
            Self::Atalhos | Self::Touchpad => Icone::Touchpad,
            Self::Audio => Icone::Audio,
            Self::Monitores => Icone::Monitores,
            Self::Temas => Icone::Temas,
            Self::Configuracoes => Icone::Configuracoes,
            Self::Sobre => Icone::Sobre,
        }
    }

    /// O nome da tela: o mesmo no botão que leva a ela e no título dela.
    fn nome(self) -> &'static str {
        self.nome_em(t())
    }

    /// O nome da tela nos textos de um idioma.
    const fn nome_em(self, t: &Textos) -> &'static str {
        match self {
            Self::Inicio => t.tela_inicio,
            Self::Atalhos => t.tela_atalhos,
            Self::Jogar => t.tela_jogar,
            Self::Monitores => t.tela_monitores,
            Self::Controle => t.tela_controle,
            Self::Luz => t.tela_luz,
            Self::Gatilhos => t.tela_gatilhos,
            Self::Touchpad => t.tela_touchpad,
            Self::Audio => t.tela_audio,
            Self::Temas => t.tela_temas,
            Self::Configuracoes => t.tela_configuracoes,
            Self::Sobre => t.tela_sobre,
        }
    }

    /// A tela com este nome, em qualquer idioma: o argumento `--pagina=`
    /// aceita o nome como aparece na tela, em inglês ou em português.
    fn do_nome(nome: &str) -> Option<Self> {
        Idioma::TODOS.into_iter().find_map(|idioma| {
            Self::TODAS
                .into_iter()
                .find(|p| p.nome_em(idioma.textos()).eq_ignore_ascii_case(nome))
        })
    }
}

/// O nome de um grupo da barra da esquerda, tirado dos textos do idioma.
type NomeDoGrupo = fn(&Textos) -> &'static str;

/// Um pedido de foco que ainda não foi atendido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Foco {
    /// Nada a fazer.
    Nenhum,
    /// A página acabou de abrir: o foco vai para a primeira ação dela. A
    /// página pode dizer qual é ([`Aplicativo::foco_inicial`]).
    Primeiro,
    /// A página não disse: o foco vai para o primeiro lugar que o aceitar.

    /// O foco vai para a primeira peça da tela, à direita da barra; se a
    /// tela não tem nenhuma, fica no item dela na barra.
    Conteudo,
    /// A pessoa voltou: o foco vai para onde estava.
    Em(egui::Id),
}

/// A janela do aplicativo.
pub struct Aplicativo {
    /// Por onde chegam o estado e os recados do residente, e por onde vai o
    /// que a pessoa escolhe.
    ligacao: Ligacao,
    /// O que já foi mandado ao residente: os ajustes e o medidor de voz.
    enviados: Cell<(Guardados, bool)>,
    pagina: Pagina,
    /// O caminho de volta: as telas por onde a pessoa veio, cada uma com o
    /// lugar onde o foco estava.
    historico: Vec<(Pagina, Option<egui::Id>)>,
    foco_pedido: Foco,
    /// Onde o foco estava no último quadro, para rolar a página até ele
    /// quando muda.
    foco_visto: Option<egui::Id>,
    /// Por onde o foco andou nesta tela, para a direção contrária voltar
    /// pelo mesmo caminho.
    caminho: Vec<Passo>,
    /// Há quantos quadros a ampliação não muda. O tamanho da janela que
    /// chega num quadro foi medido com a ampliação do quadro anterior: logo
    /// depois de uma troca a conta sai errada, e trocar de novo em cima dela
    /// fazia a tela ir e vir sem parar com a janela maximizada.
    quadros_da_ampliacao: u8,
    /// Quadros que a janela ainda deve a si mesma. O foco leva alguns quadros
    /// para assentar (pedido, passo, anel), e numa tela parada ninguém mais
    /// pede quadro: sem isto a tela ficava sem foco, e o controle sem
    /// resposta, até o ponteiro passar por cima da janela.
    quadros_devidos: u8,
    /// O foco de antes de o tamanho das coisas mudar, e por quantos quadros
    /// ainda se tenta devolvê-lo: a troca de ampliação solta o foco.
    foco_a_devolver: Option<(egui::Id, u8)>,
    /// De que distância a janela é usada: escolha da página Aparência.
    modo: Modo,
    /// Problema ao guardar o modo.
    aviso_do_modo: Option<String>,
    /// Um aviso curto no pé da janela, e até quando ele fica (relógio da
    /// interface).
    aviso: Option<(String, f64)>,
    /// As teclas do controle que navegam.
    leitor: navegacao::Leitor,
    /// O que o controle pediu e a janela ainda não atendeu.
    comandos: Vec<Comando>,
    /// Idioma escolhido na tela Sistema. `None`: automático.
    idioma: Option<Idioma>,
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
    /// O que o controle mostrou por último, para a tela não se esvaziar
    /// quando ele desconecta.
    ultimo: congelado::Ultimo,
    /// Leituras dos sensores dos últimos segundos, para o gráfico.
    historico_dos_sensores: sensores::Historico,
    /// Por que o ícone da bandeja não apareceu. Sem ícone, fechar a janela
    /// encerra o aplicativo.
    aviso_da_bandeja: Option<String>,
    /// Modo demonstração: nada do sistema é tocado.
    demonstracao: bool,
    /// O aplicativo abre sozinho ao entrar no sistema.
    com_o_sistema: bool,
    /// Por que não deu para ler ou mudar o começo com o sistema.
    aviso_do_inicio: Option<String>,
    /// Quantas voltas a janela já deu, até duas. Na segunda, já à vista, ela
    /// vem para a frente.
    voltas: u8,
    /// A janela já está fechando: o residente já sabe, se era para saber.
    fechando: bool,
    /// Encerrar foi escolhido uma vez no Menu rápido e espera a confirmação.
    encerrar_pedido: bool,
    /// O item da tela aberta na barra da esquerda, e onde a barra acaba.
    item_da_lateral: Option<egui::Id>,
    borda_da_lateral: f32,
    /// O foco estava num item da barra da esquerda no último quadro.
    foco_na_barra: bool,
    /// Fechar a janela deixa o aplicativo na bandeja (chave da página
    /// Configurações). Desligada, fechar encerra.
    manter_na_bandeja: bool,
    /// Problema ao guardar a escolha da chave acima.
    aviso_da_escolha_da_bandeja: Option<String>,
    /// Deslocamento da página e quando ele mudou pela última vez (relógio da
    /// interface), para mostrar a barra de rolagem só depois de rolar.
    ultima_rolagem: (f32, f64),
    /// Problema do residente ao ler ou gravar os ajustes (issue 26).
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
    /// As cenas de monitor.
    monitores: monitores::Monitores,
    /// Onde a imagem está, para refazer a janela quando ela muda.
    imagem: refazer::Imagem,
}

impl Aplicativo {
    /// Aplica o tema e monta a janela com o que o residente mandou no olá.
    ///
    /// Argumentos aceitos: `--demonstracao` (o residente está com o controle
    /// de mentira, e aqui nada do sistema é tocado), `--tema=PS5` e
    /// `--pagina=Luz` (nomes como aparecem na tela).
    pub fn novo(
        cc: &eframe::CreationContext<'_>,
        argumentos: &[String],
        ligacao: Ligacao,
        ola: Ola,
    ) -> Self {
        let demonstracao = argumentos.iter().any(|a| a == "--demonstracao");
        let guardados = ola.ajustes;
        idioma::usar(guardados.idioma);
        let valor = |chave: &str| {
            argumentos
                .iter()
                .find_map(|a| a.strip_prefix(chave)?.strip_prefix('='))
        };
        let tema = valor("--tema")
            .and_then(|nome| {
                Idioma::TODOS.into_iter().find_map(|idioma| {
                    Tema::TODOS
                        .into_iter()
                        .find(|tema| tema.nome_em(idioma.textos()).eq_ignore_ascii_case(nome))
                })
            })
            .unwrap_or(guardados.tema);
        let pagina = valor("--pagina")
            .and_then(Pagina::do_nome)
            .unwrap_or(Pagina::Inicio);
        tema::aplicar(&cc.egui_ctx, tema);

        // O residente já preparou o começo com o sistema; aqui só se lê como
        // ficou. Na demonstração, a chave só existe na tela.
        let (com_o_sistema, aviso_do_inicio) = if demonstracao {
            (true, None)
        } else {
            match inicio::ligado() {
                Ok(ligado) => (ligado, ola.aviso_do_inicio),
                Err(erro) => (false, Some(erro)),
            }
        };
        // Daqui em diante, o que chegar do residente acorda a janela.
        ligacao.acordar(&cc.egui_ctx);
        Self {
            ligacao,
            enviados: Cell::new((guardados, false)),
            pagina,
            historico: Vec::new(),
            foco_pedido: Foco::Primeiro,
            foco_visto: None,
            caminho: Vec::new(),
            quadros_da_ampliacao: 0,
            quadros_devidos: QUADROS_PARA_O_FOCO_ASSENTAR,
            foco_a_devolver: None,
            modo: if demonstracao {
                Modo::Automatico
            } else {
                preferencias::modo()
            },
            aviso_do_modo: None,
            aviso: None,
            leitor: navegacao::Leitor::default(),
            comandos: Vec::new(),
            idioma: guardados.idioma,
            tema,
            desejado: guardados.desejado(),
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
            ultimo: congelado::Ultimo::default(),
            historico_dos_sensores: sensores::Historico::default(),
            aviso_da_bandeja: ola.aviso_da_bandeja,
            demonstracao,
            com_o_sistema,
            aviso_do_inicio,
            voltas: 0,
            fechando: false,
            encerrar_pedido: false,
            item_da_lateral: None,
            borda_da_lateral: 0.0,
            foco_na_barra: true,
            manter_na_bandeja: demonstracao || preferencias::manter_na_bandeja(),
            aviso_da_escolha_da_bandeja: None,
            ultima_rolagem: (0.0, f64::NEG_INFINITY),
            aviso_dos_ajustes: ola.aviso_dos_ajustes,
            // Os ajustes do olá já contam com estes apertos e estas quedas.
            apertos_do_mudo_vistos: ola.estado.apertos_do_mudo,
            quedas_com_o_medidor_vistas: ola.estado.quedas_com_o_medidor,
            aviso_do_medidor: false,
            steam_aberta: (f64::NEG_INFINITY, false),
            monitores: monitores::Monitores::default(),
            imagem: refazer::Imagem::default(),
        }
    }

    /// Traz a janela para a frente.
    fn mostrar_janela(ctx: &egui::Context) {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    /// Manda ao residente o que a pessoa escolheu, como está agora na tela.
    /// Ele aplica no controle e guarda.
    fn aplicar(&self) {
        let agora = (self.ajustes_agora(), self.desejado.medidor_de_voz);
        self.enviados.set(agora);
        self.ligacao.enviar(ParaOResidente::Aplicar(Escolhido {
            ajustes: agora.0,
            medidor_de_voz: agora.1,
            // Até onde o que vai aqui já conta com o que o controle fez por
            // conta própria.
            apertos_do_mudo: self.apertos_do_mudo_vistos,
            quedas_com_o_medidor: self.quedas_com_o_medidor_vistas,
        }));
    }

    /// Manda ao residente o que mudou e ainda não foi: o tema, por exemplo,
    /// que muda sem passar por [`Aplicativo::aplicar`].
    fn aplicar_o_que_mudou(&self) {
        if self.enviados.get() != (self.ajustes_agora(), self.desejado.medidor_de_voz) {
            self.aplicar();
        }
    }

    /// Acompanha as quedas do controle com o medidor de voz ligado: o
    /// serviço já desligou o medidor; aqui a chave da interface desliga junto
    /// e o aviso aparece.
    fn acompanhar_o_medidor(&mut self, estado: &Estado) {
        let quedas = estado.quedas_com_o_medidor;
        if quedas != self.quedas_com_o_medidor_vistas {
            self.quedas_com_o_medidor_vistas = quedas;
            self.desejado.medidor_de_voz = false;
            self.aviso_do_medidor = true;
        }
    }

    /// Acompanha o botão de mudo do controle. O serviço já trocou o mudo e a
    /// luz na hora, e o residente já pôs a troca nos ajustes; aqui a
    /// interface troca o seu lado, para mostrar.
    fn acompanhar_o_mudo(&mut self, estado: &Estado) {
        let apertos = estado.apertos_do_mudo;
        let novos = apertos.wrapping_sub(self.apertos_do_mudo_vistos);
        self.apertos_do_mudo_vistos = apertos;
        if novos % 2 == 1 {
            self.desejado.microfone_no_mudo = !self.desejado.microfone_no_mudo;
        }
    }

    /// Os ajustes como estão agora na interface.
    fn ajustes_agora(&self) -> Guardados {
        Guardados {
            idioma: self.idioma,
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

    /// Manda ao residente o estado do mouse, junto com o resto.
    fn aplicar_mouse(&self) {
        self.aplicar();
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

    /// Abre `pagina`, guardando a tela de agora e o foco no caminho de volta.
    fn ir_para(&mut self, ctx: &egui::Context, pagina: Pagina) {
        if pagina == self.pagina {
            return;
        }
        let foco = ctx.memory(|memoria| memoria.focused());
        if self.historico.len() >= MAIOR_HISTORICO {
            self.historico.remove(0);
        }
        self.historico.push((self.pagina, foco));
        self.trocar(ctx, pagina, Foco::Primeiro);
    }

    /// O ○. Dentro de uma tela, o foco volta para o item dela na barra da
    /// esquerda; já na barra, vai ao Início. O Menu rápido, que abre por
    /// cima de qualquer tela, volta para onde se estava.
    fn voltar(&mut self, ctx: &egui::Context) {
        if self.pagina == Pagina::Atalhos {
            match self.historico.pop() {
                Some((pagina, foco)) => {
                    self.trocar(ctx, pagina, foco.map_or(Foco::Primeiro, Foco::Em));
                }
                None => self.ir_ao_inicio(ctx),
            }
            return;
        }
        // Onde o foco estava no quadro anterior: o Esc do teclado tira o
        // foco antes de chegar aqui.
        match self.item_da_lateral {
            Some(item) if !self.foco_na_barra => {
                self.caminho.clear();
                self.foco_pedido = Foco::Em(item);
                self.quadros_devidos = QUADROS_PARA_O_FOCO_ASSENTAR;
                ctx.request_repaint();
            }
            _ => self.ir_ao_inicio(ctx),
        }
    }

    /// Vai ao início e esquece o caminho de volta.
    fn ir_ao_inicio(&mut self, ctx: &egui::Context) {
        self.historico.clear();
        // Primeiro, e não Conteudo: a tela nova precisa ser desenhada uma vez
        // antes de se saber qual é a primeira peça dela.
        self.trocar(ctx, Pagina::Inicio, Foco::Primeiro);
    }

    /// Abre o menu rápido, ou o fecha se já está aberto.
    fn alternar_atalhos(&mut self, ctx: &egui::Context) {
        if self.pagina == Pagina::Atalhos {
            self.voltar(ctx);
        } else {
            self.ir_para(ctx, Pagina::Atalhos);
        }
    }

    fn trocar(&mut self, ctx: &egui::Context, pagina: Pagina, foco: Foco) {
        ctx.memory_mut(|memoria| {
            if let Some(id) = memoria.focused() {
                memoria.surrender_focus(id);
            }
        });
        self.pagina = pagina;
        self.encerrar_pedido = false;
        self.caminho.clear();
        self.foco_pedido = foco;
        self.quadros_devidos = QUADROS_PARA_O_FOCO_ASSENTAR;
        ctx.request_repaint();
    }

    /// Fecha a janela a pedido do Menu rápido. Com `encerrar`, o aplicativo
    /// inteiro termina; sem, o residente segue cuidando do controle, qualquer
    /// que seja a chave "manter na bandeja".
    fn fechar_a_janela(&mut self, ctx: &egui::Context, encerrar: bool) {
        self.fechando = true;
        self.aplicar_o_que_mudou();
        if encerrar {
            self.ligacao.enviar(ParaOResidente::Encerrar);
        }
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// A barra da esquerda: a marca e todas as telas, em grupos. A tela em
    /// que o foco pousa aparece logo à direita, sem precisar escolher; ✕ ou
    /// a seta para a direita entram nela.
    fn lateral(&mut self, ui: &mut egui::Ui) {
        // O nome do grupo fica acima do alcance do anel do foco do item de
        // baixo, que passa 6 pontos da borda dele.
        const ALTURA_DO_GRUPO: f32 = 32.0;
        let p = tema::paleta(ui).barra();
        self.borda_da_lateral = ui.max_rect().right() + f32::from(MARGEM_DA_LATERAL);
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::hover());
        let pintor = ui.painter();
        let galeria =
            pintor.layout_no_wrap("DS".to_owned(), egui::FontId::proportional(24.0), p.marca);
        let largura_do_ds = galeria.size().x;
        pintor.galley(
            egui::pos2(rect.left() + 6.0, rect.center().y - galeria.size().y / 2.0),
            galeria,
            p.marca,
        );
        pintor.text(
            egui::pos2(rect.left() + 8.0 + largura_do_ds, rect.center().y),
            egui::Align2::LEFT_CENTER,
            "R",
            egui::FontId::proportional(24.0),
            p.texto,
        );
        ui.add_space(6.0);
        let itens: usize = Pagina::GRUPOS.iter().map(|(_, telas)| telas.len()).sum();
        let nomes = Pagina::GRUPOS
            .iter()
            .filter(|(nome, telas)| nome.is_some() && telas.len() > 1)
            .count();
        let altura = ui.available_height() - 4.0;
        // Com folga, os nomes dos grupos aparecem e os itens têm o passo
        // cheio. Com a janela baixa os itens encolhem, e por último os nomes
        // dos grupos saem.
        let passo_com_nomes = (altura - nomes as f32 * ALTURA_DO_GRUPO) / itens as f32;
        let com_nomes = passo_com_nomes >= MENOR_PASSO_DO_ITEM + 4.0;
        let passo = if com_nomes {
            passo_com_nomes
        } else {
            altura / itens as f32
        }
        .clamp(MENOR_PASSO_DO_ITEM, desenho::PASSO_DO_ITEM);
        let mut mostrar = None;
        let mut entrar = None;
        let mut item_da_aberta = None;
        let mut foco_na_barra = false;
        egui::ScrollArea::vertical()
            .id_salt("telas")
            .auto_shrink(false)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                // O anel do foco e o brilho do item passam um pouco da borda.
                let margem = f32::from(MARGEM_DA_LATERAL);
                ui.set_clip_rect(ui.clip_rect().expand2(egui::vec2(margem - 2.0, 0.0)));
                ui.spacing_mut().item_spacing.y = 0.0;
                for (nome, telas) in Pagina::GRUPOS {
                    if com_nomes
                        && telas.len() > 1
                        && let Some(nome) = nome.map(|do_idioma| do_idioma(t()))
                    {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), ALTURA_DO_GRUPO),
                            egui::Sense::hover(),
                        );
                        ui.painter().text(
                            egui::pos2(rect.left() + 10.0, rect.bottom() - 11.0),
                            egui::Align2::LEFT_BOTTOM,
                            nome.to_uppercase(),
                            egui::FontId::proportional(11.5),
                            p.texto_fraco,
                        );
                    }
                    for &pagina in telas {
                        let resposta = desenho::item_de_navegacao(
                            ui,
                            pagina.icone(),
                            pagina.nome(),
                            self.pagina == pagina,
                            passo,
                        );
                        if self.pagina == pagina {
                            item_da_aberta = Some(resposta.id);
                        }
                        foco_na_barra |= resposta.has_focus();
                        if resposta.clicked() {
                            entrar = Some((pagina, resposta.id));
                        } else if resposta.has_focus() && self.pagina != pagina {
                            mostrar = Some((pagina, resposta.id));
                        }
                    }
                }
            });
        self.item_da_lateral = item_da_aberta;
        // Sem foco em lugar nenhum (o Esc acabou de tirá-lo), vale o último.
        if ui.ctx().memory(|memoria| memoria.focused()).is_some() {
            self.foco_na_barra = foco_na_barra;
        }
        if let Some((pagina, item)) = entrar {
            // Escolher o item entra na tela: o foco vai para o começo dela.
            // O item escolhido passa a ser o da tela aberta já neste quadro: numa
            // tela sem nada para focar (o Início), o foco volta para ele. Com o
            // item da tela anterior, o foco pousava lá e a tela voltava sozinha.
            self.historico.clear();
            self.trocar(ui.ctx(), pagina, Foco::Primeiro);
            self.item_da_lateral = Some(item);
        } else if let Some((pagina, item)) = mostrar {
            // O foco só pousou no item: a tela aparece, e o foco fica aqui.
            self.historico.clear();
            self.pagina = pagina;
            self.item_da_lateral = Some(item);
            self.encerrar_pedido = false;
            self.caminho.clear();
            self.quadros_devidos = QUADROS_PARA_O_FOCO_ASSENTAR;
            ui.ctx().request_repaint();
        }
    }

    /// Mostra um aviso curto no pé da janela.
    fn avisar(&mut self, ctx: &egui::Context, texto: &str) {
        let agora = ctx.input(|i| i.time);
        self.aviso = Some((texto.to_owned(), agora + DURACAO_DO_AVISO));
        ctx.request_repaint_after(Duration::from_secs_f64(DURACAO_DO_AVISO));
    }

    /// A primeira ação da página: recebe o foco quando a página abre.
    fn foco_inicial(&mut self, resposta: &egui::Response) {
        if self.foco_pedido == Foco::Primeiro && resposta.enabled() {
            resposta.request_focus();
            self.foco_pedido = Foco::Nenhum;
        }
    }

    /// Anda com o foco para a seta apertada, no controle ou no teclado.
    ///
    /// Quem escolhe o vizinho é [`vizinho`], e não o egui: a escolha dele pela
    /// geometria pulava peças e não voltava pelo mesmo caminho. Além disso,
    /// cada passo em linha reta fica anotado, e a seta contrária o desfaz:
    /// de A para a direita chega-se a B, e de B para a esquerda volta-se a A,
    /// mesmo que haja outra peça mais perto.
    fn andar_com_o_foco(
        &mut self,
        ctx: &egui::Context,
        foco: Option<egui::Id>,
        entrada: &mut egui::RawInput,
    ) {
        let seta = entrada.events.iter().find_map(|evento| match evento {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !modifiers.any() && seta_contraria(*key).is_some() => Some(*key),
            _ => None,
        });
        let (Some(seta), Some(atual)) = (seta, foco) else {
            return;
        };
        // Num menu aberto ou num campo de texto, as setas são deles.
        if ctx.any_popup_open() || ctx.text_edit_focused() {
            return;
        }
        // Numa barra de valor, esquerda e direita mudam o valor.
        let de_lado = matches!(seta, egui::Key::ArrowLeft | egui::Key::ArrowRight);
        let barra = ctx
            .read_response(atual)
            .is_some_and(|resposta| resposta.sense.senses_drag());
        if de_lado && barra {
            self.caminho.clear();
            return;
        }
        // Daqui em diante a seta é atendida aqui: o egui não a vê.
        entrada
            .events
            .retain(|evento| !matches!(evento, egui::Event::Key { key, .. } if *key == seta));
        // O foco foi para outro lugar por outro meio (ponteiro, troca de
        // foco pedida pela tela): o caminho anotado não vale mais.
        if self.caminho.last().is_some_and(|topo| topo.para != atual) {
            self.caminho.clear();
        }
        if let Some(topo) = self.caminho.last()
            && seta_contraria(topo.seta) == Some(seta)
        {
            self.foco_pedido = Foco::Em(topo.de);
            self.caminho.pop();
            return;
        }
        // Da barra para a direita entra-se na tela pelo começo dela.
        let na_barra = |id| {
            ctx.read_response(id)
                .is_some_and(|r| r.rect.right() <= self.borda_da_lateral)
        };
        if seta == egui::Key::ArrowRight && na_barra(atual) {
            self.caminho.clear();
            self.foco_pedido = Foco::Conteudo;
            return;
        }
        // Da tela para a esquerda, chegando à barra, o foco cai no item da
        // tela aberta, e não no que estiver na mesma altura.
        let para_a_barra = seta == egui::Key::ArrowLeft && !na_barra(atual);
        let achado = vizinho(ctx, atual, seta, self.borda_da_lateral);
        let (para, reto) = match (achado, self.item_da_lateral) {
            (Some((para, _)), Some(item)) if para_a_barra && na_barra(para) => (item, false),
            (None, Some(item)) if para_a_barra => (item, false),
            (Some(achado), _) => achado,
            (None, _) => return,
        };
        self.foco_pedido = Foco::Em(para);
        if reto {
            if self.caminho.len() >= MAIOR_CAMINHO {
                self.caminho.remove(0);
            }
            self.caminho.push(Passo {
                de: atual,
                seta,
                para,
            });
        } else {
            // O salto na diagonal não se desfaz com a seta contrária: dali a
            // seta contrária segue o vizinho natural.
            self.caminho.clear();
        }
    }

    /// Atende o que o controle e o teclado pediram além de andar e escolher,
    /// que o egui já atende sozinho.
    fn navegar(&mut self, ctx: &egui::Context) {
        // Com um campo de texto em foco, as teclas são do texto.
        if !ctx.text_edit_focused() {
            let (esc, home, q) = ctx.input(|i| {
                let sem_modificador = !i.modifiers.any();
                (
                    i.key_pressed(egui::Key::Escape),
                    sem_modificador && i.key_pressed(egui::Key::Home),
                    sem_modificador && i.key_pressed(egui::Key::Q),
                )
            });
            // Com um menu aberto, o Esc só fecha o menu.
            if esc && !ctx.any_popup_open() {
                self.comandos.push(Comando::Voltar);
            }
            if home {
                self.comandos.push(Comando::Inicio);
            }
            if q {
                self.comandos.push(Comando::Atalhos);
            }
        }
        for comando in std::mem::take(&mut self.comandos) {
            match comando {
                Comando::Voltar => self.voltar(ctx),
                Comando::Inicio => self.ir_ao_inicio(ctx),
                Comando::Atalhos => self.alternar_atalhos(ctx),
                // Já viraram teclas em `raw_input_hook`.
                Comando::Andar(_) | Comando::Escolher => {}
            }
        }
    }

    /// Põe o foco onde foi pedido. Roda antes de a página ser desenhada.
    fn atender_o_foco(&mut self, ctx: &egui::Context) {
        if let Some((id, quadros)) = self.foco_a_devolver {
            ctx.memory_mut(|memoria| {
                if memoria.focused().is_none() {
                    memoria.request_focus(id);
                }
            });
            self.foco_a_devolver = quadros.checked_sub(1).filter(|q| *q > 0).map(|q| (id, q));
            ctx.request_repaint();
        }
        match self.foco_pedido {
            Foco::Em(id) => {
                ctx.memory_mut(|memoria| memoria.request_focus(id));
                self.foco_pedido = Foco::Nenhum;
            }
            Foco::Conteudo => {
                let alvo =
                    primeiro_do_conteudo(ctx, self.borda_da_lateral).or(self.item_da_lateral);
                if let Some(id) = alvo {
                    ctx.memory_mut(|memoria| memoria.request_focus(id));
                    self.foco_pedido = Foco::Nenhum;
                }
            }
            Foco::Primeiro | Foco::Nenhum => {}
        }
    }

    /// Depois de a página ser desenhada: o foco que ela não quis fica para o
    /// primeiro lugar que o aceitar, e o foco num lugar que sumiu da tela é
    /// pedido de novo.
    fn conferir_o_foco(&mut self, ctx: &egui::Context) {
        if self.foco_pedido == Foco::Primeiro {
            self.foco_pedido = Foco::Conteudo;
            ctx.request_repaint();
        }
        let perdido = ctx
            .memory(|memoria| memoria.focused())
            .is_some_and(|id| ctx.read_response(id).is_none());
        if perdido && self.foco_pedido == Foco::Nenhum {
            ctx.memory_mut(|memoria| {
                if let Some(id) = memoria.focused() {
                    memoria.surrender_focus(id);
                }
            });
            self.foco_pedido = Foco::Primeiro;
            ctx.request_repaint();
        }
    }

    /// A faixa do alto: a marca e, à direita, como está o controle.
    fn topo(&self, ui: &mut egui::Ui, estado: &Estado) {
        let p = tema::paleta(ui);
        egui::Sides::new().shrink_left().show(
            ui,
            |ui| {
                // O título da tela, na mesma linha da situação do controle.
                let titulo = desenho::titulo_da_tela(ui.ctx())
                    .unwrap_or_else(|| self.pagina.nome().to_owned());
                ui.add(
                    egui::Label::new(RichText::new(titulo).size(28.0).strong().color(p.texto))
                        .truncate(),
                );
            },
            |ui| situacao(ui, estado, self.demonstracao),
        );
    }

    /// A faixa do pé: as teclas do controle que navegam. Com o mouse, dá para
    /// clicar nelas.
    fn rodape(&mut self, ui: &mut egui::Ui, estado: &Estado) {
        let p = tema::paleta(ui);
        let t = t();
        let com_controle = estado.entrada.is_some();
        egui::Sides::new().shrink_right().show(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                desenho::lembrete_de_tecla(ui, TeclaDeFace::Xis, t.tecla_escolher, false);
                if desenho::lembrete_de_tecla(ui, TeclaDeFace::Circulo, t.tecla_voltar, true)
                    .clicked()
                {
                    self.comandos.push(Comando::Voltar);
                }
                if desenho::lembrete_de_tecla(ui, TeclaDeFace::Triangulo, t.tela_inicio, true)
                    .clicked()
                {
                    self.comandos.push(Comando::Inicio);
                }
                if desenho::lembrete_de_tecla(ui, TeclaDeFace::Quadrado, t.tela_atalhos, true)
                    .clicked()
                {
                    self.comandos.push(Comando::Atalhos);
                }
            },
            |ui| {
                let agora = ui.input(|i| i.time);
                if let Some((aviso, _)) = self.aviso.as_ref().filter(|(_, ate)| agora < *ate) {
                    ui.label(RichText::new(aviso).strong().color(p.destaque_em_texto()));
                    return;
                }
                let imaginario = matches!(&estado.conexao, Conexao::Conectado(a) if a.imaginario);
                let texto = if com_controle && !imaginario {
                    t.pe_com_controle
                } else {
                    t.pe_com_teclado
                };
                ui.label(RichText::new(texto).small().color(p.texto_fraco));
            },
        );
    }
}

/// Um passo do foco: de onde saiu, com que seta e onde foi parar.
#[derive(Debug, Clone, Copy)]
struct Passo {
    de: egui::Id,
    seta: egui::Key,
    para: egui::Id,
}

/// Quanto duas peças podem se sobrepor na direção da seta e ainda contar
/// como uma depois da outra.
const FOLGA_DO_PASSO: f32 = 4.0;
/// Quanto pesa o desvio para o lado na escolha do vizinho, quando não há
/// nenhum em linha reta.
const PESO_DO_DESVIO: f32 = 2.0;

/// De `de` para `para` com a `seta`: quanto se avança e quanto se desvia para
/// o lado. `None` se `para` não fica para aquele lado.
///
/// O desvio é zero quando as duas peças se sobrepõem de verdade no outro
/// eixo: lado a lado na mesma faixa, ou uma em cima da outra na mesma coluna.
fn avanco_e_desvio(seta: egui::Key, de: egui::Rect, para: egui::Rect) -> Option<(f32, f32)> {
    let (avanco, meu, dele) = match seta {
        egui::Key::ArrowRight => (para.min.x - de.max.x, de.y_range(), para.y_range()),
        egui::Key::ArrowLeft => (de.min.x - para.max.x, de.y_range(), para.y_range()),
        egui::Key::ArrowDown => (para.min.y - de.max.y, de.x_range(), para.x_range()),
        egui::Key::ArrowUp => (de.min.y - para.max.y, de.x_range(), para.x_range()),
        _ => return None,
    };
    if avanco < -FOLGA_DO_PASSO {
        return None;
    }
    let em_comum = meu.intersection(dele).span();
    let desvio = if em_comum >= 0.2 * meu.span().min(dele.span()) {
        0.0
    } else {
        ((meu.center() - dele.center()).abs() - (meu.span() + dele.span()) / 2.0).max(1.0)
    };
    Some((avanco.max(0.0), desvio))
}

/// A nota de um candidato a vizinho: menor é melhor. Devolve também se ele
/// fica em linha reta, o que ganha de qualquer desvio. Entre os de linha
/// reta vale o mais perto, e no empate o mais alinhado pelo centro.
fn nota_do_vizinho(seta: egui::Key, de: egui::Rect, para: egui::Rect) -> Option<(bool, f32)> {
    let (avanco, desvio) = avanco_e_desvio(seta, de, para)?;
    let centros = if matches!(seta, egui::Key::ArrowLeft | egui::Key::ArrowRight) {
        (de.center().y - para.center().y).abs()
    } else {
        (de.center().x - para.center().x).abs()
    };
    let reto = desvio <= 0.0;
    let nota = if reto {
        centros.mul_add(0.001, avanco)
    } else {
        desvio.mul_add(PESO_DO_DESVIO, avanco)
    };
    Some((reto, nota))
}

/// A primeira peça da tela que aceita foco: a mais alta à direita de
/// `borda` (onde a barra da esquerda acaba) e, no empate, a mais à esquerda.
fn primeiro_do_conteudo(ctx: &egui::Context, borda: f32) -> Option<egui::Id> {
    ctx.viewport(|vp| {
        vp.prev_pass
            .widgets
            .get_layer(egui::LayerId::background())
            .filter(|peca| peca.enabled && peca.sense.is_focusable())
            .filter(|peca| !campo_de_numero(peca.sense))
            .filter(|peca| peca.rect.left() >= borda && peca.rect.is_positive())
            .min_by(|a, b| {
                (a.rect.top(), a.rect.left())
                    .partial_cmp(&(b.rect.top(), b.rect.left()))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|peca| peca.id)
    })
}

/// A peça é o campo de número de uma barra? É a única por aqui que tanto
/// se clica quanto se arrasta: botões e chaves só se clicam, e a barra só se
/// arrasta.
fn campo_de_numero(sentido: egui::Sense) -> bool {
    sentido.senses_click() && sentido.senses_drag()
}

/// A peça que recebe o foco quando se aperta `seta` em `atual`, e se o passo
/// é em linha reta. Olha as peças do último quadro que aceitam foco, na
/// mesma camada. `None` na borda: não há nada para aquele lado.
/// Para cima e para baixo o foco não troca de lado: quem está na barra da
/// esquerda (até `borda`) fica nela, e quem está na tela fica na tela.
fn vizinho(
    ctx: &egui::Context,
    atual: egui::Id,
    seta: egui::Key,
    borda: f32,
) -> Option<(egui::Id, bool)> {
    let vertical = matches!(seta, egui::Key::ArrowUp | egui::Key::ArrowDown);
    ctx.viewport(|janela| {
        let pecas = &janela.prev_pass.widgets;
        let eu = pecas.get(atual)?;
        pecas
            .get_layer(eu.layer_id)
            .filter(|peca| peca.id != atual && peca.enabled && peca.sense.is_focusable())
            // O campo do número ao lado de uma barra (clica e arrasta) fica
            // fora do caminho: nele as setas andam entre os algarismos, e o
            // foco ficava preso. O valor se muda pela barra; o número, só
            // com teclado e mouse.
            .filter(|peca| !campo_de_numero(peca.sense))
            .filter(|peca| !vertical || (peca.rect.right() <= borda) == (eu.rect.right() <= borda))
            .filter_map(|peca| {
                let (reto, nota) = nota_do_vizinho(seta, eu.rect, peca.rect)?;
                Some((peca.id, reto, nota))
            })
            // Em linha reta primeiro; depois a menor nota.
            .min_by(|a, b| b.1.cmp(&a.1).then(a.2.total_cmp(&b.2)))
            .map(|(id, reto, _)| (id, reto))
    })
}

/// Quantos passos do foco ficam anotados para voltar.
const MAIOR_CAMINHO: usize = 64;

/// A seta que desfaz `seta`. `None` para o que não é seta.
const fn seta_contraria(seta: egui::Key) -> Option<egui::Key> {
    match seta {
        egui::Key::ArrowUp => Some(egui::Key::ArrowDown),
        egui::Key::ArrowDown => Some(egui::Key::ArrowUp),
        egui::Key::ArrowLeft => Some(egui::Key::ArrowRight),
        egui::Key::ArrowRight => Some(egui::Key::ArrowLeft),
        _ => None,
    }
}

/// Como está o controle, na faixa do alto, da direita para a esquerda.
///
/// Cada caso tem a sua cara, para a pessoa saber o que fazer: controle
/// conectado, controle de mentira (demonstração), controle desconectado e o
/// sistema sem deixar falar com controles.
fn situacao(ui: &mut egui::Ui, estado: &Estado, demonstracao: bool) {
    let p = tema::paleta(ui);
    ui.spacing_mut().item_spacing.x = 8.0;
    match &estado.conexao {
        Conexao::Conectado(aparelho) => {
            if let Some(entrada) = &estado.entrada {
                let percentual = entrada.bateria.percentual.min(100);
                ui.label(RichText::new(format!("{percentual}%")).strong());
                desenho::bateria(ui, percentual);
            }
            ui.label(
                RichText::new(nome_do_transporte(aparelho.transporte))
                    .small()
                    .color(p.texto_fraco),
            );
            ui.label(RichText::new(aparelho.nome).strong());
            desenho::ponto(ui, tema::VERDE, false);
            if aparelho.imaginario || demonstracao {
                desenho::etiqueta(ui, t().demonstracao, Some(tema::AMBAR));
            }
        }
        Conexao::Procurando => {
            // A procura segue por trás, a cada segundo. Como ligar o controle
            // e o último problema ficam sob o mouse, sem tomar a página.
            let ajuda = ajuda_para_ligar(estado.ultimo_erro.as_deref());
            ui.label(RichText::new(t().controle_desconectado).strong())
                .on_hover_text(ajuda);
            desenho::ponto(ui, tema::VERMELHO, true);
            if demonstracao {
                desenho::etiqueta(ui, t().demonstracao, Some(tema::AMBAR));
            }
        }
        Conexao::SemHid(_) => {
            ui.label(RichText::new(t().sistema_sem_acesso).strong());
            desenho::ponto(ui, tema::VERMELHO, false);
        }
    }
}

/// O que se lê com o mouse sobre "Controle desconectado": como ligar e, se
/// houve, o último problema.
fn ajuda_para_ligar(ultimo_erro: Option<&str>) -> String {
    let t = t();
    let mut ajuda = format!(
        "{}\n\n{}",
        t.procurando_o_dualsense, t.como_ligar_o_controle
    );
    if let Some(erro) = ultimo_erro {
        ajuda.push_str("\n\n");
        ajuda.push_str(&com(t.ultimo_problema, &[&erro]));
    }
    ajuda
}

fn nome_do_estado_da_bateria(estado: EstadoDaBateria) -> &'static str {
    let t = t();
    match estado {
        EstadoDaBateria::Descarregando => t.bateria_em_uso,
        EstadoDaBateria::Carregando => t.bateria_carregando,
        EstadoDaBateria::Cheia => t.bateria_cheia,
        EstadoDaBateria::ForaDaFaixa => t.bateria_fora_da_faixa,
        EstadoDaBateria::Desconhecido => t.bateria_desconhecida,
    }
}

/// Distância entre a peça em foco e o anel em volta dela.
const FOLGA_DO_ANEL: f32 = 3.0;

/// O anel em volta do que está em foco: grosso e na cor de destaque, para
/// se ver do sofá. Vale para qualquer peça, pronta do egui ou desenhada aqui.
/// `area` é onde as páginas aparecem: o anel não passa por cima das faixas.
fn anel_do_foco(ctx: &egui::Context, area: egui::Rect, cor: Color32) {
    if !ctx.input(|i| i.focused) {
        return;
    }
    let Some(resposta) = ctx
        .memory(|memoria| memoria.focused())
        .and_then(|id| ctx.read_response(id))
    else {
        return;
    };
    // O anel acompanha o formato da peça: mesma curva nos cantos, só que
    // mais para fora. Cantos de raios diferentes davam dois contornos que
    // não se casavam.
    let rect = resposta.rect.expand(FOLGA_DO_ANEL);
    let raio = (desenho::raio_da_peca(ctx, resposta.id) + FOLGA_DO_ANEL).min(rect.height() / 2.0);
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("anel-do-foco"),
    ))
    .with_clip_rect(area)
    .rect_stroke(
        rect,
        raio,
        egui::Stroke::new(3.0, cor),
        egui::StrokeKind::Outside,
    );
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

impl eframe::App for Aplicativo {
    /// Roda a cada volta, até com a janela minimizada: atende os recados do
    /// residente, acompanha o controle e manda o que a pessoa mudou.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // A janela abre porque a pessoa pediu: ela vem para a frente, mesmo
        // quando quem a abriu foi o residente, que está em segundo plano. O
        // eframe só a mostra depois do primeiro quadro, e antes disso o
        // sistema não a traz; por isso é na segunda volta.
        match self.voltas {
            0 => ctx.request_repaint(),
            1 => ctx.send_viewport_cmd(ViewportCommand::Focus),
            _ => {}
        }
        self.voltas = self.voltas.saturating_add(1).min(2);

        while let Some(recado) = self.ligacao.recado() {
            match recado {
                Recado::Mostrar => Self::mostrar_janela(ctx),
                Recado::AvisoDosAjustes(aviso) => self.aviso_dos_ajustes = aviso,
                Recado::Monitores(situacao) => self.receber_os_monitores(situacao),
                // O residente está encerrando, ou sumiu: ele não precisa
                // saber que a janela fecha.
                Recado::Fechar => {
                    self.fechando = true;
                    self.imagem.desistir();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    ctx.request_repaint();
                }
            }
        }
        // Fechar a janela encerra este processo, e o residente fica na
        // bandeja. Com a chave "manter na bandeja" desligada, fechar encerra
        // o aplicativo inteiro: o residente é avisado. Sem ícone na bandeja,
        // ele encerra por conta própria quando a janela fecha.
        if ctx.input(|i| i.viewport().close_requested())
            && !std::mem::replace(&mut self.fechando, true)
        {
            self.aplicar_o_que_mudou();
            if !self.manter_na_bandeja {
                self.ligacao.enviar(ParaOResidente::Encerrar);
            }
        }
        self.refazer_se_a_imagem_mudou(ctx);
        self.navegar(ctx);
        // O direcional apertado repete: o quadro da repetição não depende de
        // o serviço avisar.
        let (agora, em_foco) = ctx.input(|i| (i.time, i.focused));
        if em_foco && let Some(espera) = self.leitor.proxima_repeticao(agora) {
            ctx.request_repaint_after(Duration::from_secs_f64(espera));
        }
        // Janela grande, tudo maior. Só com a ampliação assentada: ver o
        // campo `quadros_da_ampliacao`.
        let atual = ctx.zoom_factor();
        if self.quadros_da_ampliacao < QUADROS_PARA_A_AMPLIACAO_ASSENTAR {
            self.quadros_da_ampliacao += 1;
            ctx.request_repaint();
        } else if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
            let nova = ampliacao(rect.size() * atual, self.modo);
            if (nova - atual).abs() >= PASSO_DA_AMPLIACAO * 0.5 {
                if let Some(foco) = ctx.memory(|memoria| memoria.focused()) {
                    self.foco_a_devolver = Some((foco, QUADROS_PARA_DEVOLVER_O_FOCO));
                }
                ctx.set_zoom_factor(nova);
                self.quadros_da_ampliacao = 0;
            }
        }
        let estado = self.ligacao.estado();
        self.acompanhar_o_mudo(&estado);
        self.acompanhar_o_medidor(&estado);
        self.aplicar_o_que_mudou();
        // Minimizada, a janela não é desenhada: as teclas do controle não
        // precisam acordá-la, e o residente fica sabendo.
        let minimizada = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        self.ligacao.avisar_a_vista(!minimizada);
        self.avisar_se_olha_os_monitores(!minimizada);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Cada quadro desenhado pede ao residente o estado mais novo. A
        // resposta chega logo depois e vale para o quadro seguinte: é assim
        // que os sensores e o medidor de voz, que mudam sem aviso, andam na
        // tela. Parada, a janela não pede nada.
        self.ligacao.enviar(ParaOResidente::Quadro);
        let estado = self.ligacao.estado();
        let agora = ui.input(|i| i.time);
        self.acompanhar(&estado, agora);
        self.ultimo.acompanhar(&estado);
        // Com o controle em uso e a janela em foco, cada quadro da tela: o
        // serviço avisa das teclas no máximo 30 vezes por segundo, e a tela
        // mostra mais.
        if agora < self.em_uso_ate {
            desenho::animar_ao_vivo(ui.ctx());
        }
        self.atender_o_foco(ui.ctx());
        let p = tema::paleta(ui);
        tema::pintar_fundo(ui.painter(), ui.max_rect(), &p);
        // O conteúdo fica no meio da janela, e as faixas do alto e do pé se
        // alinham com ele.
        // A barra da esquerda, com todas as telas: fica sempre à vista, e o
        // foco do controle entra nela com a seta para a esquerda.
        egui::Panel::left("navegacao")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(LARGURA_DA_LATERAL)
            .frame(
                egui::Frame::new()
                    .fill(p.barra().fundo)
                    .stroke(egui::Stroke::new(1.0, p.borda))
                    .inner_margin(egui::Margin::same(MARGEM_DA_LATERAL)),
            )
            .show(ui, |ui| self.lateral(ui));
        let margem = ((ui.max_rect().width() - LARGURA_DA_LATERAL - LARGURA_DO_CONTEUDO) / 2.0)
            .clamp(MARGEM_DO_CONTEUDO, 120.0) as i8;
        let faixa = |cima: i8, baixo: i8| {
            egui::Frame::new().inner_margin(egui::Margin {
                left: margem,
                right: margem,
                top: cima,
                bottom: baixo,
            })
        };
        egui::Panel::top("situacao")
            .resizable(false)
            .show_separator_line(false)
            .frame(faixa(14, 10))
            .show(ui, |ui| self.topo(ui, &estado));
        egui::Panel::bottom("teclas")
            .resizable(false)
            .show_separator_line(false)
            .frame(faixa(10, 12).fill(p.fundo_base.gamma_multiply(0.6)))
            .show(ui, |ui| self.rodape(ui, &estado));
        // Daqui em diante, só o conteúdo das páginas.
        let estado = self.ultimo.para_mostrar(estado);
        if self.pagina == Pagina::Luz && !congelado::ligado(&estado) {
            // A paleta de "Outra cor" aberta continuaria mudando a cor.
            egui::Popup::close_all(ui.ctx());
        }
        let centro = egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: margem,
                right: FOLGA_DA_BARRA,
                top: 8,
                bottom: 8,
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
                // Cada página guarda a sua rolagem: voltar acha a tela como
                // estava.
                let saida = egui::ScrollArea::vertical()
                    .id_salt(self.pagina.nome())
                    .auto_shrink(false)
                    .content_margin(egui::Margin {
                        right: margem - FOLGA_DA_BARRA,
                        ..egui::Margin::ZERO
                    })
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width().min(LARGURA_DO_CONTEUDO));
                        match self.pagina {
                            Pagina::Inicio => self.pagina_inicio(ui, &estado),
                            Pagina::Atalhos => self.pagina_atalhos(ui, &estado),
                            Pagina::Jogar => self.pagina_jogar(ui, &estado),
                            Pagina::Monitores => self.pagina_monitores(ui),
                            Pagina::Controle => self.pagina_controle(ui, &estado),
                            Pagina::Luz => self.pagina_luz(ui, &estado),
                            Pagina::Gatilhos => self.pagina_gatilhos(ui, &estado),
                            Pagina::Touchpad => self.pagina_touchpad(ui, &estado),
                            Pagina::Audio => self.pagina_audio(ui, &estado),
                            Pagina::Temas => self.pagina_temas(ui),
                            Pagina::Configuracoes => self.pagina_configuracoes(ui),
                            Pagina::Sobre => self.pagina_sobre(ui),
                        }
                        // O foco andou: a página rola até ele, com folga
                        // para o anel.
                        let foco = ui.ctx().memory(|memoria| memoria.focused());
                        if foco != self.foco_visto {
                            self.foco_visto = foco;
                            if let Some(resposta) = foco.and_then(|id| ui.ctx().read_response(id)) {
                                ui.scroll_to_rect(resposta.rect.expand(28.0), None);
                            }
                        }
                    });
                let deslocamento = saida.state.clamped_offset().y;
                if (deslocamento - self.ultima_rolagem.0).abs() > 0.5 {
                    self.ultima_rolagem = (deslocamento, agora);
                    ui.ctx().request_repaint();
                }
            });
        self.conferir_o_foco(ui.ctx());
        // Na barra da esquerda o anel vale dentro dela; na tela, dentro da
        // área das páginas, sem passar por cima das faixas.
        let (area, cor) = if self.foco_na_barra {
            let mut barra = egui::Rect::EVERYTHING;
            barra.max.x = self.borda_da_lateral;
            (barra, p.barra().marca)
        } else {
            (centro.response.rect, p.destaque)
        };
        anel_do_foco(ui.ctx(), area, cor);
    }

    /// As teclas do controle que andam e escolhem entram como teclas do
    /// teclado, e o egui faz o resto: as setas andam pelo foco, ou mudam a
    /// barra em foco, e o Enter escolhe. Só com a janela em foco.
    fn raw_input_hook(&mut self, ctx: &egui::Context, entrada: &mut egui::RawInput) {
        let foco = ctx.memory(|memoria| memoria.focused());
        let estado = self.ligacao.estado();
        let agora = entrada.time.unwrap_or_else(|| ctx.input(|i| i.time));
        // O controle de mentira da demonstração aperta as teclas sozinho: ele
        // não navega, senão a janela andaria sem ninguém pedir.
        let imaginario = matches!(&estado.conexao, Conexao::Conectado(a) if a.imaginario);
        // Com a pergunta da troca de monitor aberta, as teclas são dela.
        let respondendo = self.monitores.respondendo(estado.entrada.as_ref());
        self.teclado_na_pergunta(&mut entrada.events);
        let comandos = self.leitor.comandos(
            estado.entrada.as_ref(),
            agora,
            entrada.focused && !imaginario && !respondendo,
        );
        for comando in comandos {
            let tecla = match comando {
                Comando::Andar(direcao) => {
                    // Sem foco não há de onde andar: o foco aparece primeiro.
                    if ctx.memory(|memoria| memoria.focused()).is_none() {
                        if self.foco_pedido == Foco::Nenhum {
                            self.foco_pedido = Foco::Primeiro;
                        }
                        continue;
                    }
                    match direcao {
                        Direcao::Cima => egui::Key::ArrowUp,
                        Direcao::Baixo => egui::Key::ArrowDown,
                        Direcao::Esquerda => egui::Key::ArrowLeft,
                        Direcao::Direita => egui::Key::ArrowRight,
                    }
                }
                Comando::Escolher => egui::Key::Enter,
                // Com um menu aberto, ○ só fecha o menu.
                Comando::Voltar if ctx.any_popup_open() => egui::Key::Escape,
                outro => {
                    self.comandos.push(outro);
                    continue;
                }
            };
            for pressed in [true, false] {
                entrada.events.push(egui::Event::Key {
                    key: tecla,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        }
        self.andar_com_o_foco(ctx, foco, entrada);
        // Tecla, comando do controle ou foco por assentar: a janela desenha
        // mais alguns quadros por conta própria.
        let tecla = entrada
            .events
            .iter()
            .any(|evento| matches!(evento, egui::Event::Key { .. }));
        if tecla || !self.comandos.is_empty() || self.foco_pedido != Foco::Nenhum {
            self.quadros_devidos = QUADROS_PARA_O_FOCO_ASSENTAR;
        }
        if self.quadros_devidos > 0 {
            self.quadros_devidos -= 1;
            ctx.request_repaint();
        }
    }

    fn on_exit(&mut self) {
        // O que mudou no último quadro ainda pode não ter ido.
        self.aplicar_o_que_mudou();
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_ajuda_do_desconectado_diz_como_ligar_e_o_ultimo_problema() {
        let sem_erro = ajuda_para_ligar(None);
        assert!(sem_erro.contains(t().como_ligar_o_controle));
        let com_erro = ajuda_para_ligar(Some("sem permissão"));
        assert!(com_erro.starts_with(&sem_erro));
        assert!(com_erro.ends_with(&com(t().ultimo_problema, &[&"sem permissão"])));
    }

    #[test]
    fn a_janela_amplia_conforme_cresce_e_nunca_encolhe() {
        assert!((ampliacao(TAMANHO_DA_JANELA, Modo::Automatico) - 1.0).abs() < 1e-6);
        assert!((ampliacao(MENOR_JANELA, Modo::Automatico) - 1.0).abs() < 1e-6);
        // 720p e 1080p em tela cheia.
        assert!((ampliacao(egui::vec2(1280.0, 720.0), Modo::Automatico) - 1.0).abs() < 1e-6);
        assert!((ampliacao(egui::vec2(1920.0, 1080.0), Modo::Automatico) - 1.5).abs() < 1e-6);
        // Uma janela larga e baixa segue a altura.
        assert!((ampliacao(egui::vec2(3000.0, 720.0), Modo::Automatico) - 1.0).abs() < 1e-6);
        assert!(
            (ampliacao(egui::vec2(8000.0, 4500.0), Modo::Automatico) - MAIOR_AMPLIACAO).abs()
                < 1e-6
        );
    }

    #[test]
    fn o_modo_escolhido_manda_mais_que_a_janela() {
        let tv_cheia = egui::vec2(1920.0, 1080.0);
        assert!((ampliacao(tv_cheia, Modo::Mesa) - 1.0).abs() < 1e-6);
        assert!((ampliacao(TAMANHO_DA_JANELA, Modo::Tv) - AMPLIACAO_DA_TV).abs() < 1e-6);
        assert!((ampliacao(tv_cheia, Modo::Tv) - 1.875).abs() < 1e-6);
        assert!(ampliacao(egui::vec2(8000.0, 4500.0), Modo::Tv) <= MAIOR_AMPLIACAO);
    }

    #[test]
    fn o_vizinho_em_linha_reta_ganha_e_a_volta_da_no_mesmo_par() {
        let peca = |x: f32, y: f32, largura: f32| {
            egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(largura, 40.0))
        };
        // A fila de atalhos e, na mesma faixa, o botão da direita.
        let atalho = peca(370.0, 458.0, 110.0);
        let botao = peca(525.0, 440.0, 485.0);
        let azulejo = peca(360.0, 545.0, 320.0);
        let (reto, ida) =
            nota_do_vizinho(egui::Key::ArrowLeft, botao, atalho).expect("fica à esquerda");
        assert!(reto);
        // O azulejo de baixo só fica à esquerda em parte: não é vizinho.
        assert_eq!(nota_do_vizinho(egui::Key::ArrowLeft, botao, azulejo), None);
        let (reto, volta) =
            nota_do_vizinho(egui::Key::ArrowRight, atalho, botao).expect("fica à direita");
        assert!(reto);
        assert!((ida - volta).abs() < 1.0);
        // Para trás não há vizinho.
        assert_eq!(nota_do_vizinho(egui::Key::ArrowRight, botao, atalho), None);
        // Na diagonal vale, mas não é linha reta.
        let alto = peca(525.0, 150.0, 485.0);
        let (reto, _) = nota_do_vizinho(egui::Key::ArrowLeft, alto, atalho).expect("à esquerda");
        assert!(!reto);
        assert_eq!(
            seta_contraria(egui::Key::ArrowUp),
            Some(egui::Key::ArrowDown)
        );
        assert_eq!(seta_contraria(egui::Key::Enter), None);
    }

    #[test]
    fn o_campo_de_numero_da_barra_fica_fora_do_caminho_do_foco() {
        assert!(campo_de_numero(egui::Sense::click_and_drag()));
        assert!(!campo_de_numero(egui::Sense::click()));
        assert!(!campo_de_numero(egui::Sense::drag()));
    }

    #[test]
    fn toda_pagina_abre_pelo_nome() {
        for pagina in Pagina::TODAS {
            // Pelo nome em cada idioma: nenhum nome se repete dentro de um
            // idioma, nem é o de outra tela no outro.
            for idioma in Idioma::TODOS {
                assert_eq!(
                    Pagina::do_nome(pagina.nome_em(idioma.textos())),
                    Some(pagina),
                    "{idioma:?}"
                );
            }
        }
        assert_eq!(Pagina::do_nome("luz"), Some(Pagina::Luz));
        assert_eq!(Pagina::do_nome("LIGHT"), Some(Pagina::Luz));
        assert_eq!(Pagina::do_nome("outra"), None);
    }

    #[test]
    fn cada_tela_aparece_uma_vez_na_barra() {
        for pagina in Pagina::TODAS {
            let quantas = Pagina::GRUPOS
                .iter()
                .flat_map(|(_, telas)| telas.iter())
                .filter(|tela| **tela == pagina)
                .count();
            // O Menu rápido abre com □, por cima de qualquer tela, e a troca
            // de monitor não existe em todo sistema.
            let na_barra = match pagina {
                Pagina::Atalhos => false,
                Pagina::Monitores => TEM_MONITORES,
                _ => true,
            };
            assert_eq!(quantas, usize::from(na_barra), "{pagina:?}");
        }
    }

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
