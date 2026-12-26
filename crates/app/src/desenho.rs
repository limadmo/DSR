//! Peças visuais: cartões, navegação, chave liga/desliga, cartões de tema e
//! o controle desenhado, que acende e se mexe com o controle de verdade.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Pos2, Rect, Response, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2, lerp, pos2, vec2,
};
use std::collections::VecDeque;
use std::time::Duration;

use ds_nucleo::entrada::{ALTURA_DO_TOUCHPAD, Entrada, LARGURA_DO_TOUCHPAD};

use crate::tema::{self, Paleta, Tema};

/// Duração das animações das teclas, em segundos.
const ANIMACAO_DA_TECLA: f32 = 0.14;
/// Quantos pontos o rastro de um analógico guarda.
const RASTRO_DO_ANALOGICO: usize = 14;
/// Quantos pontos o rastro de um dedo guarda.
const RASTRO_DO_DEDO: usize = 28;

// ---------------------------------------------------------------------------
// Peças gerais

/// Um cartão com título, ocupando a largura disponível.
pub fn cartao<R>(ui: &mut Ui, titulo: &str, conteudo: impl FnOnce(&mut Ui) -> R) -> R {
    let p = tema::paleta(ui);
    let fundo = if p.escura {
        p.cartao.gamma_multiply(0.9)
    } else {
        p.cartao
    };
    egui::Frame::new()
        .fill(fundo)
        .stroke(Stroke::new(1.0, p.borda))
        .corner_radius(tema::RAIO_DO_CARTAO)
        .inner_margin(20)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // De cima para baixo, sem esticar: em colunas o egui justifica, e o
            // texto quebrado sai com as letras espaçadas.
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                if !titulo.is_empty() {
                    ui.label(RichText::new(titulo).strong().size(17.0).color(p.texto));
                    ui.add_space(2.0);
                }
                conteudo(ui)
            })
            .inner
        })
        .inner
}

/// Vão entre cartões empilhados.
pub const VAO_ENTRE_CARTOES: f32 = 12.0;
/// Menor trilha de um deslizante, numa janela estreita.
const MENOR_TRILHA: f32 = 56.0;
/// Lugar do número de um deslizante, como "100%".
const CAIXA_DO_NUMERO: f32 = 76.0;

/// Cartões lado a lado quando cada coluna tem pelo menos `minimo` de largura;
/// numa janela estreita, um embaixo do outro. `conteudo` recebe o índice.
pub fn colunas_ou_empilhadas(
    ui: &mut Ui,
    quantas: usize,
    minimo: f32,
    mut conteudo: impl FnMut(&mut Ui, usize),
) {
    let espaco = ui.spacing().item_spacing.x;
    let n = quantas as f32;
    if ui.available_width() + 0.5 >= n * minimo + (n - 1.0) * espaco {
        ui.columns(quantas, |colunas| {
            for (indice, coluna) in colunas.iter_mut().enumerate() {
                conteudo(coluna, indice);
            }
        });
    } else {
        for indice in 0..quantas {
            if indice > 0 {
                ui.add_space(VAO_ENTRE_CARTOES);
            }
            conteudo(ui, indice);
        }
    }
}

/// Altura de um cartão do resumo da página Controle.
const ALTURA_DO_RESUMO: f32 = 112.0;
/// Menor largura de um cartão do resumo. Com menos, a faixa vai para duas
/// colunas.
const MENOR_RESUMO: f32 = 150.0;

/// Faixa de cartões do resumo: todos numa linha quando cada um ganha pelo
/// menos [`MENOR_RESUMO`]; senão, duas colunas. `cartao` recebe o índice e a
/// largura do cartão.
pub fn faixa_de_resumo(ui: &mut Ui, quantos: usize, mut cartao: impl FnMut(&mut Ui, usize, f32)) {
    let vao = VAO_ENTRE_CARTOES;
    let largura = ui.available_width();
    let cabem_todos = largura + 0.5 >= quantos as f32 * (MENOR_RESUMO + vao) - vao;
    let por_linha = if cabem_todos { quantos } else { quantos.min(2) }.max(1);
    let n = por_linha as f32;
    let largura_do_cartao = ((largura - (n - 1.0) * vao) / n).floor();
    let mut indice = 0;
    while indice < quantos {
        if indice > 0 {
            ui.add_space(vao);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = vao;
            for i in indice..(indice + por_linha).min(quantos) {
                cartao(ui, i, largura_do_cartao);
            }
        });
        indice += por_linha;
    }
}

/// Cartão pequeno do resumo: ícone e título em cima, `conteudo` embaixo.
/// Clicável, acende a borda sob o mouse e mostra uma seta.
pub fn cartao_de_resumo(
    ui: &mut Ui,
    largura: f32,
    icone: crate::icones::Icone,
    titulo: &str,
    clicavel: bool,
    conteudo: impl FnOnce(&mut Ui),
) -> Response {
    let p = tema::paleta(ui);
    let sentido = if clicavel {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resposta) = ui.allocate_exact_size(vec2(largura, ALTURA_DO_RESUMO), sentido);
    anotar_o_raio(ui, resposta.id, f32::from(tema::RAIO_DO_CARTAO));
    let sobre = clicavel && resposta.hovered();
    let t = ui
        .ctx()
        .animate_bool_with_time(resposta.id.with("sobre"), sobre, 0.12);
    let fundo = if p.escura {
        p.cartao.gamma_multiply(0.9)
    } else {
        p.cartao
    };
    let pintor = ui.painter().clone();
    pintor.rect_filled(rect, tema::RAIO_DO_CARTAO, fundo);
    pintor.rect_stroke(
        rect,
        tema::RAIO_DO_CARTAO,
        Stroke::new(1.0, p.borda.lerp_to_gamma(p.destaque, t * 0.8)),
        StrokeKind::Inside,
    );
    let dentro = rect.shrink2(vec2(16.0, 14.0));
    let cor_do_titulo = p.texto_fraco.lerp_to_gamma(p.texto, t);
    let meio_do_titulo = dentro.top() + 8.0;
    crate::icones::desenhar(
        &pintor,
        Rect::from_center_size(pos2(dentro.left() + 8.0, meio_do_titulo), vec2(16.0, 16.0)),
        icone,
        cor_do_titulo.lerp_to_gamma(p.destaque_em_texto(), t),
    );
    pintor.text(
        pos2(dentro.left() + 24.0, meio_do_titulo),
        Align2::LEFT_CENTER,
        titulo,
        FontId::proportional(14.0),
        cor_do_titulo,
    );
    if clicavel {
        pintor.text(
            pos2(dentro.right() + 2.0 * t, meio_do_titulo),
            Align2::RIGHT_CENTER,
            "›",
            FontId::proportional(18.0),
            p.texto_fraco.lerp_to_gamma(p.destaque_em_texto(), t),
        );
    }
    let area = Rect::from_min_max(pos2(dentro.left(), dentro.top() + 24.0), dentro.max);
    let mut filho = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(area)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    filho.set_clip_rect(area.intersect(ui.clip_rect()));
    // O texto de dentro não se seleciona, para o clique ser do cartão.
    filho.style_mut().interaction.selectable_labels = false;
    // Texto que não cabe na largura termina em reticências, sem quebrar.
    filho.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    filho.spacing_mut().interact_size.y = 20.0;
    filho.spacing_mut().item_spacing.y = 4.0;
    conteudo(&mut filho);
    if clicavel {
        resposta.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resposta
    }
}

