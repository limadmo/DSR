//! O aviso por cima do jogo na troca de monitor: a faixa do gesto, a pergunta
//! dos 15 segundos e os recados.
//!
//! É um processo à parte, que o residente abre quando há o que mostrar
//! ([`crate::monitores::avisos`]). As mensagens chegam pela entrada padrão, já
//! com os textos prontos, e o clique nos botões da pergunta sai pela saída
//! padrão. Quando a entrada fecha, ele acaba.
//!
//! A janela não tem moldura nem fundo, não aparece na barra de tarefas e não
//! tira o foco do jogo. Só a pergunta aceita o mouse. Um jogo em tela cheia
//! exclusiva cobre tudo, até ela: ali quem avisa é o controle, com a vibração
//! e as luzes.

use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
    ViewportBuilder, ViewportCommand, pos2, vec2,
};

use super::cena::{self, Tv};
use crate::canal;
use crate::idioma::com;
use crate::monitores::avisos::{FICAR, VOLTAR};
use crate::monitores::mensagens::{Cartao, Faixa, NoAviso, Pergunta, Recado};
use crate::monitores::trabalho::andamento;
use crate::monitores::troca::PERGUNTA;
use crate::sistema;
use crate::tema::{self, Paleta};
use crate::video;

/// O tamanho do monitor, quando o sistema não diz.
const MONITOR_PADRAO: Vec2 = vec2(1280.0, 720.0);
/// Altura de monitor, em pontos, em que tudo sai no tamanho desenhado.
const ALTURA_DE_BASE: f32 = 900.0;
/// Intervalo entre quadros com algo se movendo.
const QUADRO: Duration = Duration::from_millis(16);
/// Quanto esperar a janela chegar ao lugar antes de pedir de novo.
const ESPERA_PELO_LUGAR: Duration = Duration::from_millis(300);
/// As cores são sempre as escuras: por cima de um jogo, um cartão branco
/// ofusca.
const CORES: Paleta = Paleta::ESCURA;

/// A mensagem mais nova, e quando chegou. `None` depois que a entrada fechou.
type Caixa = Arc<Mutex<Option<(NoAviso, Instant)>>>;

/// Mostra o que chegar pela entrada padrão, até ela fechar.
///
/// # Errors
///
/// A janela não abriu.
pub fn abrir() -> Result<(), String> {
    let mut entrada = io::stdin();
    // Sem o que mostrar não há por que abrir a janela.
    let Some(primeiro) = proximo(&mut entrada) else {
        return Ok(());
    };
    let caixa: Caixa = Arc::new(Mutex::new(Some((primeiro, Instant::now()))));
    let janela = Arc::new(OnceLock::<egui::Context>::new());
    {
        let (caixa, janela) = (Arc::clone(&caixa), Arc::clone(&janela));
        thread::Builder::new()
            .name("do residente".to_owned())
            .spawn(move || acompanhar(entrada, &caixa, &janela))
            .map_err(|erro| erro.to_string())?;
    }
    let mut resultado = Ok(());
    for tentativa in video::tentativas_transparentes() {
        let opcoes = eframe::NativeOptions {
            viewport: moldura(),
            wgpu_options: tentativa.configuracao.clone(),
            ..Default::default()
        };
        let (caixa, janela) = (Arc::clone(&caixa), Arc::clone(&janela));
        let conferida = &tentativa;
        resultado = eframe::run_native(
            "DSR",
            opcoes,
            Box::new(move |cc| {
                conferida.conferir(cc)?;
                if let Some(janela) = cc.winit_window() {
                    sistema::tirar_a_sombra(janela);
                }
                let _ = janela.set(cc.egui_ctx.clone());
                Ok(Box::new(Aviso::novo(caixa)))
            }),
        );
        if !video::vale_outra(&tentativa, &resultado) {
            break;
        }
    }
    resultado.map_err(|erro| com(crate::idioma::t().erro_janela_nao_abriu, &[&erro]))
}

/// Como criar a janela: por cima de tudo e sem tomar o foco. Ela nasce mínima,
/// e o primeiro quadro, que já sabe o tamanho do monitor, a põe no lugar.
fn moldura() -> ViewportBuilder {
    ViewportBuilder::default()
        .with_title("DSR")
        .with_app_id("dsr")
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_active(false)
        .with_mouse_passthrough(true)
        .with_position(Pos2::ZERO)
        .with_inner_size(vec2(1.0, 1.0))
        .with_min_inner_size(vec2(1.0, 1.0))
}

