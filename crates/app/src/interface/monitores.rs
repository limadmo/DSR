//! A tela Monitores: as cenas em cartões, com o desenho de cada uma, e
//! embaixo o que a cena escolhida muda. O Menu rápido mostra as mesmas cenas,
//! para trocar de qualquer tela.
//!
//! ✕ num cartão troca para a cena. Ajustar só guarda: nada muda no computador
//! até a pessoa ir para a cena. Quem troca é o residente
//! ([`crate::monitores::trabalho`]); aqui só se mostra e se pede.

use eframe::egui::{
    self, Align2, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use ds_nucleo::entrada::Entrada;

use super::cena::{self, Tv};
use super::{Aplicativo, Pagina};
use crate::canal::ParaOResidente;
use crate::desenho::{self, TeclaDeFace, cartao, etiqueta, nota};
use crate::icones::Icone;
use crate::idioma::{com, t};
use crate::monitores::cenas::{
    Cena, Cenas, Imagem, Lado, MAIOR_NOME, MAXIMO, MESA, MesaDeAgora, Modo, Nome, SaidaEscolhida,
    Som,
};
use crate::monitores::computador::Computador;
use crate::monitores::mensagens::{DaTela, NaPergunta, Situacao};
use crate::monitores::trabalho::detalhe;
use crate::sistema::TEM_MONITORES;
use crate::tema;

/// Menor largura de um cartão de cena, e quantos cabem no máximo numa linha.
const MENOR_CARTAO: f32 = 190.0;
const MAIS_POR_LINHA: usize = 4;
/// Margem de dentro do cartão de cena.
const MARGEM: f32 = 14.0;
/// Altura de uma linha de ajuste.
const ALTURA_DO_AJUSTE: f32 = 64.0;
/// Raio dos cantos das linhas de ajuste.
const RAIO_DO_AJUSTE: f32 = 12.0;
/// Menor coluna de ajustes; abaixo dela, eles empilham.
const MENOR_COLUNA: f32 = 280.0;

/// O que a janela sabe dos monitores, e o que está sendo mexido.
#[derive(Default)]
pub(super) struct Monitores {
    situacao: Option<Box<Situacao>>,
    /// As cenas como estão na tela. Depois da primeira mudança feita aqui
    /// elas valem mais que as do residente, que chegam um pouco atrasadas.
    cenas: Option<Cenas>,
    mexeu: bool,
    /// A cena cujos ajustes aparecem.
    escolhida: Option<u32>,
    /// O cartão que deve receber o foco.
    focar: Option<u32>,
    confirmando: Option<Confirmacao>,
    /// O nome que está sendo escrito, e de qual cena.
    nome: Option<(u32, String)>,
    /// O residente sabe que esta tela está à vista.
    olhando: bool,
    /// O ✕ e o ○ são da pergunta por cima da tela, e não da janela.
    respondendo: bool,
}

/// O que espera um segundo aperto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Confirmacao {
    Apagar(u32),
    Restaurar,
}

/// O que a pessoa fez num cartão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pedido {
    Ir(u32),
    Escolher(u32),
    Nova,
}

impl Monitores {
    /// O controle está respondendo à pergunta? A resposta só acaba quando a
    /// tecla é solta: o aperto que respondeu não escolhe nada na janela.
    pub(super) fn respondendo(&mut self, entrada: Option<&Entrada>) -> bool {
        let perguntando = self.situacao.as_ref().is_some_and(|s| s.perguntando);
        let apertada = entrada.is_some_and(|e| e.botoes.xis() || e.botoes.circulo());
        self.respondendo = perguntando || (self.respondendo && apertada);
        self.respondendo
    }
}

/// O que uma tecla do teclado faz com a pergunta aberta. `None`: a tecla não é
/// da pergunta. `Some(None)`: é, mas não faz nada, para o foco da janela não
/// andar por trás dela.
fn tecla_da_pergunta(evento: &egui::Event) -> Option<Option<NaPergunta>> {
    let egui::Event::Key {
        key,
        pressed,
        repeat,
        ..
    } = evento
    else {
        return None;
    };
    let tecla = match key {
        egui::Key::ArrowLeft => Some(NaPergunta::Focar(true)),
        egui::Key::ArrowRight => Some(NaPergunta::Focar(false)),
        egui::Key::Enter | egui::Key::Space => Some(NaPergunta::Escolher),
        egui::Key::Escape => Some(NaPergunta::Voltar),
        egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::Tab => None,
        _ => return None,
    };
    // Segurar o Enter que pediu a cena não responde à pergunta dela.
    Some(tecla.filter(|_| *pressed && !*repeat))
}

impl Aplicativo {
    /// O residente contou como os monitores e as cenas estão.
    pub(super) fn receber_os_monitores(&mut self, situacao: Box<Situacao>) {
        if !self.monitores.mexeu {
            self.monitores.cenas = Some(situacao.cenas.clone());
        }
        self.imagem.conferir(&situacao.computador);
        self.monitores.situacao = Some(situacao);
    }

    /// Diz ao residente se vale acompanhar o que é ligado e desligado.
    pub(super) fn avisar_se_olha_os_monitores(&mut self, a_vista: bool) {
        let olhando = TEM_MONITORES
            && a_vista
            && !self.fechando
            && matches!(self.pagina, Pagina::Monitores | Pagina::Atalhos);
        if olhando != self.monitores.olhando {
            self.monitores.olhando = olhando;
            self.aos_monitores(DaTela::Olhar(olhando));
        }
    }

    /// Com a pergunta aberta, o teclado é dela, e não da janela.
    pub(super) fn teclado_na_pergunta(&self, eventos: &mut Vec<egui::Event>) {
        if self
            .monitores
            .situacao
            .as_ref()
            .is_none_or(|s| !s.perguntando)
        {
            return;
        }
        eventos.retain(|evento| match tecla_da_pergunta(evento) {
            None => true,
            Some(tecla) => {
                if let Some(tecla) = tecla {
                    self.aos_monitores(DaTela::NaPergunta(tecla));
                }
                false
            }
        });
    }

    fn aos_monitores(&self, pedido: DaTela) {
        self.ligacao.enviar(ParaOResidente::Monitores(pedido));
    }

    fn mudar_as_cenas(&mut self, cenas: Cenas) {
        self.aos_monitores(DaTela::Guardar(cenas.clone()));
        self.monitores.mexeu = true;
        self.monitores.cenas = Some(cenas);
    }

    /// As cenas no Menu rápido.
    pub(super) fn cenas_no_menu(&self, ui: &mut Ui) {
        const POR_LINHA: usize = 3;
        let (Some(situacao), Some(cenas)) = (&self.monitores.situacao, &self.monitores.cenas)
        else {
            return;
        };
        let a_mostrar = visiveis(cenas, situacao);
        if a_mostrar.len() < 2 {
            return;
        }
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        let p = tema::paleta(ui);
        ui.label(
            RichText::new(t().tela_monitores)
                .strong()
                .size(17.0)
                .color(p.texto),
        );
        let mut ir = None;
        for linha in a_mostrar.chunks(POR_LINHA) {
            desenho::colunas_ou_empilhadas(ui, linha.len(), 200.0, |coluna, indice| {
                let cena = linha[indice];
                let atual = situacao.agora == Some(cena.id);
                let detalhe = detalhe(&situacao.computador, cena, situacao.agora);
                let nome = cena.nome.texto();
                if desenho::botao_grande(coluna, None, &nome, &detalhe, atual, 64.0).clicked() {
                    ir = Some(cena.id);
                }
            });
            ui.add_space(desenho::VAO_ENTRE_CARTOES);
        }
        if let Some(id) = ir {
            self.aos_monitores(DaTela::Ir(id));
        }
    }