/// Botão grande, para ler e acertar de longe (issue 56): título e, embaixo,
/// uma linha de detalhe. Ocupa a largura disponível e tem pelo menos
/// `altura_minima`. O `primario` vem cheio da cor de destaque: é a primeira
/// ação da tela. Com `icone`, ele vem à esquerda do texto.
pub fn botao_grande(
    ui: &mut Ui,
    icone: Option<crate::icones::Icone>,
    titulo: &str,
    detalhe: &str,
    primario: bool,
    altura_minima: f32,
) -> Response {
    const MARGEM: Vec2 = vec2(20.0, 14.0);
    const VAO: f32 = 3.0;
    let p = tema::paleta(ui);
    let largura = ui.available_width();
    let (cor_do_titulo, cor_do_detalhe) = if primario {
        (p.sobre_destaque, p.sobre_destaque.gamma_multiply(0.85))
    } else {
        (p.texto, p.texto_fraco)
    };
    let recuo = if icone.is_some() { 36.0 } else { 0.0 };
    let dentro = (largura - 2.0 * MARGEM.x - recuo).max(40.0);
    let galeria_do_titulo = ui.painter().layout(
        titulo.to_owned(),
        FontId::proportional(18.0),
        cor_do_titulo,
        dentro,
    );
    let galeria_do_detalhe = (!detalhe.is_empty()).then(|| {
        ui.painter().layout(
            detalhe.to_owned(),
            FontId::proportional(13.5),
            cor_do_detalhe,
            dentro,
        )
    });
    let altura_do_texto = galeria_do_titulo.size().y
        + galeria_do_detalhe
            .as_ref()
            .map_or(0.0, |g| VAO + g.size().y);
    let altura = (altura_do_texto + 2.0 * MARGEM.y).max(altura_minima);
    let (rect, resposta) = ui.allocate_exact_size(vec2(largura, altura), Sense::click());
    anotar_o_raio(ui, resposta.id, f32::from(tema::RAIO_DO_CARTAO));
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), titulo));
    if ui.is_rect_visible(rect) {
        let aceso = resposta.hovered() || resposta.has_focus();
        let t = ui
            .ctx()
            .animate_bool_with_time(resposta.id.with("aceso"), aceso, 0.12);
        let fundo = if primario {
            p.destaque
        } else if p.escura {
            p.cartao
                .gamma_multiply(0.9)
                .lerp_to_gamma(p.destaque, 0.10 * t)
        } else {
            p.cartao.lerp_to_gamma(p.destaque, 0.10 * t)
        };
        let pintor = ui.painter();
        pintor.rect_filled(rect, tema::RAIO_DO_CARTAO, fundo);
        pintor.rect_stroke(
            rect,
            tema::RAIO_DO_CARTAO,
            Stroke::new(1.0, p.borda.lerp_to_gamma(p.destaque, t)),
            StrokeKind::Inside,
        );
        let topo = rect.center().y - altura_do_texto / 2.0;
        let altura_do_titulo = galeria_do_titulo.size().y;
        if let Some(icone) = icone {
            crate::icones::desenhar(
                pintor,
                Rect::from_center_size(
                    pos2(rect.left() + MARGEM.x + 11.0, rect.center().y),
                    Vec2::splat(22.0),
                ),
                icone,
                cor_do_titulo.lerp_to_gamma(p.destaque_em_texto(), if primario { 0.0 } else { t }),
            );
        }
        pintor.galley(
            pos2(rect.left() + MARGEM.x + recuo, topo),
            galeria_do_titulo,
            cor_do_titulo,
        );
        if let Some(galeria) = galeria_do_detalhe {
            pintor.galley(
                pos2(
                    rect.left() + MARGEM.x + recuo,
                    topo + altura_do_titulo + VAO,
                ),
                galeria,
                cor_do_detalhe,
            );
        }
    }
    resposta.on_hover_cursor(CursorIcon::PointingHand)
}

/// As teclas do controle que navegam pela janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeclaDeFace {
    Xis,
    Circulo,
    Triangulo,
    Quadrado,
}

/// Lembrete do rodapé: o símbolo da tecla do controle e o que ela faz. O
/// `clicavel` dá para clicar com o mouse, mas não entra no caminho do foco.
pub fn lembrete_de_tecla(ui: &mut Ui, tecla: TeclaDeFace, texto: &str, clicavel: bool) -> Response {
    const CAIXA: f32 = 24.0;
    let p = tema::paleta(ui);
    let galeria =
        ui.painter()
            .layout_no_wrap(texto.to_owned(), FontId::proportional(14.0), p.texto_fraco);
    let tamanho = vec2(CAIXA + 8.0 + galeria.size().x, CAIXA);
    let sentido = if clicavel {
        Sense::CLICK
    } else {
        Sense::hover()
    };
    let (rect, resposta) = ui.allocate_exact_size(tamanho, sentido);
    if ui.is_rect_visible(rect) {
        let cor = if clicavel && resposta.hovered() {
            p.destaque
        } else {
            p.texto
        };
        let pintor = ui.painter();
        let caixa = Rect::from_min_size(rect.min, Vec2::splat(CAIXA));
        pintor.rect_filled(caixa, 7.0, p.tecla);
        pintor.rect_stroke(caixa, 7.0, Stroke::new(1.0, p.borda), StrokeKind::Inside);
        let c = caixa.center();
        let traco = Stroke::new(1.8, cor);
        match tecla {
            TeclaDeFace::Xis => {
                let d = 5.0;
                pintor.line_segment([c + vec2(-d, -d), c + vec2(d, d)], traco);
                pintor.line_segment([c + vec2(-d, d), c + vec2(d, -d)], traco);
            }
            TeclaDeFace::Circulo => {
                pintor.circle_stroke(c, 5.5, traco);
            }
            TeclaDeFace::Triangulo => {
                let pontos = vec![c + vec2(0.0, -6.0), c + vec2(6.0, 4.5), c + vec2(-6.0, 4.5)];
                pintor.add(egui::Shape::closed_line(pontos, traco));
            }
            TeclaDeFace::Quadrado => {
                pintor.rect_stroke(
                    Rect::from_center_size(c, Vec2::splat(10.0)),
                    1.0,
                    traco,
                    StrokeKind::Middle,
                );
            }
        }
        pintor.galley(
            pos2(
                caixa.right() + 8.0,
                rect.center().y - galeria.size().y / 2.0,
            ),
            galeria,
            p.texto_fraco,
        );
    }
    if clicavel {
        resposta.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resposta
    }
}