fn proximo(entrada: &mut impl Read) -> Option<NoAviso> {
    let corpo = canal::ler(entrada).ok()??;
    NoAviso::de_bytes(&corpo).ok()
}

/// Lê as mensagens, até o residente fechar o canal.
fn acompanhar(mut entrada: impl Read, caixa: &Caixa, janela: &OnceLock<egui::Context>) {
    loop {
        let nova = proximo(&mut entrada).map(|aviso| (aviso, Instant::now()));
        let acabou = nova.is_none();
        *caixa.lock().unwrap_or_else(PoisonError::into_inner) = nova;
        if let Some(janela) = janela.get() {
            janela.request_repaint();
        }
        if acabou {
            return;
        }
    }
}

struct Aviso {
    caixa: Caixa,
    /// Onde a janela está, para só mexer nela quando muda.
    lugar: Option<Rect>,
    /// Quando ela foi posta lá.
    pedido: Option<Instant>,
    /// A janela deixa o mouse passar.
    atravessa: bool,
    /// Já se respondeu à pergunta que está na tela.
    respondida: bool,
}

impl Aviso {
    const fn novo(caixa: Caixa) -> Self {
        Self {
            caixa,
            lugar: None,
            pedido: None,
            atravessa: true,
            respondida: false,
        }
    }

    /// Põe a janela no lugar deste aviso.
    fn acomodar(&mut self, ctx: &egui::Context, aviso: &NoAviso, monitor: Vec2) {
        let lugar = lugar_de(aviso, monitor);
        // Logo depois da troca o sistema ainda ajeita as janelas, e pode levar
        // esta para onde não se vê: ela volta para o lugar.
        let saiu = self.pedido.is_none_or(|p| p.elapsed() > ESPERA_PELO_LUGAR)
            && ctx
                .input(|i| i.viewport().outer_rect)
                .is_some_and(|real| (real.min - lugar.min).length() > 3.0);
        if self.lugar != Some(lugar) || saiu {
            self.lugar = Some(lugar);
            self.pedido = Some(Instant::now());
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(lugar.size()));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(lugar.min));
            ctx.request_repaint();
        }
        let atravessa = !matches!(aviso, NoAviso::Pergunta(_));
        if self.atravessa != atravessa {
            self.atravessa = atravessa;
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(atravessa));
        }
    }

    /// A pessoa clicou. O residente responde fechando esta janela ou mandando
    /// o recado.
    fn responder(&mut self, ficar: bool) {
        self.respondida = true;
        let byte = if ficar { FICAR } else { VOLTAR };
        let mut saida = io::stdout();
        let _ = saida.write_all(&[byte]).and_then(|()| saida.flush());
    }
}

impl eframe::App for Aviso {
    fn clear_color(&self, _visuais: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut Ui, _janela: &mut eframe::Frame) {
        let atual = self
            .caixa
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let Some((aviso, chegou)) = atual else {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            return;
        };
        let monitor = ui
            .input(|i| i.viewport().monitor_size)
            .filter(|tamanho| tamanho.x > 1.0 && tamanho.y > 1.0)
            .unwrap_or(MONITOR_PADRAO);
        self.acomodar(ui.ctx(), &aviso, monitor);
        let escala = escala_para(monitor);
        // Enquanto a janela não chega ao tamanho pedido, o que se desenhasse
        // sairia cortado.
        let area = ui.max_rect();
        if self.lugar.is_some_and(|l| area.width() + 2.0 < l.width()) {
            ui.ctx().request_repaint_after(QUADRO);
            return;
        }
        let passou = chegou.elapsed();
        match &aviso {
            NoAviso::Faixa(faixa) => {
                self.respondida = false;
                if faixa.falta_ms.is_some() {
                    ui.ctx().request_repaint_after(QUADRO);
                }
                desenhar_a_faixa(ui, area, faixa, passou, escala);
            }
            NoAviso::Pergunta(pergunta) => {
                ui.ctx().request_repaint_after(2 * QUADRO);
                let resposta = desenhar_a_pergunta(ui, area, pergunta, passou, escala);
                if let Some(ficar) = resposta.filter(|_| !self.respondida) {
                    self.responder(ficar);
                }
            }
            NoAviso::Recado(recado) => {
                self.respondida = false;
                desenhar_o_recado(ui, area, recado, escala);
            }
        }
    }
}