    pub(super) fn pagina_monitores(&mut self, ui: &mut Ui) {
        let t = t();
        let (Some(situacao), Some(cenas)) =
            (self.monitores.situacao.take(), self.monitores.cenas.clone())
        else {
            desenho::cabecalho(ui, t.tela_monitores, t.monitores_ajuda);
            cartao(ui, "", |ui| {
                ui.horizontal(|ui| {
                    desenho::girador(ui);
                    ui.label(RichText::new(t.monitores_lendo).strong().size(17.0));
                });
            });
            return;
        };
        self.cabecalho_dos_monitores(ui, &cenas, &situacao);
        peca_que_some(ui, situacao.perguntando, |ui| {
            let cor = tema::paleta(ui).em_texto(tema::AMBAR);
            ui.colored_label(cor, RichText::new(t.responda_no_aviso).strong());
            ui.add_space(8.0);
        });
        self.cartoes_das_cenas(ui, &cenas, &situacao);
        ui.add_space(4.0);
        nota(ui, t.monitores_gesto_ajuda);
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        let escolhida = self.monitores.escolhida.and_then(|id| cenas.cena(id));
        if let Some(cena) = escolhida.or_else(|| cenas.lista().first()) {
            self.ajustes_da_cena(ui, &cenas, cena, &situacao);
        }
        self.monitores.situacao = Some(situacao);
    }

    fn cabecalho_dos_monitores(&mut self, ui: &mut Ui, cenas: &Cenas, situacao: &Situacao) {
        let t = t();
        let padrao = Cenas::padrao(&mesa_do_padrao(cenas, situacao));
        let confirmando = self.monitores.confirmando == Some(Confirmacao::Restaurar);
        let mut resposta = None;
        desenho::cabecalho_com_lado(ui, t.tela_monitores, t.monitores_ajuda, |ui| {
            let texto = if confirmando {
                t.restaurar_mesmo
            } else {
                t.restaurar_o_padrao
            };
            let botao = egui::Button::new(texto);
            resposta = Some(ui.add_enabled(padrao != *cenas, botao));
        });
        let Some(resposta) = resposta else {
            return;
        };
        if self.confirmado(&resposta, Confirmacao::Restaurar) {
            self.mudar_as_cenas(padrao);
            self.monitores.focar = Some(MESA);
            self.avisar(ui.ctx(), t.cenas_no_padrao);
        } else if resposta.clicked() {
            self.avisar(ui.ctx(), t.restaurar_confirmar);
        }
    }

    /// Um botão que só vale no segundo aperto. Sair dele desiste.
    fn confirmado(&mut self, resposta: &Response, qual: Confirmacao) -> bool {
        let pedida = self.monitores.confirmando == Some(qual);
        if resposta.clicked() {
            resposta.request_focus();
            self.monitores.confirmando = (!pedida).then_some(qual);
            return pedida;
        }
        if pedida && !resposta.has_focus() {
            self.monitores.confirmando = None;
        }
        false
    }