/// Bolinha de cor, do tamanho de uma linha de texto.
pub fn bolinha(ui: &mut Ui, cor: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 6.0, cor);
}

/// Deslizante com o número e o nome ao lado. Numa janela estreita a trilha
/// encolhe, para o conjunto caber na largura.
pub fn deslizante(ui: &mut Ui, deslizante: egui::Slider<'_>, nome: &str) -> Response {
    let fonte = egui::TextStyle::Body.resolve(ui.style());
    let largura_do_nome = ui
        .painter()
        .layout_no_wrap(nome.to_owned(), fonte, Color32::WHITE)
        .size()
        .x;
    let espaco = ui.spacing().item_spacing.x;
    let sobra = ui.available_width() - largura_do_nome - CAIXA_DO_NUMERO - 2.0 * espaco;
    let padrao = ui.spacing().slider_width;
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = sobra.clamp(MENOR_TRILHA, padrao);
        ui.add(deslizante.text(nome))
    })
    .inner
}

/// Anota o raio dos cantos de uma peça própria, para o anel do foco
/// acompanhar o mesmo formato ([`raio_da_peca`]).
pub fn anotar_o_raio(ui: &Ui, id: Id, raio: f32) {
    ui.data_mut(|dados| dados.insert_temp(id.with("raio-dos-cantos"), raio));
}

/// O raio dos cantos da peça `id`: o que ela anotou, ou o das peças prontas
/// do egui (botões, caixas e barras), que é o do tema.
pub fn raio_da_peca(ctx: &egui::Context, id: Id) -> f32 {
    ctx.data(|dados| dados.get_temp(id.with("raio-dos-cantos")))
        .unwrap_or_else(|| f32::from(ctx.global_style().visuals.widgets.inactive.corner_radius.nw))
}

/// Onde fica guardado o título da tela aberta, de um quadro para o outro.
fn id_do_titulo() -> egui::Id {
    egui::Id::unique("titulo-da-tela")
}

/// O título da tela aberta, como a página o deu no último quadro. Quem o
/// mostra é a faixa do alto, na mesma linha da situação do controle: assim o
/// título não gasta uma linha só para ele.
pub fn titulo_da_tela(ctx: &egui::Context) -> Option<String> {
    ctx.data(|dados| dados.get_temp(id_do_titulo()))
}

/// Título e subtítulo de uma página. O título vai para a faixa do alto
/// ([`titulo_da_tela`]); aqui só aparece o subtítulo, se houver.
pub fn cabecalho(ui: &mut Ui, titulo: &str, subtitulo: &str) {
    let p = tema::paleta(ui);
    ui.data_mut(|dados| dados.insert_temp(id_do_titulo(), titulo.to_owned()));
    if !subtitulo.is_empty() {
        ui.label(RichText::new(subtitulo).size(15.0).color(p.texto_fraco));
        ui.add_space(12.0);
    }
}

/// Cabeçalho com algo à direita do subtítulo. O título vai para a faixa do
/// alto, como em [`cabecalho`]. Se a janela for estreita demais para os dois,
/// o lado desce para baixo do subtítulo.
pub fn cabecalho_com_lado(ui: &mut Ui, titulo: &str, subtitulo: &str, lado: impl FnOnce(&mut Ui)) {
    let p = tema::paleta(ui);
    ui.data_mut(|dados| dados.insert_temp(id_do_titulo(), titulo.to_owned()));
    let fonte = FontId::proportional(15.0);
    let largura_do_subtitulo = ui
        .painter()
        .layout_no_wrap(subtitulo.to_owned(), fonte, p.texto_fraco)
        .size()
        .x;
    lados_ou_empilhados(
        ui,
        "cabecalho",
        largura_do_subtitulo,
        |ui| {
            ui.label(RichText::new(subtitulo).size(15.0).color(p.texto_fraco));
        },
        lado,
    );
    ui.add_space(12.0);
}

/// Uma linha com algo à esquerda e algo à direita, como [`egui::Sides`], mas
/// sem um passar por cima do outro: quando a linha não comporta os dois, a
/// direita desce para a linha de baixo, encostada à direita.
///
/// `minimo_da_esquerda` é a largura que a esquerda precisa para ficar
/// legível; se faltar só um pouco, o texto dela é cortado com reticências. A
/// largura da direita é a do quadro anterior (no primeiro, supõe-se que
/// cabe), guardada na memória do egui com o `id` dado.
pub fn lados_ou_empilhados<R>(
    ui: &mut Ui,
    id: impl egui::AsIdSalt,
    minimo_da_esquerda: f32,
    esquerda: impl FnOnce(&mut Ui),
    direita: impl FnOnce(&mut Ui) -> R,
) -> R {
    let id = ui.make_persistent_id(id);
    let largura_da_direita = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
    let folga = 4.0 * ui.spacing().item_spacing.x;
    let cabe = minimo_da_esquerda + folga + largura_da_direita <= ui.available_width();
    let medir = |ui: &mut Ui| {
        let retorno = direita(ui);
        (retorno, ui.min_rect().width())
    };
    let (retorno, largura) = if cabe {
        egui::Sides::new()
            .shrink_left()
            .truncate()
            .show(ui, esquerda, medir)
            .1
    } else {
        esquerda(ui);
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), ui.spacing().interact_size.y),
            egui::Layout::right_to_left(egui::Align::Center),
            medir,
        )
        .inner
    };
    if (largura - largura_da_direita).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(id, largura));
        ui.ctx().request_repaint();
    }
    retorno
}