/// Quanto ampliar os desenhos, para se lerem do sofá numa TV e não tomarem um
/// monitor pequeno.
fn escala_para(monitor: Vec2) -> f32 {
    (monitor.y / ALTURA_DE_BASE).clamp(0.8, 3.0)
}

/// Onde a janela fica: a faixa no pé, de ponta a ponta; a pergunta no meio; o
/// recado no alto.
fn lugar_de(aviso: &NoAviso, monitor: Vec2) -> Rect {
    let escala = escala_para(monitor);
    let centrada = |tamanho: Vec2, topo: f32| {
        let tamanho = tamanho.min(monitor);
        Rect::from_min_size(pos2((monitor.x - tamanho.x) / 2.0, topo), tamanho)
    };
    match aviso {
        NoAviso::Faixa(_) => {
            let altura = 164.0 * escala;
            Rect::from_min_size(pos2(0.0, monitor.y - altura), vec2(monitor.x, altura))
        }
        NoAviso::Pergunta(_) => {
            let tamanho = vec2(640.0, 252.0) * escala;
            centrada(tamanho, (monitor.y - tamanho.y) / 2.0)
        }
        NoAviso::Recado(recado) => {
            // Uma estimativa folgada: o cartão encolhe até o texto, e o resto
            // da janela é transparente.
            let linhas = (recado.texto.chars().count() / 56 + 1) as f32;
            centrada(vec2(620.0, 48.0 + 24.0 * linhas) * escala, 28.0 * escala)
        }
    }
}

fn fundo() -> Color32 {
    CORES.fundo_base.gamma_multiply(0.94)
}

/// Texto quebrado em `largura`, a partir de `inicio`. Devolve onde acaba.
fn escrever(ui: &Ui, inicio: Pos2, largura: f32, texto: &str, tamanho: f32, cor: Color32) -> f32 {
    let galeria = ui.painter().layout(
        texto.to_owned(),
        FontId::proportional(tamanho),
        cor,
        largura,
    );
    let fim = inicio.y + galeria.size().y;
    ui.painter().galley(inicio, galeria, cor);
    fim
}

fn desenhar_a_faixa(ui: &Ui, area: Rect, faixa: &Faixa, passou: Duration, e: f32) {
    let pintor = ui.painter();
    pintor.rect_filled(area, 0.0, fundo());
    pintor.line_segment(
        [area.left_top(), area.right_top()],
        Stroke::new(1.5 * e, CORES.borda),
    );
    let dentro = area.shrink2(vec2(28.0, 14.0) * e);
    let meio_do_alto = dentro.top() + 12.0 * e;
    pintor.text(
        pos2(dentro.left(), meio_do_alto),
        Align2::LEFT_CENTER,
        &faixa.titulo,
        FontId::proportional(18.0 * e),
        CORES.texto,
    );
    let cancelar = pintor.text(
        pos2(dentro.right(), meio_do_alto),
        Align2::RIGHT_CENTER,
        &faixa.cancelar,
        FontId::proportional(14.0 * e),
        CORES.texto_fraco,
    );
    if let Some(alvo) = faixa.cartoes.iter().find(|cartao| cartao.alvo) {
        let altura = 19.0 * e;
        let x = cancelar.left() - 8.0 * e - cena::largura_do_gesto(altura);
        cena::desenhar_o_gesto(pintor, pos2(x, meio_do_alto), alvo.lado, altura, &CORES);
    }
    let quantos = faixa.cartoes.len() as f32;
    if faixa.cartoes.is_empty() {
        return;
    }
    let vao = 12.0 * e;
    let topo = dentro.top() + 34.0 * e;
    let largura = ((dentro.width() - vao * (quantos - 1.0)) / quantos).min(420.0 * e);
    let ocupado = largura * quantos + vao * (quantos - 1.0);
    let mut x = dentro.center().x - ocupado / 2.0;
    for cartao in &faixa.cartoes {
        let caixa = Rect::from_min_max(pos2(x, topo), pos2(x + largura, dentro.bottom()));
        let cheio = faixa
            .falta_ms
            .filter(|_| cartao.alvo)
            .map(|ms| andamento(Duration::from_millis(ms.into()).saturating_sub(passou)));
        desenhar_o_cartao(ui, caixa, cartao, cheio, e);
        x += largura + vao;
    }
}