    fn cartoes_das_cenas(&mut self, ui: &mut Ui, cenas: &Cenas, situacao: &Situacao) {
        let a_mostrar = visiveis(cenas, situacao);
        // Quem recebe o foco quando a tela abre: a cena de agora.
        let primeira = a_mostrar
            .iter()
            .find(|cena| situacao.agora == Some(cena.id))
            .or(a_mostrar.first())
            .map(|cena| cena.id);
        if self
            .monitores
            .escolhida
            .is_none_or(|id| a_mostrar.iter().all(|cena| cena.id != id))
        {
            self.monitores.escolhida = primeira;
        }
        let so_um = !situacao.tv_vista;
        let cabe_mais = cenas.lista().len() < MAXIMO;
        let quantos = a_mostrar.len() + usize::from(so_um) + usize::from(cabe_mais);

        let vao = desenho::VAO_ENTRE_CARTOES;
        let largura = ui.available_width();
        let cabem = ((largura + vao) / (MENOR_CARTAO + vao)).floor() as usize;
        let por_linha = cabem.clamp(1, MAIS_POR_LINHA).min(quantos.max(3));
        let n = por_linha as f32;
        let do_cartao = ((largura - (n - 1.0) * vao) / n).floor();
        let mut pedido = None;
        let mut indice = 0;
        while indice < quantos {
            if indice > 0 {
                ui.add_space(vao);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = vao;
                for i in indice..(indice + por_linha).min(quantos) {
                    if let Some(cena) = a_mostrar.get(i) {
                        let resposta = cartao_da_cena(ui, do_cartao, cena, situacao);
                        pedido = pedido.or(self.no_cartao(&resposta, cena.id, primeira));
                    } else if so_um && i == a_mostrar.len() {
                        convite(ui, do_cartao);
                    } else if cartao_de_nova(ui, do_cartao, &self.nome_da_escolhida(cenas))
                        .clicked()
                    {
                        pedido = Some(Pedido::Nova);
                    }
                }
            });
            indice += por_linha;
        }
        match pedido {
            Some(Pedido::Ir(id)) => self.aos_monitores(DaTela::Ir(id)),
            Some(Pedido::Escolher(id)) => self.monitores.escolhida = Some(id),
            Some(Pedido::Nova) => self.criar_uma_cena(ui.ctx(), cenas),
            None => {}
        }
    }

    /// O foco escolhe a cena, e ✕ vai para ela. Com o mouse, o primeiro clique
    /// só escolhe: ninguém troca de monitor sem querer.
    fn no_cartao(&mut self, resposta: &Response, id: u32, primeira: Option<u32>) -> Option<Pedido> {
        if primeira == Some(id) {
            self.foco_inicial(resposta);
        }
        if self.monitores.focar == Some(id) {
            self.monitores.focar = None;
            resposta.request_focus();
        }
        let ja_era = self.monitores.escolhida == Some(id);
        if resposta.clicked() {
            resposta.request_focus();
            return Some(if ja_era {
                Pedido::Ir(id)
            } else {
                Pedido::Escolher(id)
            });
        }
        (resposta.has_focus() && !ja_era).then_some(Pedido::Escolher(id))
    }

    fn nome_da_escolhida(&self, cenas: &Cenas) -> String {
        self.monitores
            .escolhida
            .and_then(|id| cenas.cena(id))
            .map(|cena| cena.nome.texto())
            .unwrap_or_default()
    }

    fn criar_uma_cena(&mut self, ctx: &egui::Context, cenas: &Cenas) {
        let modelo = self.monitores.escolhida.unwrap_or(MESA);
        let mut novas = cenas.clone();
        let Some(id) = novas.nova(modelo) else {
            return;
        };
        let nome = novas.cena(id).map(|cena| cena.nome.texto());
        let aviso = com(
            t().cena_nasceu,
            &[&nome.unwrap_or_default(), &self.nome_da_escolhida(cenas)],
        );
        self.mudar_as_cenas(novas);
        self.monitores.escolhida = Some(id);
        self.monitores.focar = Some(id);
        self.avisar(ctx, &aviso);
    }

    /// O cartão de baixo: o que a cena escolhida guarda.
    fn ajustes_da_cena(&mut self, ui: &mut Ui, cenas: &Cenas, cena: &Cena, situacao: &Situacao) {
        let t = t();
        let computador = &situacao.computador;
        let nome = cena.nome.texto();
        let atual = situacao.agora == Some(cena.id);
        let titulo = if atual { t.como_esta } else { t.o_que_muda_com };
        let mut novas = cenas.clone();
        let mut proximo_nome = false;
        cartao(ui, &com(titulo, &[&nome]), |ui| {
            let falta = computador.falta_a_tv(cena);
            peca_que_some(ui, falta || !atual, |ui| {
                if falta {
                    etiqueta(ui, t.confira_a_tv, Some(tema::AMBAR));
                } else {
                    let texto = com(t.no_cartao_troca, &[&nome]);
                    desenho::lembrete_de_tecla(ui, TeclaDeFace::Xis, &texto, false);
                }
            });
            ui.add_space(8.0);
            let agora = situacao
                .agora
                .filter(|_| !atual)
                .and_then(|id| cenas.cena(id));
            for (esquerda, direita) in [
                (Ajuste::Imagem, Ajuste::Resolucao),
                (Ajuste::Hdr, Ajuste::Confirmar),
                (Ajuste::Lado, Ajuste::Nome),
            ] {
                desenho::colunas_ou_empilhadas(ui, 2, MENOR_COLUNA, |ui, indice| {
                    match if indice == 0 { esquerda } else { direita } {
                        Ajuste::Imagem => ajustar_a_imagem(ui, &mut novas, cena, agora, situacao),
                        Ajuste::Resolucao => {
                            ajustar_a_resolucao(ui, &mut novas, cena, agora, computador);
                        }
                        Ajuste::Lado => ajustar_o_lado(ui, &mut novas, cena),
                        Ajuste::Hdr => {
                            let mut hdr = cena.hdr;
                            if linha_de_chave(ui, "HDR", t.ajuste_hdr_nota, &mut hdr) {
                                novas.mudar(cena.id, |c| c.hdr = hdr);
                            }
                        }
                        Ajuste::Confirmar => {
                            let mut pede = cena.confirmar;
                            let detalhe = if pede {
                                t.confirmar_ligado
                            } else {
                                t.confirmar_desligado
                            };
                            if linha_de_chave(ui, t.ajuste_confirmar, detalhe, &mut pede) {
                                novas.mudar(cena.id, |c| c.confirmar = pede);
                            }
                        }
                        Ajuste::Nome => {
                            proximo_nome |= self.linha_do_nome(ui, &mut novas, cena);
                        }
                    }
                });
                ui.add_space(8.0);
            }
        });
        if proximo_nome && let Some(pronto) = cenas.proximo_nome_pronto(Some(cena.id)) {
            self.monitores.nome = None;
            novas.mudar(cena.id, |c| c.nome = Nome::Pronto(pronto));
        }
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        cartao(ui, &com(t.som_da_cena, &[&nome]), |ui| {
            nota(ui, t.som_da_cena_ajuda);
            ui.add_space(8.0);
            escolher_o_som(ui, &mut novas, cena, computador);
        });
        if novas != *cenas {
            self.mudar_as_cenas(novas);
        }
        if !cena.e_a_mesa() {
            ui.add_space(desenho::VAO_ENTRE_CARTOES);
            self.apagar_a_cena(ui, cena);
        }
    }

    /// O nome: ✕ no botão passa pelos prontos, e com o teclado se escreve
    /// outro no campo. Devolve se é para passar ao próximo nome pronto.
    fn linha_do_nome(&mut self, ui: &mut Ui, novas: &mut Cenas, cena: &Cena) -> bool {
        let p = tema::paleta(ui);
        let mut proximo = false;
        moldura_do_ajuste(ui, |ui| {
            let meio = egui::Layout::right_to_left(egui::Align::Center);
            let tamanho = vec2(ui.available_width(), ALTURA_DO_AJUSTE - 20.0);
            ui.allocate_ui_with_layout(tamanho, meio, |ui| {
                proximo = ui.button(t().proximo_nome).clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.label(RichText::new(t().ajuste_nome).small().color(p.texto_fraco));
                    let mut texto = match self.monitores.nome.take() {
                        Some((id, texto)) if id == cena.id => texto,
                        _ => cena.nome.texto(),
                    };
                    let campo = ui.add(
                        egui::TextEdit::singleline(&mut texto)
                            .char_limit(MAIOR_NOME)
                            .desired_width(f32::INFINITY)
                            .font(FontId::proportional(16.0)),
                    );
                    if campo.changed()
                        && let Some(nome) = Nome::escrito(&texto)
                    {
                        novas.mudar(cena.id, |c| c.nome = nome);
                    }
                    if campo.has_focus() {
                        self.monitores.nome = Some((cena.id, texto));
                    }
                });
            });
        });
        proximo
    }

    fn apagar_a_cena(&mut self, ui: &mut Ui, cena: &Cena) {
        let t = t();
        let nome = cena.nome.texto();
        let qual = Confirmacao::Apagar(cena.id);
        let (titulo, detalhe) = if self.monitores.confirmando == Some(qual) {
            (com(t.apagar_mesmo, &[&nome]), t.apagar_mesmo_nota)
        } else {
            (com(t.apagar_a_cena, &[&nome]), t.apagar_a_cena_nota)
        };
        let resposta = desenho::botao_grande(ui, None, &titulo, detalhe, false, 60.0);
        if self.confirmado(&resposta, qual)
            && let Some(mut cenas) = self.monitores.cenas.clone()
        {
            cenas.apagar(cena.id);
            self.mudar_as_cenas(cenas);
            self.monitores.escolhida = Some(MESA);
            self.monitores.focar = Some(MESA);
            self.avisar(ui.ctx(), &com(t.cena_apagada, &[&nome]));
        }
    }
}

/// O que se ajusta numa cena, além do som.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ajuste {
    Imagem,
    Resolucao,
    Hdr,
    Confirmar,
    Lado,
    Nome,
}

/// As cenas que a tela mostra. Quem só tem um monitor, e nunca teve uma TV,
/// não vê as que dependem dela.
fn visiveis<'a>(cenas: &'a Cenas, situacao: &Situacao) -> Vec<&'a Cena> {
    cenas
        .lista()
        .iter()
        .filter(|cena| situacao.tv_vista || !cena.imagem.usa_a_tv())
        .collect()
}

/// A mesa com que o padrão volta. Longe dela, o som e o HDR de agora não são
/// os dela: ficam os que a cena já guarda.
fn mesa_do_padrao(cenas: &Cenas, situacao: &Situacao) -> MesaDeAgora {
    let guardada = cenas.cena(MESA);
    if situacao.agora == Some(MESA) || guardada.is_none() {
        return situacao.computador.mesa_de_agora();
    }
    MesaDeAgora {
        som: guardada.and_then(|mesa| match &mesa.som {
            Som::Saida(saida) => Some(saida.clone()),
            Som::Continua | Som::DaTv => None,
        }),
        hdr: guardada.is_some_and(|mesa| mesa.hdr),
    }
}

fn altura_do_cartao(largura: f32) -> f32 {
    cena::altura_para(largura - 2.0 * MARGEM) + 116.0
}

/// O fundo e a borda de um cartão que se escolhe.
fn fundo_do_cartao(ui: &Ui, area: Rect, resposta: &Response, atual: bool) {
    let p = tema::paleta(ui);
    let aceso = ui.ctx().animate_bool_with_time(
        resposta.id.with("aceso"),
        resposta.hovered() || resposta.has_focus(),
        0.12,
    );
    let base = if p.escura {
        p.cartao.gamma_multiply(0.9)
    } else {
        p.cartao
    };
    let borda = if atual {
        Stroke::new(2.0, p.destaque)
    } else {
        Stroke::new(1.0, p.borda.lerp_to_gamma(p.destaque, aceso))
    };
    let pintor = ui.painter();
    pintor.rect_filled(
        area,
        tema::RAIO_DO_CARTAO,
        base.lerp_to_gamma(p.destaque, 0.10 * aceso),
    );
    pintor.rect_stroke(area, tema::RAIO_DO_CARTAO, borda, StrokeKind::Inside);
}

