//! O desenho de uma cena: a mesa e a TV, com imagem ou apagadas, e as teclas
//! do gesto que leva a ela. A tela Monitores e o aviso por cima do jogo usam
//! o mesmo.
//!
//! O desenho é pensado numa grade de 200 por 98: um monitor de 27 polegadas à
//! esquerda e uma TV de 65 à direita, na proporção real.

use eframe::egui::{
    Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2,
};

use crate::monitores::cenas::{Imagem, Lado};
use crate::tema::Paleta;

/// Largura e altura do desenho, na grade.
const GRADE: Vec2 = vec2(200.0, 98.0);

/// Altura do desenho para uma largura.
pub fn altura_para(largura: f32) -> f32 {
    largura * GRADE.y / GRADE.x
}

/// O que há para mostrar além da imagem da cena.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tv {
    /// Está ligada ao computador.
    Presente,
    /// A cena a usa, e ela não foi encontrada.
    Falta,
    /// Só há um monitor, e a cena não usa outro: ela não é desenhada.
    Nenhuma,
}

/// Desenha a cena dentro de `area`, centrada.
pub fn desenhar(pintor: &Painter, area: Rect, imagem: Imagem, tv: Tv, p: &Paleta) {
    let escala = (area.width() / GRADE.x).min(area.height() / GRADE.y);
    if !escala.is_finite() || escala <= 0.0 {
        return;
    }
    let inicio = area.center() - GRADE * escala / 2.0;
    // Sozinho, o monitor da mesa fica no meio.
    let recuo = if tv == Tv::Nenhuma { 66.0 } else { 0.0 };
    let em = |x: f32, y: f32| inicio + vec2(x + recuo, y) * escala;
    let tela = |x: f32, y: f32, l: f32, a: f32| Rect::from_min_size(em(x, y), vec2(l, a) * escala);
    let traco = Stroke::new((2.0 * escala).max(1.4), p.texto.gamma_multiply(0.85));
    let lado_a_lado = imagem == Imagem::LadoALado;

    let mesa = tela(5.0, 48.0, 58.0, 33.0);
    let na_mesa = imagem != Imagem::Tv;
    monitor(pintor, mesa, na_mesa.then_some((0.0, 130.0)), traco, p);
    let pe = Stroke::new(traco.width, cor_do_pe(na_mesa, p));
    pintor.line_segment([em(34.0, 82.0), em(34.0, 90.0)], pe);
    pintor.line_segment([em(22.0, 91.5), em(46.0, 91.5)], pe);

    if tv == Tv::Nenhuma {
        return;
    }
    let da_tv = tela(72.0, 12.0, 124.0, 70.0);
    let na_tv = imagem.usa_a_tv() && tv == Tv::Presente;
    if tv == Tv::Falta {
        tracejado(pintor, da_tv, Stroke::new(traco.width, p.texto_fraco));
    } else {
        // Lado a lado, a paisagem continua de um monitor para o outro.
        let parte = if lado_a_lado {
            (128.0, 260.0)
        } else {
            (0.0, 130.0)
        };
        monitor(pintor, da_tv, na_tv.then_some(parte), traco, p);
    }
    let pe = Stroke::new(traco.width, cor_do_pe(na_tv, p));
    pintor.line_segment([em(96.0, 83.0), em(91.0, 91.0)], pe);
    pintor.line_segment([em(172.0, 83.0), em(177.0, 91.0)], pe);
}

fn cor_do_pe(aceso: bool, p: &Paleta) -> Color32 {
    if aceso {
        p.texto.gamma_multiply(0.85)
    } else {
        p.texto_fraco.gamma_multiply(0.7)
    }
}

/// Um monitor. `parte` é o pedaço da paisagem que ele mostra (onde começa e a
/// largura dela inteira); sem ela, está apagado.
fn monitor(pintor: &Painter, area: Rect, parte: Option<(f32, f32)>, aceso: Stroke, p: &Paleta) {
    let raio = aceso.width * 1.3;
    if let Some(parte) = parte {
        paisagem(
            &pintor.with_clip_rect(pintor.clip_rect().intersect(area)),
            area,
            parte,
            p,
        );
        pintor.rect_stroke(area, raio, aceso, StrokeKind::Middle);
    } else {
        pintor.rect_filled(area, raio, p.tecla.gamma_multiply(0.55));
        let traco = Stroke::new(aceso.width, p.texto_fraco.gamma_multiply(0.7));
        pintor.rect_stroke(area, raio, traco, StrokeKind::Middle);
    }
}

/// O contorno da TV que não foi encontrada.
fn tracejado(pintor: &Painter, area: Rect, traco: Stroke) {
    let cantos = [
        area.left_top(),
        area.right_top(),
        area.right_bottom(),
        area.left_bottom(),
        area.left_top(),
    ];
    let passo = traco.width * 3.0;
    pintor.extend(Shape::dashed_line(&cantos, traco, passo, passo));
}