/// Um cartão da faixa. `cheio` é quanto do gesto já foi, de 0 a 1.
fn desenhar_o_cartao(ui: &Ui, caixa: Rect, cartao: &Cartao, cheio: Option<f32>, e: f32) {
    let raio = 14.0 * e;
    let pintor = ui.painter();
    let forca = if cartao.da_para_ir { 1.0 } else { 0.5 };
    pintor.rect_filled(caixa, raio, CORES.cartao);
    if let Some(cheio) = cheio {
        // A barra enche da esquerda para a direita, com os cantos do cartão.
        let mut parte = caixa;
        parte.set_width(caixa.width() * cheio);
        ui.painter().with_clip_rect(parte).rect_filled(
            caixa,
            raio,
            CORES.destaque.gamma_multiply(0.42),
        );
    }
    let borda = if cartao.alvo {
        Stroke::new(2.4 * e, CORES.destaque.gamma_multiply(forca))
    } else {
        Stroke::new(1.2 * e, CORES.borda)
    };
    pintor.rect_stroke(caixa, raio, borda, StrokeKind::Inside);

    let dentro = caixa.shrink(10.0 * e);
    let largura_da_figura = (dentro.height() * 200.0 / 98.0).min(dentro.width() * 0.45);
    let figura = Rect::from_min_size(dentro.min, vec2(largura_da_figura, dentro.height()));
    let tv = if cartao.da_para_ir || !cartao.imagem.usa_a_tv() {
        Tv::Presente
    } else {
        Tv::Falta
    };
    cena::desenhar(pintor, figura, cartao.imagem, tv, &CORES);

    let x = figura.right() + 12.0 * e;
    let recorte = pintor.with_clip_rect(dentro);
    let nome = recorte.text(
        pos2(x, dentro.center().y - 11.0 * e),
        Align2::LEFT_CENTER,
        &cartao.nome,
        FontId::proportional(19.0 * e),
        CORES.texto.gamma_multiply(forca.max(0.7)),
    );
    let linha = dentro.center().y + 13.0 * e;
    cena::direcional(
        pintor,
        pos2(x + 9.0 * e, linha),
        18.0 * e,
        Some(cartao.lado),
        &CORES,
    );
    recorte.text(
        pos2(x + 24.0 * e, linha),
        Align2::LEFT_CENTER,
        &cartao.detalhe,
        FontId::proportional(13.5 * e),
        CORES.texto_fraco,
    );
    let (qual, quantas) = (usize::from(cartao.vez.0), usize::from(cartao.vez.1));
    if quantas > 1 {
        let largura = 9.0 * quantas.min(9) as f32;
        cena::bolinhas(
            &recorte,
            pos2(
                (nome.right() + 14.0 * e + largura / 2.0).min(dentro.right() - largura / 2.0),
                nome.center().y,
            ),
            qual,
            quantas,
            &CORES,
        );
    }
}

/// A pergunta. Devolve o que foi clicado: ficar ou voltar.
fn desenhar_a_pergunta(
    ui: &mut Ui,
    area: Rect,
    pergunta: &Pergunta,
    passou: Duration,
    e: f32,
) -> Option<bool> {
    let cartao = area.shrink(4.0 * e);
    let raio = f32::from(tema::RAIO_DO_CARTAO) * 1.4 * e;
    let pintor = ui.painter();
    pintor.rect_filled(cartao, raio, fundo());
    pintor.rect_stroke(
        cartao,
        raio,
        Stroke::new(1.5 * e, CORES.borda),
        StrokeKind::Inside,
    );
    let dentro = cartao.shrink(24.0 * e);
    let falta = Duration::from_millis(pergunta.falta_ms.into()).saturating_sub(passou);
    let centro = pos2(dentro.left() + 50.0 * e, dentro.top() + 56.0 * e);
    anel(ui, centro, 46.0 * e, falta, e);

    let x = centro.x + 72.0 * e;
    let largura = dentro.right() - x;
    let fim = escrever(
        ui,
        pos2(x, dentro.top() + 8.0 * e),
        largura,
        &pergunta.titulo,
        25.0 * e,
        CORES.texto,
    );
    escrever(
        ui,
        pos2(x, fim + 8.0 * e),
        largura,
        &pergunta.detalhe,
        15.5 * e,
        CORES.texto_fraco,
    );

    let vao = 14.0 * e;
    let altura = 56.0 * e;
    let largura = (dentro.width() - vao) / 2.0;
    let mut resposta = None;
    for (indice, (ficar, texto)) in [(true, &pergunta.ficar), (false, &pergunta.voltar)]
        .into_iter()
        .enumerate()
    {
        let caixa = Rect::from_min_size(
            pos2(
                dentro.left() + (largura + vao) * indice as f32,
                dentro.bottom() - altura,
            ),
            vec2(largura, altura),
        );
        if botao(ui, caixa, texto, ficar, pergunta.foco_em_ficar == ficar, e) {
            resposta = Some(ficar);
        }
    }
    resposta
}