/// Uma peça que aparece e some com a troca. O egui conta as peças da tela para
/// saber quem é quem: sem contar também a que não está, as de baixo viravam
/// outras, e quem está com o controle perdia o foco no meio da troca.
fn peca_que_some(ui: &mut Ui, aparece: bool, conteudo: impl FnOnce(&mut Ui)) {
    if aparece {
        ui.scope(conteudo);
    } else {
        ui.skip_ahead_auto_ids(1);
    }
}

fn cartao_da_cena(ui: &mut Ui, largura: f32, cena: &Cena, situacao: &Situacao) -> Response {
    let t = t();
    let p = tema::paleta(ui);
    let computador = &situacao.computador;
    let atual = situacao.agora == Some(cena.id);
    let falta = computador.falta_a_tv(cena);
    let nome = cena.nome.texto();
    let (area, resposta) =
        ui.allocate_exact_size(vec2(largura, altura_do_cartao(largura)), Sense::click());
    desenho::anotar_o_raio(ui, resposta.id, f32::from(tema::RAIO_DO_CARTAO));
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &nome));
    if ui.is_rect_visible(area) {
        fundo_do_cartao(ui, area, &resposta, atual);
        let dentro = area.shrink(MARGEM);
        let figura = Rect::from_min_size(
            dentro.min,
            vec2(dentro.width(), cena::altura_para(dentro.width())),
        );
        let tv = match (computador.tv().is_some(), situacao.tv_vista) {
            (true, _) => Tv::Presente,
            (false, true) => Tv::Falta,
            (false, false) => Tv::Nenhuma,
        };
        cena::desenhar(ui.painter(), figura, cena.imagem, tv, &p);
        let mut y = figura.bottom() + 12.0;
        let etiqueta = if atual {
            Some((t.cena_de_agora, p.destaque))
        } else if falta {
            Some((t.sem_tv, tema::AMBAR))
        } else {
            None
        };
        let mut limite = dentro.right();
        if let Some((texto, cor)) = etiqueta {
            limite = etiqueta_na_direita(ui, pos2(dentro.right(), y + 11.0), texto, cor) - 8.0;
        }
        texto_cortado(ui, pos2(dentro.left(), y), limite, &nome, 18.0, p.texto);
        y += 25.0;
        let linha = detalhe(computador, cena, None);
        texto_cortado(
            ui,
            pos2(dentro.left(), y),
            dentro.right(),
            &linha,
            13.5,
            p.texto_fraco,
        );
        cena::desenhar_o_gesto(
            ui.painter(),
            pos2(dentro.left(), dentro.bottom() - 10.0),
            cena.lado,
            20.0,
            &p,
        );
        som_na_direita(
            ui,
            pos2(dentro.right(), dentro.bottom() - 10.0),
            dentro.left() + cena::largura_do_gesto(20.0) + 14.0,
            &nome_do_som(&cena.som),
        );
    }
    resposta.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Escreve numa linha só, com reticências se não couber até `limite`.
fn texto_cortado(
    ui: &Ui,
    inicio: egui::Pos2,
    limite: f32,
    texto: &str,
    tamanho: f32,
    cor: egui::Color32,
) {
    let mut trabalho = egui::text::LayoutJob::simple_singleline(
        texto.to_owned(),
        FontId::proportional(tamanho),
        cor,
    );
    trabalho.wrap = egui::text::TextWrapping::truncate_at_width((limite - inicio.x).max(20.0));
    let galeria = ui.painter().layout_job(trabalho);
    ui.painter().galley(inicio, galeria, cor);
}

/// O som que a cena guarda, em poucas palavras. Vazio quando ela não mexe nele.
fn nome_do_som(som: &Som) -> String {
    match som {
        Som::Continua => String::new(),
        Som::DaTv => t().som_da_tv.to_owned(),
        Som::Saida(saida) => saida.nome.clone(),
    }
}

/// O som, encostado na direita e sem passar de `limite`.
fn som_na_direita(ui: &Ui, direita: egui::Pos2, limite: f32, texto: &str) {
    if texto.is_empty() {
        return;
    }
    let cor = tema::paleta(ui).texto_fraco;
    let mut trabalho =
        egui::text::LayoutJob::simple_singleline(texto.to_owned(), FontId::proportional(13.0), cor);
    trabalho.wrap = egui::text::TextWrapping::truncate_at_width((direita.x - limite).max(20.0));
    let galeria = ui.painter().layout_job(trabalho);
    let inicio = direita - vec2(galeria.size().x, galeria.size().y / 2.0);
    ui.painter().galley(inicio, galeria, cor);
}

/// Uma etiqueta que termina em `direita`. Devolve onde ela começa.
fn etiqueta_na_direita(ui: &Ui, direita: egui::Pos2, texto: &str, cor: egui::Color32) -> f32 {
    let pintor = ui.painter();
    let letra = tema::paleta(ui).em_texto(cor);
    let galeria = pintor.layout_no_wrap(texto.to_owned(), FontId::proportional(12.0), letra);
    let tamanho = galeria.size() + vec2(16.0, 6.0);
    let area = Rect::from_min_size(
        pos2(direita.x - tamanho.x, direita.y - tamanho.y / 2.0),
        tamanho,
    );
    pintor.rect_filled(area, tamanho.y / 2.0, cor.gamma_multiply(0.18));
    pintor.galley(area.min + vec2(8.0, 3.0), galeria, letra);
    area.left()
}

fn cartao_de_nova(ui: &mut Ui, largura: f32, modelo: &str) -> Response {
    let t = t();
    let p = tema::paleta(ui);
    let (area, resposta) =
        ui.allocate_exact_size(vec2(largura, altura_do_cartao(largura)), Sense::click());
    desenho::anotar_o_raio(ui, resposta.id, f32::from(tema::RAIO_DO_CARTAO));
    resposta.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), t.nova_cena)
    });
    if ui.is_rect_visible(area) {
        let aceso = resposta.hovered() || resposta.has_focus();
        let cor = if aceso { p.destaque } else { p.texto_fraco };
        contorno_tracejado(ui, area, cor);
        let meio = area.center() - vec2(0.0, 24.0);
        let traco = Stroke::new(2.4, cor);
        let pintor = ui.painter();
        pintor.line_segment([meio - vec2(11.0, 0.0), meio + vec2(11.0, 0.0)], traco);
        pintor.line_segment([meio - vec2(0.0, 11.0), meio + vec2(0.0, 11.0)], traco);
        pintor.text(
            meio + vec2(0.0, 32.0),
            Align2::CENTER_CENTER,
            t.nova_cena,
            FontId::proportional(18.0),
            p.texto,
        );
        no_meio(ui, area, meio.y + 48.0, &com(t.nova_cena_nota, &[&modelo]));
    }
    resposta.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// No lugar da TV de quem só tem um monitor.
fn convite(ui: &mut Ui, largura: f32) {
    let t = t();
    let p = tema::paleta(ui);
    let (area, _) =
        ui.allocate_exact_size(vec2(largura, altura_do_cartao(largura)), Sense::hover());
    contorno_tracejado(ui, area, p.texto_fraco.gamma_multiply(0.6));
    crate::icones::desenhar(
        ui.painter(),
        Rect::from_center_size(area.center() - vec2(0.0, 62.0), vec2(44.0, 44.0)),
        Icone::Monitores,
        p.texto_fraco,
    );
    ui.painter().text(
        area.center() - vec2(0.0, 22.0),
        Align2::CENTER_CENTER,
        t.so_um_monitor,
        FontId::proportional(16.0),
        p.texto,
    );
    no_meio(ui, area, area.center().y - 6.0, t.so_um_monitor_nota);
}