/// Intervalo entre quadros do que se move sozinho, com a janela em foco.
const QUADRO_EM_FOCO: Duration = Duration::from_millis(33);
/// Intervalo entre quadros do que anda ao vivo, com a janela em segundo
/// plano. Atrás de um jogo em tela cheia a janela não aparece, e o sistema
/// não avisa disso: em segundo plano nada passa de 10 quadros por segundo.
pub const QUADRO_EM_SEGUNDO_PLANO: Duration = Duration::from_millis(100);
/// Intervalo entre quadros da bolinha que respira.
const QUADRO_DA_BOLINHA: Duration = Duration::from_millis(66);

/// Pede o próximo quadro de uma animação que é só enfeite: o balanço do 3D,
/// a bolinha que respira, o girador de espera.
///
/// Só com a janela em foco. Em segundo plano o enfeite para, e a janela
/// aberta atrás das outras não gasta nada com ele (issue 47). Quando a janela
/// volta ao foco, o sistema pede um quadro e a animação recomeça sozinha.
pub fn animar_enfeite(ctx: &egui::Context, intervalo: Duration) {
    if ctx.input(|i| i.focused) {
        ctx.request_repaint_after(intervalo);
    }
}

/// Pede o próximo quadro do que segue o controle em uso (teclas, analógicos,
/// a câmera do 3D, os sensores com o controle na mão): cada quadro da tela
/// com a janela em foco e 10 por segundo em segundo plano.
pub fn animar_ao_vivo(ctx: &egui::Context) {
    if ctx.input(|i| i.focused) {
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(QUADRO_EM_SEGUNDO_PLANO);
    }
}

/// Pede o próximo quadro de um medidor ao vivo (sensores, voz, luz animada):
/// 30 por segundo com a janela em foco e 10 em segundo plano.
pub fn animar_medidor(ctx: &egui::Context) {
    let intervalo = if ctx.input(|i| i.focused) {
        QUADRO_EM_FOCO
    } else {
        QUADRO_EM_SEGUNDO_PLANO
    };
    ctx.request_repaint_after(intervalo);
}

/// Girador de espera, com o desenho do `Spinner` do egui. O do egui pede um
/// quadro a cada volta da tela enquanto aparece; este é enfeite, e segue
/// [`animar_enfeite`].
pub fn girador(ui: &mut Ui) {
    let lado = ui.spacing().interact_size.y;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(lado), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    animar_enfeite(ui.ctx(), QUADRO_EM_FOCO);
    let raio = lado * 0.5 - 2.0;
    let pontos = (raio.round() as u32).clamp(8, 128);
    let tempo = ui.input(|i| i.time);
    let inicio = tempo * std::f64::consts::TAU;
    let fim = inicio + 240f64.to_radians() * tempo.sin();
    let linha: Vec<Pos2> = (0..pontos)
        .map(|i| {
            let angulo = lerp(inicio..=fim, f64::from(i) / f64::from(pontos));
            let (seno, cosseno) = angulo.sin_cos();
            rect.center() + raio * vec2(cosseno as f32, seno as f32)
        })
        .collect();
    let cor = ui.visuals().strong_text_color();
    ui.painter()
        .add(egui::Shape::line(linha, egui::Stroke::new(3.0, cor)));
}

/// Texto de apoio, em cor fraca.
pub fn nota(ui: &mut Ui, texto: &str) {
    let cor = tema::paleta(ui).texto_fraco;
    ui.label(RichText::new(texto).small().color(cor));
}

/// Etiqueta em forma de pílula, para dados curtos.
pub fn etiqueta(ui: &mut Ui, texto: &str, cor: Option<Color32>) {
    let p = tema::paleta(ui);
    let (fundo, letra) = match cor {
        Some(cor) => (cor.gamma_multiply(0.18), p.em_texto(cor)),
        None => (p.tecla, p.texto_fraco),
    };
    egui::Frame::new()
        .fill(fundo)
        .corner_radius(CornerRadius::same(255))
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(texto).small().strong().color(letra));
        });
}

/// Texto de aviso, em âmbar.
pub fn aviso(ui: &mut Ui, texto: impl Into<String>) {
    let cor = tema::paleta(ui).em_texto(tema::AMBAR);
    ui.colored_label(cor, texto.into());
}

/// Chave liga/desliga.
pub fn chave(ui: &mut Ui, ligado: &mut bool) -> Response {
    let tamanho = vec2(46.0, 26.0);
    let (rect, mut resposta) = ui.allocate_exact_size(tamanho, Sense::click());
    // A chave é uma pílula: o anel também.
    anotar_o_raio(ui, resposta.id, tamanho.y / 2.0);
    if resposta.clicked() {
        *ligado = !*ligado;
        resposta.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let p = tema::paleta(ui);
        let t = ui
            .ctx()
            .animate_bool_with_time(resposta.id, *ligado, ANIMACAO_DA_TECLA);
        let raio = 0.5 * rect.height();
        let fundo = p.tecla.lerp_to_gamma(p.destaque, t);
        let pintor = ui.painter();
        if t > 0.0 {
            // Brilho curto: passa pouco da chave (dono, 21/12/2026).
            tema::brilho(
                pintor,
                rect.center(),
                rect.width() * 0.66,
                p.destaque,
                0.3 * t,
            );
        }
        pintor.rect_filled(rect, raio, fundo);
        let x = lerp((rect.left() + raio)..=(rect.right() - raio), t);
        pintor.circle_filled(pos2(x, rect.center().y), raio - 4.0, Color32::WHITE);
    }
    resposta.on_hover_cursor(CursorIcon::PointingHand)
}

/// Linha com rótulo à esquerda e chave à direita. Devolve se mudou.
///
/// A chave entra primeiro; o texto ocupa o que sobra e quebra a linha, para
/// nunca ficar embaixo da chave.
pub fn linha_com_chave(ui: &mut Ui, rotulo: &str, detalhe: &str, ligado: &mut bool) -> bool {
    let mut mudou = false;
    egui::Sides::new().shrink_left().wrap().show(
        ui,
        |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(rotulo).strong());
                if !detalhe.is_empty() {
                    nota(ui, detalhe);
                }
            });
        },
        |ui| {
            mudou = chave(ui, ligado).changed();
        },
    );
    mudou
}