/// O círculo que se esvazia, com os segundos no meio.
fn anel(ui: &Ui, centro: Pos2, raio: f32, falta: Duration, e: f32) {
    let pintor = ui.painter();
    let grossura = 6.0 * e;
    pintor.circle_stroke(centro, raio, Stroke::new(grossura, CORES.tecla));
    let parte = (falta.as_secs_f32() / PERGUNTA.as_secs_f32()).clamp(0.0, 1.0);
    let passos = (parte * 72.0).ceil() as u16;
    let pontos: Vec<Pos2> = (0..=passos)
        .map(|passo| {
            let volta = parte * f32::from(passo) / f32::from(passos.max(1));
            let angulo = std::f32::consts::TAU * (volta - 0.25);
            centro + raio * vec2(angulo.cos(), angulo.sin())
        })
        .collect();
    if parte > 0.0 {
        pintor.add(Shape::line(pontos, Stroke::new(grossura, tema::AMBAR)));
    }
    pintor.text(
        centro,
        Align2::CENTER_CENTER,
        segundos(falta),
        FontId::proportional(34.0 * e),
        CORES.texto,
    );
}

/// Os segundos que faltam, como se contam em voz alta: 15 no começo, 1 no
/// último, 0 só no fim.
fn segundos(falta: Duration) -> u64 {
    falta.as_millis().div_ceil(1000).try_into().unwrap_or(0)
}

/// Um botão da pergunta. O em foco leva a cor, o anel e o ✕, que é o que o
/// aperta. O ○ volta sempre, e por isso aparece em voltar quando o foco não
/// está nele.
fn botao(ui: &mut Ui, caixa: Rect, texto: &str, ficar: bool, em_foco: bool, e: f32) -> bool {
    let resposta = ui.interact(caixa, ui.scope_id().with(ficar), Sense::click());
    let (fundo, cor) = if em_foco {
        (CORES.destaque, CORES.sobre_destaque)
    } else {
        (CORES.tecla, CORES.texto)
    };
    let fundo = if resposta.hovered() {
        fundo.lerp_to_gamma(Color32::WHITE, 0.12)
    } else {
        fundo
    };
    let pintor = ui.painter();
    pintor.rect_filled(caixa, caixa.height() / 2.0, fundo);
    if em_foco {
        let anel = caixa.expand(5.0 * e);
        pintor.rect_stroke(
            anel,
            anel.height() / 2.0,
            Stroke::new(2.5 * e, CORES.destaque),
            StrokeKind::Middle,
        );
    }
    let galeria = pintor.layout_no_wrap(texto.to_owned(), FontId::proportional(18.0 * e), cor);
    let com_simbolo = em_foco || !ficar;
    let simbolo = if com_simbolo { 18.0 * e } else { 0.0 };
    let vao = if com_simbolo { 12.0 * e } else { 0.0 };
    let x = caixa.center().x - (simbolo + vao + galeria.size().x) / 2.0;
    let c = pos2(x + simbolo / 2.0, caixa.center().y);
    let traco = Stroke::new(2.6 * e, cor);
    if em_foco {
        let d = simbolo * 0.38;
        pintor.line_segment([c + vec2(-d, -d), c + vec2(d, d)], traco);
        pintor.line_segment([c + vec2(-d, d), c + vec2(d, -d)], traco);
    } else if com_simbolo {
        pintor.circle_stroke(c, simbolo * 0.42, traco);
    }
    let onde = pos2(x + simbolo + vao, caixa.center().y - galeria.size().y / 2.0);
    pintor.galley(onde, galeria, cor);
    resposta.clicked()
}