/// Texto pequeno, centrado e quebrado dentro do cartão.
fn no_meio(ui: &Ui, area: Rect, topo: f32, texto: &str) {
    let cor = tema::paleta(ui).texto_fraco;
    let mut trabalho = egui::text::LayoutJob::simple(
        texto.to_owned(),
        FontId::proportional(13.0),
        cor,
        area.width() - 2.0 * MARGEM,
    );
    trabalho.halign = egui::Align::Center;
    let galeria = ui.painter().layout_job(trabalho);
    ui.painter()
        .galley(pos2(area.center().x, topo), galeria, cor);
}

fn contorno_tracejado(ui: &Ui, area: Rect, cor: egui::Color32) {
    let area = area.shrink(1.0);
    let cantos = [
        area.left_top(),
        area.right_top(),
        area.right_bottom(),
        area.left_bottom(),
        area.left_top(),
    ];
    ui.painter().extend(egui::Shape::dashed_line(
        &cantos,
        Stroke::new(1.4, cor),
        6.0,
        6.0,
    ));
}

/// A caixa de um ajuste.
fn moldura_do_ajuste(ui: &mut Ui, conteudo: impl FnOnce(&mut Ui)) {
    let p = tema::paleta(ui);
    egui::Frame::new()
        .fill(p.tecla.gamma_multiply(0.45))
        .corner_radius(RAIO_DO_AJUSTE)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(ALTURA_DO_AJUSTE - 20.0);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), conteudo);
        });
}

fn linha_de_chave(ui: &mut Ui, rotulo: &str, detalhe: &str, ligado: &mut bool) -> bool {
    let mut mudou = false;
    moldura_do_ajuste(ui, |ui| {
        mudou = desenho::linha_com_chave(ui, rotulo, detalhe, ligado);
    });
    mudou
}

/// Uma linha em que ✕ passa para a próxima opção. Com uma opção só, ela
/// apenas mostra.
fn linha_de_opcoes(
    ui: &mut Ui,
    rotulo: &str,
    valor: &str,
    nota: Option<&str>,
    (qual, quantas): (usize, usize),
) -> bool {
    let p = tema::paleta(ui);
    let sentido = if quantas > 1 {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (area, resposta) =
        ui.allocate_exact_size(vec2(ui.available_width(), ALTURA_DO_AJUSTE), sentido);
    desenho::anotar_o_raio(ui, resposta.id, RAIO_DO_AJUSTE);
    resposta.widget_info(|| {
        let texto = format!("{rotulo}: {valor}");
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), texto)
    });
    if ui.is_rect_visible(area) {
        let aceso = quantas > 1 && (resposta.hovered() || resposta.has_focus());
        let fundo = p.tecla.gamma_multiply(if aceso { 0.8 } else { 0.45 });
        ui.painter().rect_filled(area, RAIO_DO_AJUSTE, fundo);
        let dentro = area.shrink2(vec2(14.0, 10.0));
        texto_cortado(ui, dentro.min, dentro.right(), rotulo, 12.5, p.texto_fraco);
        let bolinhas = if quantas > 1 { 96.0 } else { 0.0 };
        texto_cortado(
            ui,
            dentro.min + vec2(0.0, 19.0),
            dentro.right() - bolinhas,
            valor,
            16.5,
            p.texto,
        );
        if let Some(nota) = nota {
            ui.painter().text(
                dentro.right_top(),
                Align2::RIGHT_TOP,
                nota,
                FontId::proportional(12.5),
                p.texto_fraco,
            );
        }
        cena::bolinhas(
            ui.painter(),
            pos2(dentro.right() - 42.0, dentro.min.y + 30.0),
            qual,
            quantas,
            &p,
        );
    }
    resposta.clicked()
}

fn nome_da_imagem(imagem: Imagem) -> &'static str {
    let t = t();
    match imagem {
        Imagem::Mesa => t.so_na_mesa,
        Imagem::Tv => t.so_na_tv,
        Imagem::LadoALado => t.lado_a_lado,
        Imagem::Igual => t.imagem_igual,
    }
}

fn nome_do_modo(modo: Option<Modo>) -> String {
    modo.map_or_else(|| t().resolucao_do_windows.to_owned(), Modo::nome)
}

fn ajustar_a_imagem(
    ui: &mut Ui,
    novas: &mut Cenas,
    cena: &Cena,
    agora: Option<&Cena>,
    situacao: &Situacao,
) {
    let opcoes: &[Imagem] = if cena.e_a_mesa() || !situacao.tv_vista {
        &[Imagem::Mesa]
    } else {
        &Imagem::TODAS
    };
    let qual = opcoes.iter().position(|i| *i == cena.imagem).unwrap_or(0);
    let nota = agora
        .filter(|agora| agora.imagem != cena.imagem)
        .map(|agora| com(t().ajuste_agora, &[&nome_da_imagem(agora.imagem)]));
    if linha_de_opcoes(
        ui,
        t().ajuste_imagem,
        nome_da_imagem(cena.imagem),
        nota.as_deref(),
        (qual, opcoes.len()),
    ) {
        let imagem = opcoes[(qual + 1) % opcoes.len()];
        novas.mudar(cena.id, |c| por_a_imagem(c, imagem));
    }
}

/// Outra imagem, outro monitor: a resolução de antes não vale mais, e só a TV
/// pede confirmação, porque é nela que a imagem pode chegar onde ninguém vê.
fn por_a_imagem(cena: &mut Cena, imagem: Imagem) {
    cena.imagem = imagem;
    cena.modo = None;
    cena.confirmar = imagem == Imagem::Tv;
    if !imagem.usa_a_tv() && cena.som == Som::DaTv {
        cena.som = Som::Continua;
    }
}

fn ajustar_a_resolucao(
    ui: &mut Ui,
    novas: &mut Cenas,
    cena: &Cena,
    agora: Option<&Cena>,
    computador: &Computador,
) {
    let t = t();
    let opcoes = resolucoes_da(cena, computador);
    let qual = opcoes.iter().position(|m| *m == cena.modo).unwrap_or(0);
    let nota = if opcoes.len() < 2 && cena.imagem.tem_resolucao() {
        Some(t.resolucoes_com_imagem.to_owned())
    } else {
        agora
            .filter(|agora| agora.imagem == cena.imagem && agora.modo != cena.modo)
            .map(|agora| com(t.ajuste_agora, &[&nome_do_modo(agora.modo)]))
    };
    if linha_de_opcoes(
        ui,
        t.ajuste_resolucao,
        &nome_do_modo(cena.modo),
        nota.as_deref(),
        (qual, opcoes.len()),
    ) {
        let modo = opcoes[(qual + 1) % opcoes.len()];
        novas.mudar(cena.id, |c| c.modo = modo);
    }
}

/// As resoluções que a cena pode ter: a do sistema, as do monitor dela e a que
/// já está guardada, mesmo que ele não a mostre agora.
fn resolucoes_da(cena: &Cena, computador: &Computador) -> Vec<Option<Modo>> {
    let mut opcoes = vec![None];
    opcoes.extend(computador.resolucoes(cena.imagem).into_iter().map(Some));
    if !opcoes.contains(&cena.modo) {
        opcoes.push(cena.modo);
    }
    opcoes
}