/// Bolinha de situação. Com `pulsar`, respira devagar.
pub fn ponto(ui: &mut Ui, cor: Color32, pulsar: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
    let intensidade = if pulsar {
        let tempo = ui.input(|i| i.time) as f32;
        animar_enfeite(ui.ctx(), QUADRO_DA_BOLINHA);
        0.25 + 0.35 * (0.5 + 0.5 * (tempo * 3.0).sin())
    } else {
        0.35
    };
    tema::brilho(ui.painter(), rect.center(), 9.0, cor, intensidade);
    ui.painter().circle_filled(rect.center(), 4.5, cor);
}

/// Passo de um item da barra lateral, com folga.
pub const PASSO_DO_ITEM: f32 = 46.0;
/// Vão entre dois itens da barra lateral.
const VAO_ENTRE_ITENS: f32 = 8.0;

/// Item da barra lateral, com fundo e marca animados. `altura` é o passo até
/// o próximo item ([`PASSO_DO_ITEM`] com folga); quem chama zera o
/// `item_spacing` vertical.
pub fn item_de_navegacao(
    ui: &mut Ui,
    icone: crate::icones::Icone,
    texto: &str,
    selecionado: bool,
    altura: f32,
) -> Response {
    let p = tema::paleta(ui).barra();
    let largura = ui.available_width();
    // `altura` inclui o vão até o próximo item; a pílula fica com o resto.
    let corpo = (altura - VAO_ENTRE_ITENS).max(altura * 0.82);
    let (rect, resposta) = ui.allocate_exact_size(vec2(largura, corpo), Sense::click());
    anotar_o_raio(ui, resposta.id, 12.0);
    resposta.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), texto));
    ui.add_space(altura - corpo);
    let t_sel = ui
        .ctx()
        .animate_bool_with_time(resposta.id.with("sel"), selecionado, 0.2);
    let t_sobre = ui.ctx().animate_bool_with_time(
        resposta.id.with("sobre"),
        resposta.hovered() || resposta.has_focus(),
        0.12,
    );
    let pintor = ui.painter();
    let fundo = p
        .realce
        .gamma_multiply(0.16 * t_sel + 0.08 * t_sobre * (1.0 - t_sel));
    pintor.rect_filled(rect, 12, fundo);
    if t_sel > 0.0 {
        let altura = 22.0 * t_sel;
        let barra =
            Rect::from_center_size(pos2(rect.left() + 3.0, rect.center().y), vec2(4.0, altura));
        tema::brilho(pintor, barra.center(), 12.0, p.marca, 0.5 * t_sel);
        pintor.rect_filled(barra, 2, p.marca);
    }
    let cor = p.texto_fraco.lerp_to_gamma(p.texto, t_sel.max(t_sobre));
    crate::icones::desenhar(
        pintor,
        Rect::from_center_size(pos2(rect.left() + 29.0, rect.center().y), vec2(19.0, 19.0)),
        icone,
        cor.lerp_to_gamma(p.marca, t_sel),
    );
    pintor.text(
        pos2(rect.left() + 50.0, rect.center().y),
        Align2::LEFT_CENTER,
        texto,
        FontId::proportional(15.5),
        cor,
    );
    resposta.on_hover_cursor(CursorIcon::PointingHand)
}

/// Bateria pequena, com a carga em cor.
pub fn bateria(ui: &mut Ui, percentual: u8) {
    let p = tema::paleta(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(30.0, 14.0), Sense::hover());
    let corpo = Rect::from_min_max(rect.min, pos2(rect.right() - 3.0, rect.bottom()));
    let pintor = ui.painter();
    pintor.rect_stroke(
        corpo,
        3,
        Stroke::new(1.2, p.texto_fraco),
        StrokeKind::Inside,
    );
    pintor.rect_filled(
        Rect::from_center_size(pos2(rect.right() - 1.5, rect.center().y), vec2(2.0, 5.0)),
        1,
        p.texto_fraco,
    );
    let fracao = f32::from(percentual.min(100)) / 100.0;
    let cor = cor_da_carga(percentual);
    let cheio = Rect::from_min_max(
        corpo.min + vec2(2.5, 2.5),
        pos2(
            lerp((corpo.left() + 2.5)..=(corpo.right() - 2.5), fracao),
            corpo.bottom() - 2.5,
        ),
    );
    pintor.rect_filled(cheio, 1, cor);
}

/// Cor da carga da bateria.
pub fn cor_da_carga(percentual: u8) -> Color32 {
    if percentual <= 15 {
        tema::VERMELHO
    } else if percentual <= 35 {
        tema::AMBAR
    } else {
        tema::VERDE
    }
}

/// O aplicativo em miniatura, nas cores de `a`: a barra da esquerda com o
/// item aberto, um título, um cartão com uma chave ligada e um botão. Quem
/// olha vê a janela como ela fica com o tema (dono, 21/12/2026, issue 56:
/// a miniatura de antes, um controle estilizado, não dizia nada).
fn miniatura_do_aplicativo(pintor: &egui::Painter, m: Rect, a: &Paleta) {
    // O fundo, em degradê. A malha não tem cantos redondos.
    let mut malha = egui::Mesh::default();
    malha.colored_vertex(m.left_top(), a.fundo_topo);
    malha.colored_vertex(m.right_top(), a.fundo_topo);
    malha.colored_vertex(m.left_bottom(), a.fundo_base);
    malha.colored_vertex(m.right_bottom(), a.fundo_base);
    malha.add_triangle(0, 1, 2);
    malha.add_triangle(1, 3, 2);
    pintor.add(malha);
    let linha = |x: f32, y: f32, largura: f32, altura: f32, cor: Color32| {
        pintor.rect_filled(
            Rect::from_min_size(pos2(x, y), vec2(largura, altura)),
            altura / 2.0,
            cor,
        );
    };

    // A barra da esquerda: três itens, o do meio aberto.
    let b = a.barra();
    let barra = (m.width() * 0.24).clamp(34.0, 60.0);
    pintor.rect_filled(
        Rect::from_min_max(m.min, pos2(m.left() + barra, m.bottom())),
        0,
        b.fundo,
    );
    for (indice, aberto) in [false, true, false].into_iter().enumerate() {
        let y = m.top() + 10.0 + indice as f32 * 17.0;
        let item = Rect::from_min_size(pos2(m.left() + 5.0, y), vec2(barra - 10.0, 12.0));
        if aberto {
            pintor.rect_filled(item, 4, b.realce.gamma_multiply(0.22));
            linha(item.left(), item.top() + 2.0, 2.5, 8.0, b.marca);
        }
        let cor = if aberto { b.texto } else { b.texto_fraco };
        linha(
            item.left() + 7.0,
            item.center().y - 1.5,
            item.width() - 14.0,
            3.0,
            cor.gamma_multiply(if aberto { 0.9 } else { 0.55 }),
        );
    }

    // A tela: o título, um cartão com dois textos e a chave, e um botão.
    let x = m.left() + barra + 10.0;
    let largura = m.right() - 10.0 - x;
    linha(x, m.top() + 9.0, largura * 0.34, 4.5, a.texto);
    let cartao = Rect::from_min_size(pos2(x, m.top() + 20.0), vec2(largura, 26.0));
    pintor.rect_filled(cartao, 5, a.cartao);
    pintor.rect_stroke(cartao, 5, Stroke::new(1.0, a.borda), StrokeKind::Inside);
    linha(
        cartao.left() + 7.0,
        cartao.top() + 8.0,
        largura * 0.4,
        3.0,
        a.texto,
    );
    linha(
        cartao.left() + 7.0,
        cartao.top() + 15.5,
        largura * 0.28,
        3.0,
        a.texto_fraco,
    );
    let chave = Rect::from_min_size(
        pos2(cartao.right() - 27.0, cartao.center().y - 5.5),
        vec2(20.0, 11.0),
    );
    pintor.rect_filled(chave, 5.5, a.destaque);
    pintor.circle_filled(
        pos2(chave.right() - 5.5, chave.center().y),
        3.5,
        Color32::WHITE,
    );
    let botao = Rect::from_min_size(pos2(x, m.top() + 51.0), vec2(largura * 0.3, 10.0));
    pintor.rect_filled(botao, 5, a.destaque);
    linha(
        botao.left() + 6.0,
        botao.center().y - 1.25,
        botao.width() - 12.0,
        2.5,
        a.sobre_destaque,
    );
    let outro = Rect::from_min_size(
        pos2(botao.right() + 6.0, botao.top()),
        vec2(largura * 0.22, 10.0),
    );
    pintor.rect_filled(outro, 5, a.tecla);
}