fn desenhar_o_recado(ui: &Ui, area: Rect, recado: &Recado, e: f32) {
    let margem = vec2(22.0, 13.0) * e;
    let bolinha = 22.0 * e;
    let galeria = ui.painter().layout(
        recado.texto.clone(),
        FontId::proportional(17.0 * e),
        CORES.texto,
        area.width() - 2.0 * margem.x - bolinha - 4.0 * e,
    );
    let tamanho = galeria.size() + 2.0 * margem + vec2(bolinha, 0.0);
    let cartao = Rect::from_min_size(
        pos2(area.center().x - tamanho.x / 2.0, area.top() + 2.0 * e),
        tamanho,
    );
    let raio = 18.0 * e;
    let pintor = ui.painter();
    pintor.rect_filled(cartao, raio, fundo());
    pintor.rect_stroke(
        cartao,
        raio,
        Stroke::new(1.2 * e, CORES.borda),
        StrokeKind::Inside,
    );
    let cor = if recado.bom { tema::VERDE } else { tema::AMBAR };
    pintor.circle_filled(
        pos2(cartao.left() + margem.x + 5.0 * e, cartao.center().y),
        5.0 * e,
        cor,
    );
    pintor.galley(
        cartao.min + margem + vec2(bolinha, 0.0),
        galeria,
        CORES.texto,
    );
}

#[cfg(test)]
mod testes {
    use super::*;

    fn recado(texto: &str) -> NoAviso {
        NoAviso::Recado(Recado {
            texto: texto.to_owned(),
            bom: true,
        })
    }

    #[test]
    fn cada_aviso_cabe_no_monitor_e_fica_no_seu_lugar() {
        let faixa = NoAviso::Faixa(Faixa {
            titulo: String::new(),
            cancelar: String::new(),
            falta_ms: None,
            cartoes: Vec::new(),
        });
        let pergunta = NoAviso::Pergunta(Pergunta {
            titulo: String::new(),
            detalhe: String::new(),
            ficar: String::new(),
            voltar: String::new(),
            falta_ms: 0,
            foco_em_ficar: false,
        });
        for monitor in [
            vec2(3840.0, 2160.0),
            vec2(1920.0, 1080.0),
            vec2(1280.0, 720.0),
            vec2(640.0, 480.0),
        ] {
            let tela = Rect::from_min_size(Pos2::ZERO, monitor).expand(0.01);
            for aviso in [
                &faixa,
                &pergunta,
                &recado("curto"),
                &recado(&"a ".repeat(90)),
            ] {
                assert!(tela.contains_rect(lugar_de(aviso, monitor)), "{aviso:?}");
            }
            let no_pe = lugar_de(&faixa, monitor);
            assert!((no_pe.bottom() - monitor.y).abs() < 0.01);
            assert!((no_pe.width() - monitor.x).abs() < 0.01);
            // A faixa não chega à metade da tela: o jogo continua à vista.
            assert!(no_pe.height() < monitor.y * 0.4);
        }
    }

    #[test]
    fn o_recado_comprido_ganha_mais_linhas() {
        let monitor = vec2(1920.0, 1080.0);
        let curto = lugar_de(&recado("curto"), monitor).height();
        let comprido = lugar_de(&recado(&"palavra ".repeat(16)), monitor).height();
        assert!(comprido > curto);
    }

    #[test]
    fn a_contagem_comeca_em_quinze_e_so_chega_a_zero_no_fim() {
        assert_eq!(segundos(PERGUNTA), 15);
        assert_eq!(segundos(Duration::from_millis(14_001)), 15);
        assert_eq!(segundos(Duration::from_millis(14_000)), 14);
        assert_eq!(segundos(Duration::from_millis(1)), 1);
        assert_eq!(segundos(Duration::ZERO), 0);
    }

    #[test]
    fn a_leitura_troca_o_aviso_e_acaba_quando_o_canal_fecha() {
        let (entrada, mut escrita) = io::pipe().expect("cano");
        canal::escrever(&mut escrita, &recado("um").para_bytes()).expect("escrever");
        canal::escrever(&mut escrita, &recado("dois").para_bytes()).expect("escrever");
        let caixa: Caixa = Arc::new(Mutex::new(None));
        let mut entrada = entrada;
        assert_eq!(proximo(&mut entrada), Some(recado("um")));
        let leitura = {
            let caixa = Arc::clone(&caixa);
            thread::spawn(move || acompanhar(entrada, &caixa, &OnceLock::new()))
        };
        let prazo = Instant::now() + Duration::from_secs(2);
        while caixa.lock().expect("caixa").is_none() {
            assert!(Instant::now() < prazo, "não chegou");
            thread::sleep(Duration::from_millis(2));
        }
        let aviso = caixa.lock().expect("caixa").clone().map(|(aviso, _)| aviso);
        assert_eq!(aviso, Some(recado("dois")));
        drop(escrita);
        leitura.join().expect("leitura");
        assert!(caixa.lock().expect("caixa").is_none());
    }
}