fn ajustar_o_lado(ui: &mut Ui, novas: &mut Cenas, cena: &Cena) {
    let t = t();
    let opcoes: &[Lado] = if cena.e_a_mesa() {
        &[Lado::Esquerda]
    } else {
        &Lado::TODOS
    };
    let qual = opcoes.iter().position(|l| *l == cena.lado).unwrap_or(0);
    let nome = match cena.lado {
        Lado::Esquerda => t.lado_esquerda,
        Lado::Cima => t.lado_cima,
        Lado::Direita => t.lado_direita,
        Lado::Baixo => t.lado_baixo,
    };
    if linha_de_opcoes(
        ui,
        t.ajuste_lado,
        nome,
        Some(t.ajuste_lado_nota),
        (qual, opcoes.len()),
    ) {
        let lado = opcoes[(qual + 1) % opcoes.len()];
        novas.mudar(cena.id, |c| c.lado = lado);
    }
}

/// Uma linha da lista de saídas de som.
struct OpcaoDeSom {
    som: Som,
    nome: String,
    nota: &'static str,
}

/// O que a cena pode fazer com o som: deixar como está, usar a TV ou uma das
/// saídas que o sistema mostra. A guardada continua na lista desligada.
fn opcoes_de_som(cena: &Cena, computador: &Computador) -> Vec<OpcaoDeSom> {
    let t = t();
    let da_tv = computador.saida_da_tv();
    let em_uso = |id: &str| {
        if computador.saida_em_uso.as_deref() == Some(id) {
            t.em_uso_agora
        } else {
            ""
        }
    };
    let mut opcoes = vec![OpcaoDeSom {
        som: Som::Continua,
        nome: t.som_continua.to_owned(),
        nota: "",
    }];
    if cena.imagem.usa_a_tv() || cena.som == Som::DaTv {
        opcoes.push(OpcaoDeSom {
            som: Som::DaTv,
            nome: da_tv.map_or_else(
                || t.som_da_tv.to_owned(),
                |saida| format!("{} · {}", t.som_da_tv, saida.nome),
            ),
            nota: da_tv.map_or("", |saida| em_uso(&saida.id)),
        });
    }
    for saida in &computador.saidas {
        // A da TV já está na lista, com o nome que vale até com ela apagada.
        if da_tv == Some(saida) && cena.imagem.usa_a_tv() {
            continue;
        }
        opcoes.push(OpcaoDeSom {
            som: Som::Saida(SaidaEscolhida::nova(&saida.id, &saida.nome)),
            nome: saida.nome.clone(),
            nota: em_uso(&saida.id),
        });
    }
    if let Som::Saida(escolhida) = &cena.som
        && computador.saidas.iter().all(|s| s.id != escolhida.id)
    {
        opcoes.push(OpcaoDeSom {
            som: cena.som.clone(),
            nome: if escolhida.nome.is_empty() {
                t.saida_sem_nome.to_owned()
            } else {
                escolhida.nome.clone()
            },
            nota: t.desligada_agora,
        });
    }
    opcoes
}

/// É a mesma saída? O nome dela pode ter mudado no sistema.
fn mesmo_som(a: &Som, b: &Som) -> bool {
    match (a, b) {
        (Som::Saida(a), Som::Saida(b)) => a.id == b.id,
        _ => a == b,
    }
}

fn escolher_o_som(ui: &mut Ui, novas: &mut Cenas, cena: &Cena, computador: &Computador) {
    let opcoes = opcoes_de_som(cena, computador);
    for par in opcoes.chunks(2) {
        desenho::colunas_ou_empilhadas(ui, 2, MENOR_COLUNA, |ui, indice| {
            if let Some(opcao) = par.get(indice)
                && linha_de_som(ui, opcao, mesmo_som(&opcao.som, &cena.som))
            {
                novas.mudar(cena.id, |c| c.som = opcao.som.clone());
            }
        });
        ui.add_space(8.0);
    }
}