/// Um céu, um sol e duas linhas de montes.
fn paisagem(pintor: &Painter, area: Rect, (inicio, largura): (f32, f32), p: &Paleta) {
    let (ceu, sol, longe, perto) = if p.escura {
        (
            Color32::from_rgb(0xD9, 0x8F, 0x5C),
            Color32::from_rgb(0xFF, 0xE6, 0xB8),
            Color32::from_rgb(0x7C, 0x41, 0x29),
            Color32::from_rgb(0x43, 0x24, 0x1C),
        )
    } else {
        (
            Color32::from_rgb(0xE6, 0xEF, 0xFF),
            Color32::from_rgb(0xFF, 0xCF, 0x6B),
            Color32::from_rgb(0xA9, 0xC6, 0xF7),
            Color32::from_rgb(0x5F, 0x87, 0xCF),
        )
    };
    let escala = area.height() / 73.0;
    let em = |x: f32, y: f32| {
        pos2(
            area.left() + (x - inicio) * escala,
            area.top() + y * area.height(),
        )
    };
    pintor.rect_filled(area, 0.0, ceu);
    pintor.circle_filled(em(largura * 0.72, 0.34), 9.0 * escala, sol);
    let montanhas = [
        (-40.0, 0.80),
        (20.0, 0.42),
        (66.0, 0.74),
        (118.0, 0.36),
        (200.0, 0.80),
        (270.0, 0.44),
        (330.0, 1.0),
    ];
    let montanhas: Vec<Pos2> = montanhas.iter().map(|&(x, y)| em(x, y)).collect();
    pintor.add(ate_o_chao(&montanhas, area.bottom(), longe));
    // As colinas da frente são três curvas, cada uma continuando a outra.
    let curvas = [
        [(-40.0, 0.74), (30.0, 0.60), (86.0, 0.82)],
        [(86.0, 0.82), (142.0, 1.04), (200.0, 0.78)],
        [(200.0, 0.78), (258.0, 0.52), (330.0, 0.80)],
    ];
    let colinas: Vec<Pos2> = curvas
        .iter()
        .flat_map(|curva| {
            (0_u8..=10).map(move |passo| {
                let t = f32::from(passo) / 10.0;
                let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
                (
                    a * curva[0].0 + b * curva[1].0 + c * curva[2].0,
                    a * curva[0].1 + b * curva[1].1 + c * curva[2].1,
                )
            })
        })
        .map(|(x, y)| em(x, y))
        .collect();
    pintor.add(ate_o_chao(&colinas, area.bottom(), perto));
}

/// Tudo o que fica entre a linha, da esquerda para a direita, e o chão.
fn ate_o_chao(linha: &[Pos2], chao: f32, cor: Color32) -> Shape {
    let mut malha = Mesh::default();
    for ponto in linha {
        malha.colored_vertex(*ponto, cor);
        malha.colored_vertex(pos2(ponto.x, chao.max(ponto.y)), cor);
    }
    let trechos = u32::try_from(linha.len().saturating_sub(1)).unwrap_or(0);
    for i in 0..trechos {
        malha.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
        malha.add_triangle(2 * i + 1, 2 * i + 2, 2 * i + 3);
    }
    Shape::mesh(malha)
}

/// Largura das teclas do gesto para uma altura.
pub fn largura_do_gesto(altura: f32) -> f32 {
    altura * 5.0
}

/// As teclas do gesto a partir do meio da borda esquerda.
pub fn desenhar_o_gesto(pintor: &Painter, inicio: Pos2, lado: Lado, altura: f32, p: &Paleta) {
    let largura = altura * 1.6;
    for (indice, nome) in ["L1", "R1"].into_iter().enumerate() {
        let x = if indice == 0 { 0.0 } else { altura * 1.85 };
        let area = Rect::from_min_size(inicio + vec2(x, -altura / 2.0), vec2(largura, altura));
        pintor.rect_filled(area, altura * 0.3, p.tecla);
        pintor.rect_stroke(
            area,
            altura * 0.3,
            Stroke::new(1.0, p.borda),
            StrokeKind::Inside,
        );
        pintor.text(
            area.center(),
            Align2::CENTER_CENTER,
            nome,
            FontId::proportional(altura * 0.62),
            p.texto,
        );
    }
    direcional(
        pintor,
        inicio + vec2(altura * 4.25, 0.0),
        altura,
        Some(lado),
        p,
    );
}

/// O direcional, com um dos lados aceso.
pub fn direcional(pintor: &Painter, centro: Pos2, altura: f32, aceso: Option<Lado>, p: &Paleta) {
    let braco = altura * 0.32;
    for lado in Lado::TODOS {
        let para = direcao(lado);
        let area = Rect::from_center_size(centro + para * braco * 1.05, Vec2::splat(braco));
        let cor = if aceso == Some(lado) {
            p.destaque
        } else {
            p.texto_fraco.gamma_multiply(0.45)
        };
        pintor.rect_filled(area, braco * 0.25, cor);
    }
    pintor.rect_filled(
        Rect::from_center_size(centro, Vec2::splat(braco)),
        0.0,
        p.texto_fraco.gamma_multiply(0.45),
    );
}

const fn direcao(lado: Lado) -> Vec2 {
    match lado {
        Lado::Esquerda => vec2(-1.0, 0.0),
        Lado::Cima => vec2(0.0, -1.0),
        Lado::Direita => vec2(1.0, 0.0),
        Lado::Baixo => vec2(0.0, 1.0),
    }
}

/// Uma fileira de bolinhas: qual de quantas.
pub fn bolinhas(pintor: &Painter, centro: Pos2, qual: usize, quantas: usize, p: &Paleta) {
    /// Com mais do que isto, as bolinhas não dizem nada.
    const MAIS: usize = 9;
    const VAO: f32 = 9.0;
    if quantas < 2 {
        return;
    }
    if quantas > MAIS {
        pintor.text(
            centro,
            Align2::CENTER_CENTER,
            format!("{}/{quantas}", qual + 1),
            FontId::proportional(11.0),
            p.texto_fraco,
        );
        return;
    }
    let comeco = centro.x - VAO * (quantas as f32 - 1.0) / 2.0;
    for i in 0..quantas {
        let cor = if i == qual {
            p.destaque
        } else {
            p.texto_fraco.gamma_multiply(0.4)
        };
        pintor.circle_filled(pos2(comeco + VAO * i as f32, centro.y), 2.6, cor);
    }
}