/// Cartão de escolha de tema, com uma miniatura do aplicativo nas cores dele.
pub fn cartao_de_tema(ui: &mut Ui, tema_do_cartao: Tema, selecionado: bool) -> Response {
    let atual = tema::paleta(ui);
    let amostra = tema_do_cartao.paleta(ui.ctx().system_theme() == Some(egui::Theme::Dark));
    let largura = ui.available_width();
    let (rect, resposta) = ui.allocate_exact_size(vec2(largura, 132.0), Sense::click());
    anotar_o_raio(ui, resposta.id, f32::from(tema::RAIO_DO_CARTAO));
    let t_sel = ui
        .ctx()
        .animate_bool_with_time(resposta.id.with("sel"), selecionado, 0.2);
    let t_sobre =
        ui.ctx()
            .animate_bool_with_time(resposta.id.with("sobre"), resposta.hovered(), 0.12);
    let pintor = ui.painter();
    if t_sel > 0.0 {
        tema::brilho(
            pintor,
            rect.center(),
            rect.width() * 0.55,
            atual.destaque,
            0.22 * t_sel,
        );
    }
    pintor.rect_filled(rect, tema::RAIO_DO_CARTAO, atual.cartao);
    let miniatura = Rect::from_min_max(
        rect.min + vec2(10.0, 10.0),
        pos2(rect.right() - 10.0, rect.top() + 78.0),
    );
    if tema_do_cartao == Tema::Sistema {
        // Metade clara, metade escura: é o que "seguir o sistema" quer dizer.
        miniatura_do_aplicativo(pintor, miniatura, &tema_do_cartao.paleta(false));
        let escura = Rect::from_min_max(pos2(miniatura.center().x, miniatura.top()), miniatura.max);
        miniatura_do_aplicativo(
            &pintor.with_clip_rect(escura),
            miniatura,
            &tema_do_cartao.paleta(true),
        );
    } else {
        miniatura_do_aplicativo(pintor, miniatura, &amostra);
    }
    // Nome e descrição cabem na largura do cartão; o que sobrar vira "…".
    let largura_do_texto = rect.width() - 28.0;
    let mut cortado = false;
    for (texto, tamanho, cor, altura) in [
        (tema_do_cartao.nome(), 15.0, atual.texto, 96.0),
        (tema_do_cartao.descricao(), 12.0, atual.texto_fraco, 116.0),
    ] {
        let mut trabalho = egui::text::LayoutJob::simple_singleline(
            texto.to_owned(),
            FontId::proportional(tamanho),
            cor,
        );
        trabalho.wrap = egui::text::TextWrapping::truncate_at_width(largura_do_texto);
        let galeria = pintor.layout_job(trabalho);
        cortado |= galeria.elided;
        let canto = pos2(
            rect.left() + 14.0,
            rect.top() + altura - galeria.size().y / 2.0,
        );
        pintor.galley(canto, galeria, cor);
    }
    let borda = atual
        .borda
        .lerp_to_gamma(atual.destaque, t_sel.max(0.6 * t_sobre));
    pintor.rect_stroke(
        rect,
        tema::RAIO_DO_CARTAO,
        Stroke::new(1.0 + 1.5 * t_sel, borda),
        StrokeKind::Inside,
    );
    let resposta = resposta.on_hover_cursor(CursorIcon::PointingHand);
    if cortado {
        resposta.on_hover_text(format!(
            "{}: {}",
            tema_do_cartao.nome(),
            tema_do_cartao.descricao()
        ))
    } else {
        resposta
    }
}

// ---------------------------------------------------------------------------
// Rastros

/// O que ficou das últimas posições dos analógicos e dos dedos.
#[derive(Debug, Default)]
pub struct Rastros {
    pub(crate) analogicos: [VecDeque<Vec2>; 2],
    pub(crate) dedos: [VecDeque<Vec2>; 2],
    ids: [Option<u8>; 2],
}