fn linha_de_som(ui: &mut Ui, opcao: &OpcaoDeSom, escolhida: bool) -> bool {
    const ALTURA: f32 = 46.0;
    let p = tema::paleta(ui);
    let (area, resposta) =
        ui.allocate_exact_size(vec2(ui.available_width(), ALTURA), Sense::click());
    desenho::anotar_o_raio(ui, resposta.id, RAIO_DO_AJUSTE);
    resposta.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::RadioButton,
            ui.is_enabled(),
            escolhida,
            &opcao.nome,
        )
    });
    if ui.is_rect_visible(area) {
        let aceso = resposta.hovered() || resposta.has_focus();
        let pintor = ui.painter();
        pintor.rect_filled(
            area,
            RAIO_DO_AJUSTE,
            p.tecla.gamma_multiply(if aceso { 0.8 } else { 0.45 }),
        );
        let bola = pos2(area.left() + 24.0, area.center().y);
        if escolhida {
            pintor.circle_filled(bola, 9.0, p.destaque);
            pintor.circle_filled(bola, 3.6, p.sobre_destaque);
        } else {
            pintor.circle_stroke(bola, 8.0, Stroke::new(1.8, p.texto_fraco));
        }
        let mut limite = area.right() - 14.0;
        if !opcao.nota.is_empty() {
            let galeria = pintor.layout_no_wrap(
                opcao.nota.to_owned(),
                FontId::proportional(12.5),
                p.texto_fraco,
            );
            limite -= galeria.size().x;
            let y = area.center().y - galeria.size().y / 2.0;
            pintor.galley(pos2(limite, y), galeria, p.texto_fraco);
            limite -= 10.0;
        }
        texto_cortado(
            ui,
            pos2(area.left() + 44.0, area.center().y - 10.0),
            limite,
            &opcao.nome,
            15.5,
            p.texto,
        );
    }
    resposta.clicked()
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::interface::ligacao::testes::{Residente, ligados};
    use crate::monitores::computador::testes::{mesa_e_tv, modo};
    use crate::monitores::mensagens::testes::situacao;

    const SOFA: u32 = 3;

    /// A tela inteira, sem janela.
    struct Tela {
        ctx: egui::Context,
        app: Aplicativo,
        janela: eframe::Frame,
        tempo: f64,
        em_foco: bool,
    }

    impl Tela {
        fn nova(situacao: Situacao) -> (Self, Residente) {
            let ctx = egui::Context::default();
            let cc = eframe::CreationContext::_new_kittest(ctx.clone());
            let (ligacao, ola, residente) = ligados();
            let pagina = format!("--pagina={}", t().tela_monitores);
            let mut app = Aplicativo::novo(&cc, &[pagina], ligacao, ola);
            app.receber_os_monitores(Box::new(situacao));
            let mut tela = Self {
                ctx,
                app,
                janela: eframe::Frame::_new_kittest(),
                tempo: 0.0,
                em_foco: true,
            };
            tela.sossegar();
            (tela, residente)
        }

        /// O que o `main` faz quando a janela fecha para se refazer.
        fn refazer(self) -> Self {
            assert!(self.app.refazendo().is_some(), "a janela não fechou");
            let ctx = egui::Context::default();
            let cc = eframe::CreationContext::_new_kittest(ctx.clone());
            let mut tela = Self {
                app: self.app.em_outra_janela(&cc, &["--pagina=Luz".to_owned()]),
                ctx,
                janela: eframe::Frame::_new_kittest(),
                tempo: 0.0,
                em_foco: true,
            };
            tela.sossegar();
            tela
        }

        fn quadro(&mut self, events: Vec<egui::Event>) {
            self.tempo += 0.05;
            let mut entrada = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040.0, 720.0))),
                time: Some(self.tempo),
                focused: self.em_foco,
                events,
                ..Default::default()
            };
            let ctx = self.ctx.clone();
            self.app.teclado_na_pergunta(&mut entrada.events);
            let mut saida = ctx.run_ui(entrada, |ui| {
                eframe::App::logic(&mut self.app, &ctx, &mut self.janela);
                eframe::App::ui(&mut self.app, ui, &mut self.janela);
            });
            saida.textures_delta.clear();
        }

        fn sossegar(&mut self) {
            for _ in 0..20 {
                self.quadro(Vec::new());
            }
        }

        fn receber(&mut self, situacao: &Situacao) {
            self.app.receber_os_monitores(Box::new(situacao.clone()));
            self.sossegar();
        }

        fn tecla(&mut self, key: egui::Key) {
            let evento = |pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            self.quadro(vec![evento(true)]);
            self.quadro(vec![evento(false)]);
            self.sossegar();
        }

        /// Quem tem o foco, e onde está.
        fn foco(&self) -> Option<(egui::Id, Rect)> {
            let id = self.ctx.memory(|memoria| memoria.focused())?;
            self.ctx.read_response(id).map(|peca| (id, peca.rect))
        }

        fn clicar(&mut self, pos: egui::Pos2) {
            let botao = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.quadro(vec![egui::Event::PointerMoved(pos)]);
            self.quadro(vec![botao(true)]);
            self.quadro(vec![botao(false)]);
            self.sossegar();
        }
    }

    fn padrao() -> Cenas {
        Cenas::padrao(&mesa_e_tv().mesa_de_agora())
    }

    fn cena(cenas: &Cenas, id: u32) -> Cena {
        cenas.cena(id).expect("a cena").clone()
    }

    #[test]
    fn quem_nunca_teve_uma_tv_so_ve_as_cenas_sem_ela() {
        let cenas = padrao();
        let mut situacao = situacao();
        situacao.tv_vista = true;
        assert_eq!(visiveis(&cenas, &situacao).len(), 3);
        situacao.tv_vista = false;
        let ids: Vec<u32> = visiveis(&cenas, &situacao).iter().map(|c| c.id).collect();
        assert_eq!(ids, [MESA]);
    }

    #[test]
    fn a_lista_de_som_mostra_as_saidas_e_a_guardada_mesmo_desligada() {
        let cenas = padrao();
        let mut computador = mesa_e_tv();
        let nomes = |cena: &Cena, computador: &Computador| -> Vec<String> {
            let opcoes = opcoes_de_som(cena, computador);
            opcoes.into_iter().map(|opcao| opcao.nome).collect()
        };
        let mesa = cena(&cenas, MESA);
        let todas: Vec<String> = computador.saidas.iter().map(|s| s.nome.clone()).collect();
        let da_mesa = nomes(&mesa, &computador);
        assert_eq!(da_mesa[0], t().som_continua);
        assert_eq!(da_mesa[1..], todas[..], "todas as que o sistema mostra");
        assert!(nomes(&cena(&cenas, SOFA), &computador)[1].starts_with(t().som_da_tv));

        // A escolhida continua na lista, com o nome, quando some do sistema.
        let mut com_fone = mesa;
        com_fone.som = Som::Saida(SaidaEscolhida::nova("outro", "Fone da sala"));
        computador.saidas.clear();
        let opcoes = opcoes_de_som(&com_fone, &computador);
        let ultima = opcoes.last().expect("a guardada");
        assert_eq!(ultima.nome, "Fone da sala");
        assert_eq!(ultima.nota, t().desligada_agora);
        assert!(mesmo_som(&ultima.som, &com_fone.som));
    }

    #[test]
    fn mudar_a_imagem_esquece_a_resolucao_e_so_a_tv_pede_resposta() {
        let mut sofa = cena(&padrao(), SOFA);
        sofa.modo = Some(modo(3840, 2160, 120));
        por_a_imagem(&mut sofa, Imagem::LadoALado);
        assert_eq!((sofa.modo, sofa.confirmar), (None, false));
        assert_eq!(sofa.som, Som::DaTv);
        por_a_imagem(&mut sofa, Imagem::Mesa);
        assert_eq!(sofa.som, Som::Continua, "sem a TV não há o som dela");
        por_a_imagem(&mut sofa, Imagem::Tv);
        assert!(sofa.confirmar);
    }

    #[test]
    fn a_resolucao_guardada_fica_na_lista_com_a_tv_apagada() {
        let mut sofa = cena(&padrao(), SOFA);
        sofa.modo = Some(modo(3840, 2160, 120));
        let mut computador = mesa_e_tv();
        for tela in &mut computador.telas {
            tela.modos.clear();
        }
        let opcoes = resolucoes_da(&sofa, &computador);
        assert_eq!(opcoes, [None, sofa.modo]);
    }

    #[test]
    fn o_padrao_longe_da_mesa_mantem_o_som_que_ela_guardava() {
        let mut cenas = padrao();
        let fone = SaidaEscolhida::nova("fone novo", "Fone novo");
        cenas.mudar(MESA, |c| {
            c.som = Som::Saida(fone.clone());
            c.hdr = true;
        });
        let mut situacao = situacao();
        situacao.agora = Some(SOFA);
        let mesa = mesa_do_padrao(&cenas, &situacao);
        assert_eq!((mesa.som, mesa.hdr), (Some(fone), true));
        situacao.agora = Some(MESA);
        let mesa = mesa_do_padrao(&cenas, &situacao);
        assert_eq!(mesa, situacao.computador.mesa_de_agora());
    }

    /// Os pedidos da tela, com o de olhar os monitores na frente. Ele só sai
    /// no sistema que tem a troca de monitores.
    fn depois_de_olhar<const N: usize>(pedidos: [DaTela; N]) -> Vec<DaTela> {
        TEM_MONITORES
            .then_some(DaTela::Olhar(true))
            .into_iter()
            .chain(pedidos)
            .collect()
    }

    #[test]
    fn com_o_mouse_o_primeiro_clique_escolhe_e_o_segundo_troca() {
        let mut situacao = situacao();
        situacao.cenas = padrao();
        situacao.computador = mesa_e_tv();
        situacao.agora = Some(MESA);
        situacao.perguntando = false;
        let (mut tela, residente) = Tela::nova(situacao);
        assert_eq!(tela.app.monitores.escolhida, Some(MESA));
        // No meio do terceiro cartão.
        let sofa = pos2(889.0, 230.0);
        tela.clicar(sofa);
        assert_eq!(tela.app.monitores.escolhida, Some(SOFA));
        tela.clicar(sofa);
        drop(tela);
        let trocas: Vec<DaTela> = residente
            .tudo()
            .into_iter()
            .filter_map(|mensagem| match mensagem {
                ParaOResidente::Monitores(pedido) => Some(pedido),
                _ => None,
            })
            .collect();
        assert_eq!(trocas, depois_de_olhar([DaTela::Ir(SOFA)]));
    }

    /// Sem isto, quem está com o controle perde o lugar a cada troca.
    #[test]
    fn o_foco_fica_onde_estava_quando_a_cena_troca() {
        let mut mesa = situacao();
        mesa.cenas = padrao();
        mesa.computador = mesa_e_tv();
        mesa.agora = Some(MESA);
        mesa.perguntando = false;
        let mut perguntando = mesa.clone();
        perguntando.agora = Some(SOFA);
        perguntando.perguntando = true;
        let mut sofa = perguntando.clone();
        sofa.perguntando = false;

        let (mut tela, residente) = Tela::nova(mesa.clone());
        tela.tecla(egui::Key::ArrowRight);
        tela.tecla(egui::Key::ArrowRight);
        assert_eq!(tela.app.monitores.escolhida, Some(SOFA));
        let mut perdidos = Vec::new();
        for descidas in 0..9 {
            if descidas > 0 {
                tela.tecla(egui::Key::ArrowDown);
            }
            let antes = tela.foco().expect("o foco").0;
            for (nome, situacao) in [
                ("a pergunta", &perguntando),
                ("o sofá", &sofa),
                ("a volta", &mesa),
            ] {
                tela.receber(situacao);
                if tela.foco().map(|(id, _)| id) != Some(antes) {
                    perdidos.push((descidas, nome));
                }
            }
        }
        assert_eq!(perdidos, []);
        drop(tela);
        drop(residente);
    }

    /// A mesa, e a mesma mesa com a imagem na TV.
    fn mesa_e_sofa() -> (Situacao, Situacao) {
        let mut mesa = situacao();
        mesa.cenas = padrao();
        mesa.computador = mesa_e_tv();
        mesa.agora = Some(MESA);
        mesa.perguntando = false;
        let mut sofa = mesa.clone();
        sofa.agora = Some(SOFA);
        for tela in &mut sofa.computador.telas {
            tela.ativa = !tela.ativa;
        }
        assert_ne!(mesa.computador, sofa.computador);
        (mesa, sofa)
    }

    #[test]
    fn a_janela_se_refaz_quando_a_imagem_muda_e_volta_como_estava() {
        let (mesa, mut sofa) = mesa_e_sofa();
        sofa.perguntando = true;
        let (mut tela, residente) = Tela::nova(mesa);
        tela.tecla(egui::Key::ArrowRight);
        tela.tecla(egui::Key::ArrowRight);
        tela.tecla(egui::Key::ArrowDown);
        let foco = tela.foco().expect("o foco").0;
        tela.app.receber_os_monitores(Box::new(sofa.clone()));
        tela.quadro(Vec::new());
        assert_eq!(tela.app.refazendo(), None, "o sistema ainda ajeita tudo");
        tela.sossegar();

        let mut tela = tela.refazer();
        assert_eq!(tela.app.pagina, super::super::Pagina::Monitores);
        assert_eq!(tela.foco().map(|(id, _)| id), Some(foco));
        assert_eq!(tela.app.monitores.escolhida, Some(SOFA));
        assert_eq!(tela.app.monitores.situacao.as_deref(), Some(&sofa));
        // Uma vez só: a janela nova já nasceu com a imagem no lugar.
        sofa.perguntando = false;
        tela.receber(&sofa);
        assert_eq!(tela.app.refazendo(), None);
        drop(tela);
        let mensagens = residente.tudo();
        assert!(
            !mensagens.contains(&ParaOResidente::Encerrar),
            "refazer a janela não encerra o aplicativo"
        );
        assert_eq!(
            mensagens
                .iter()
                .filter_map(|mensagem| match mensagem {
                    ParaOResidente::Monitores(DaTela::Olhar(olhar)) => Some(*olhar),
                    _ => None,
                })
                .next_back(),
            TEM_MONITORES.then_some(true),
            "o residente segue olhando os monitores"
        );
    }

    #[test]
    fn a_janela_so_se_refaz_em_foco_e_so_quando_a_imagem_muda() {
        let (mesa, sofa) = mesa_e_sofa();
        let (mut tela, _residente) = Tela::nova(mesa.clone());
        // Outra saída de som, ou um monitor sem imagem que sai, não mexem nela.
        let mut som = mesa;
        som.computador.saida_em_uso = Some("outra".to_owned());
        som.computador.telas.retain(|tela| tela.ativa);
        tela.receber(&som);
        assert_eq!(tela.app.refazendo(), None);
        // Atrás de um jogo ela espera.
        tela.em_foco = false;
        tela.receber(&sofa);
        assert_eq!(tela.app.refazendo(), None);
        tela.em_foco = true;
        tela.quadro(Vec::new());
        assert!(tela.app.refazendo().is_some());
        // O HDR sozinho também conta.
        let mut tela = tela.refazer();
        let mut com_hdr = sofa;
        for tela in com_hdr.computador.telas.iter_mut().filter(|t| t.ativa) {
            tela.hdr = Some(!tela.hdr.unwrap_or(false));
        }
        tela.receber(&com_hdr);
        assert!(tela.app.refazendo().is_some());
        // O aplicativo encerrando vale mais.
        tela.app.imagem.desistir();
        assert_eq!(tela.app.refazendo(), None);
    }

    #[test]
    fn com_a_pergunta_aberta_o_teclado_e_dela() {
        let (_, mut sofa) = mesa_e_sofa();
        sofa.perguntando = true;
        let (mut tela, residente) = Tela::nova(sofa.clone());
        let foco = tela.foco();
        for tecla in [
            egui::Key::ArrowDown,
            egui::Key::ArrowLeft,
            egui::Key::ArrowRight,
            egui::Key::Enter,
            egui::Key::Escape,
        ] {
            tela.tecla(tecla);
        }
        assert_eq!(tela.foco(), foco, "o foco da janela não anda por trás");
        // Respondida, o teclado volta para a janela.
        sofa.perguntando = false;
        tela.receber(&sofa);
        tela.tecla(egui::Key::ArrowDown);
        assert_ne!(tela.foco(), foco);
        drop(tela);
        let pedidos: Vec<DaTela> = residente
            .tudo()
            .into_iter()
            .filter_map(|mensagem| match mensagem {
                ParaOResidente::Monitores(pedido) => Some(pedido),
                _ => None,
            })
            .collect();
        assert_eq!(
            pedidos,
            depois_de_olhar([
                DaTela::NaPergunta(NaPergunta::Focar(true)),
                DaTela::NaPergunta(NaPergunta::Focar(false)),
                DaTela::NaPergunta(NaPergunta::Escolher),
                DaTela::NaPergunta(NaPergunta::Voltar),
            ])
        );
    }

    #[test]
    fn segurar_o_enter_que_pediu_a_cena_nao_responde_a_pergunta() {
        let evento = |pressed, repeat| egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed,
            repeat,
            modifiers: egui::Modifiers::NONE,
        };
        assert_eq!(tecla_da_pergunta(&evento(true, true)), Some(None));
        assert_eq!(tecla_da_pergunta(&evento(false, false)), Some(None));
        assert_eq!(
            tecla_da_pergunta(&evento(true, false)),
            Some(Some(NaPergunta::Escolher))
        );
        assert_eq!(tecla_da_pergunta(&egui::Event::Text("a".to_owned())), None);
    }

    #[test]
    fn o_aperto_que_respondeu_a_pergunta_nao_escolhe_nada_na_janela() {
        let mut dados = crate::demonstracao::relatorio(0.0);
        dados[8] = 0x28;
        let com_xis = ds_nucleo::entrada::interpretar(&dados).expect("relatório");
        let mut monitores = Monitores::default();
        assert!(!monitores.respondendo(Some(&com_xis)), "sem pergunta");
        monitores.situacao = Some(Box::new(situacao()));
        assert!(monitores.respondendo(None));
        if let Some(situacao) = &mut monitores.situacao {
            situacao.perguntando = false;
        }
        assert!(monitores.respondendo(Some(&com_xis)), "ainda apertado");
        assert!(!monitores.respondendo(None));
        assert!(!monitores.respondendo(Some(&com_xis)), "aperto novo");
    }
}