impl Rastros {
    /// Acrescenta o estado mais recente.
    pub fn atualizar(&mut self, entrada: Option<&Entrada>) {
        let Some(entrada) = entrada else {
            *self = Self::default();
            return;
        };
        for (rastro, analogico) in self
            .analogicos
            .iter_mut()
            .zip([entrada.analogico_esquerdo, entrada.analogico_direito])
        {
            rastro.push_back(vec2(
                (f32::from(analogico.x) - 127.5) / 127.5,
                (f32::from(analogico.y) - 127.5) / 127.5,
            ));
            while rastro.len() > RASTRO_DO_ANALOGICO {
                rastro.pop_front();
            }
        }
        for ((rastro, id), toque) in self
            .dedos
            .iter_mut()
            .zip(self.ids.iter_mut())
            .zip(entrada.toques)
        {
            if !toque.ativo {
                rastro.clear();
                *id = None;
                continue;
            }
            if *id != Some(toque.id) {
                rastro.clear();
                *id = Some(toque.id);
            }
            rastro.push_back(vec2(
                f32::from(toque.x.min(LARGURA_DO_TOUCHPAD)) / f32::from(LARGURA_DO_TOUCHPAD),
                f32::from(toque.y.min(ALTURA_DO_TOUCHPAD)) / f32::from(ALTURA_DO_TOUCHPAD),
            ));
            while rastro.len() > RASTRO_DO_DEDO {
                rastro.pop_front();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// O controle desenhado

/// O que o controle desenhado mostra.
pub struct Cena<'a> {
    /// Estado do controle; `None` desenha tudo parado e apagado.
    pub entrada: Option<&'a Entrada>,
    /// Rastros dos analógicos e dos dedos.
    pub rastros: &'a Rastros,
    /// Cor atual da barra de luz.
    pub cor_da_luz: Color32,
    /// LEDs de jogador acesos, bits 0 a 4.
    pub leds_de_jogador: u8,
    /// LED do mudo aceso.
    pub led_do_mudo: bool,
    /// O botão PS aparece no estilo do botão Guia do Xbox (chave "Botão PS
    /// como botão Xbox" ligada).
    pub botao_xbox: bool,
    /// Frente e lados do controle real, em radianos: no 3D, o controle
    /// inclina junto. Zero fora da tela Testar.
    pub inclinacao: [f32; 2],
    /// Tremor do desenho, de 0 a 1, durante o teste de vibração.
    pub tremor: f32,
    /// Lado que vibra: -1 esquerdo, 1 direito, 0 os dois. No 3D, o lado que
    /// vibra sacode mais.
    pub lado_do_tremor: f32,
    /// Largura máxima do desenho.
    pub largura_maxima: f32,
    /// No 3D, a câmera gira até a tecla apertada.
    pub seguir_teclas: bool,
}

/// Animação de uma tecla: 0 parada, 1 apertada.
///
/// A transição suave é do egui, que pede um quadro a cada volta da tela
/// enquanto ela dura. Com a janela em segundo plano não há transição: a
/// tecla vai direto ao estado final, e quem marca o ritmo é
/// [`animar_ao_vivo`] (issue 47).
pub(crate) fn animar(ui: &Ui, id: Id, apertado: bool) -> f32 {
    animar_em(ui, id, apertado, ANIMACAO_DA_TECLA)
}

/// [`animar`] com a duração da transição escolhida, em segundos.
pub(crate) fn animar_em(ui: &Ui, id: Id, apertado: bool, tempo: f32) -> f32 {
    // Com tempo zero o egui vai direto ao valor final e não pede quadro.
    let tempo = if ui.input(|i| i.focused) { tempo } else { 0.0 };
    ui.ctx().animate_bool_with_time(id, apertado, tempo)
}

/// Animação de um valor que segue o controle (curso de gatilho, escala de
/// gráfico): anda até `alvo` em `tempo` segundos. Como em [`animar`], em
/// segundo plano não há transição.
pub(crate) fn animar_valor(ui: &Ui, id: Id, alvo: f32, tempo: f32) -> f32 {
    if ui.input(|i| i.focused) {
        ui.ctx().animate_value_with_time(id, alvo, tempo)
    } else {
        alvo
    }
}

/// O controle inteiro, desenhado como um DualSense. As teclas acendem quando
/// apertadas.
pub fn controle(ui: &mut Ui, cena: &Cena<'_>) {
    crate::dualsense::desenhar(ui, cena);
}

/// Dedos no touchpad, com rastro.
pub(crate) fn dedos(pintor: &egui::Painter, area: Rect, rastros: &Rastros, p: &Paleta) {
    let raio = (area.width() / 18.0).max(4.0);
    for rastro in &rastros.dedos {
        let pontos: Vec<Pos2> = rastro
            .iter()
            .map(|v| {
                pos2(
                    lerp(area.left()..=area.right(), v.x),
                    lerp(area.top()..=area.bottom(), v.y),
                )
            })
            .collect();
        let total = pontos.len().max(1) as f32;
        for (ordem, par) in pontos.windows(2).enumerate() {
            let forca = (ordem as f32 + 1.0) / total;
            if let [a, b] = par {
                pintor.line_segment(
                    [*a, *b],
                    Stroke::new(raio * 0.9 * forca, p.destaque.gamma_multiply(0.45 * forca)),
                );
            }
        }
        if let Some(ultimo) = pontos.last() {
            tema::brilho(pintor, *ultimo, raio * 2.2, p.destaque, 0.7);
            pintor.circle_filled(*ultimo, raio, p.destaque);
            pintor.circle_stroke(*ultimo, raio, Stroke::new(1.5, Color32::WHITE));
        }
    }
}

/// O touchpad sozinho, maior, com os dedos e o rastro.
pub fn touchpad(ui: &mut Ui, rastros: &Rastros, clicado: bool, largura: f32) {
    let p = tema::paleta(ui);
    let largura = largura.min(ui.available_width());
    let altura = largura * f32::from(ALTURA_DO_TOUCHPAD) / f32::from(LARGURA_DO_TOUCHPAD);
    let (resposta, pintor) = ui.allocate_painter(vec2(largura, altura), Sense::hover());
    let rect = resposta.rect;
    let t = animar(ui, resposta.id, clicado);
    pintor.rect(
        rect,
        16,
        p.tecla.lerp_to_gamma(p.destaque, 0.15 * t),
        Stroke::new(1.0 + t, p.borda.lerp_to_gamma(p.destaque, t)),
        StrokeKind::Inside,
    );
    let meio = rect.center().x;
    pintor.line_segment(
        [
            pos2(meio, rect.top() + 14.0),
            pos2(meio, rect.bottom() - 14.0),
        ],
        Stroke::new(1.0, p.texto_fraco.gamma_multiply(0.25)),
    );
    for (texto, x) in [
        (crate::idioma::t().botao_esquerdo, rect.left() + 12.0),
        (crate::idioma::t().botao_direito, meio + 12.0),
    ] {
        pintor.text(
            pos2(x, rect.bottom() - 14.0),
            Align2::LEFT_CENTER,
            texto,
            FontId::proportional(11.5),
            p.texto_fraco.gamma_multiply(0.7),
        );
    }
    dedos(&pintor, rect, rastros, &p);
}

/// Cores dos eixos X, Y e Z nos números e no gráfico dos sensores.
pub const CORES_DOS_EIXOS: [Color32; 3] = [
    Color32::from_rgb(0xF8, 0x71, 0x71),
    Color32::from_rgb(0x4A, 0xDE, 0x80),
    Color32::from_rgb(0x60, 0xA5, 0xFA),
];

/// Os três eixos, cada um com a cor do gráfico, o nome e o valor. Os números
/// têm largura fixa (sinal, `digitos` antes da vírgula e `casas` depois),
/// para não pularem enquanto mudam. Cabendo numa linha, cada eixo ocupa um
/// terço da largura, e os cartões dos sensores ficam com as colunas
/// alinhadas; numa janela estreita, os eixos descem um a um.
pub fn valores_dos_eixos(
    ui: &mut Ui,
    nomes: [&str; 3],
    valores: [f32; 3],
    digitos: usize,
    casas: usize,
    unidade: &str,
) {
    const ENTRE_PARTES: f32 = 6.0;
    const BOLINHA: f32 = 10.0;
    const ENTRE_EIXOS: f32 = 18.0;
    let p = tema::paleta(ui);
    let fonte_do_nome = egui::TextStyle::Body.resolve(ui.style());
    let fonte_do_valor = FontId::monospace(15.0);
    // Sinal, dígitos, vírgula e casas.
    let largura_do_numero = 1 + digitos + usize::from(casas > 0) + casas;
    let textos = valores.map(|valor| format!("{valor:>+largura_do_numero$.casas$} {unidade}"));
    let largura_de = |ui: &Ui, nome: &str, texto: &str| {
        BOLINHA
            + ui.painter()
                .layout_no_wrap(nome.to_owned(), fonte_do_nome.clone(), p.texto_fraco)
                .size()
                .x
            + ui.painter()
                .layout_no_wrap(texto.to_owned(), fonte_do_valor.clone(), p.texto)
                .size()
                .x
            + 2.0 * ENTRE_PARTES
    };
    let larguras = [0, 1, 2].map(|i| largura_de(ui, nomes[i], &textos[i]));
    let maior = larguras.iter().copied().fold(0.0_f32, f32::max);
    let total = ui.available_width();
    let terco = total / 3.0;
    // Em terços, o vão entre os eixos pode ser menor que o da linha que quebra.
    let em_tercos = maior + ENTRE_EIXOS / 2.0 <= terco;
    ui.horizontal_wrapped(|ui| {
        let esquerda = ui.cursor().min.x;
        for (indice, ((nome, texto), cor)) in nomes
            .into_iter()
            .zip(textos)
            .zip(CORES_DOS_EIXOS)
            .enumerate()
        {
            // Bolinha, nome e valor andam juntos: sem lugar para os três na
            // linha, descem juntos para a próxima.
            if !em_tercos && ui.available_size_before_wrap().x < larguras[indice] {
                ui.end_row();
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = ENTRE_PARTES;
                let (rect, _) = ui.allocate_exact_size(vec2(BOLINHA, 20.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 4.0, cor);
                ui.add(
                    egui::Label::new(RichText::new(nome).color(p.texto_fraco))
                        .wrap_mode(egui::TextWrapMode::Extend),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(texto)
                            .font(fonte_do_valor.clone())
                            .color(p.texto),
                    )
                    .wrap_mode(egui::TextWrapMode::Extend),
                );
            });
            if em_tercos {
                if indice < 2 {
                    let proximo = esquerda + terco * (indice + 1) as f32;
                    ui.add_space((proximo - ui.cursor().min.x).max(0.0));
                }
            } else {
                ui.add_space(ENTRE_EIXOS);
            }
        }
    });
}

/// Gráfico das leituras da última `janela` de segundos, uma linha por eixo.
/// A escala cabe o maior valor visto, nunca abaixo de `escala_minima`, e
/// muda devagar.
pub fn grafico(
    ui: &mut Ui,
    pontos: &[(f64, [f32; 3])],
    agora: f64,
    janela: f64,
    escala_minima: f32,
    unidade: &str,
) {
    let p = tema::paleta(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 140.0), Sense::hover());
    let pintor = ui.painter_at(rect);
    pintor.rect_filled(rect, 10, p.tecla.gamma_multiply(0.45));

    let maior = pontos
        .iter()
        .flat_map(|(_, v)| v.iter().map(|x| x.abs()))
        .fold(escala_minima, f32::max);
    let escala = animar_valor(
        ui,
        ui.make_persistent_id(("escala_do_grafico", unidade)),
        escala_redonda(maior),
        0.3,
    );
    let meio = rect.center().y;
    let meia_altura = rect.height() / 2.0 - 12.0;
    let faixa = egui::Rangef::new(rect.left() + 8.0, rect.right() - 8.0);
    for (fracao, forte) in [
        (-1.0, false),
        (-0.5, false),
        (0.0, true),
        (0.5, false),
        (1.0, false),
    ] {
        let cor = if forte {
            p.borda
        } else {
            p.borda.gamma_multiply(0.5)
        };
        pintor.hline(faixa, meio - fracao * meia_altura, Stroke::new(1.0, cor));
    }
    for (eixo, cor) in CORES_DOS_EIXOS.into_iter().enumerate() {
        let linha: Vec<Pos2> = pontos
            .iter()
            .map(|(quando, valores)| {
                let x = rect.right() - ((agora - quando) / janela) as f32 * rect.width();
                let y = meio - (valores[eixo] / escala).clamp(-1.08, 1.08) * meia_altura;
                pos2(x, y)
            })
            .collect();
        if linha.len() >= 2 {
            pintor.add(egui::Shape::line(linha, Stroke::new(1.8, cor)));
        }
    }
    let rotulo = if escala >= 10.0 {
        format!("±{escala:.0} {unidade}")
    } else {
        format!("±{escala:.1} {unidade}")
    };
    pintor.text(
        rect.left_top() + vec2(10.0, 6.0),
        Align2::LEFT_TOP,
        rotulo,
        FontId::proportional(11.0),
        p.texto_fraco,
    );
}

/// A menor escala "redonda" (1, 2 ou 5 vezes uma potência de 10) que cabe
/// `valor`.
fn escala_redonda(valor: f32) -> f32 {
    if !valor.is_finite() || valor <= 0.0 {
        return 1.0;
    }
    let potencia = 10f32.powf(valor.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|passo| passo * potencia)
        .find(|escala| *escala >= valor * 0.999)
        .unwrap_or(10.0 * potencia)
}
