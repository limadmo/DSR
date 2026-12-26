//! Ícones de traço da barra lateral, desenhados por código com o
//! [`egui::Painter`].
//!
//! Cada ícone é pensado numa grade de 24 por 24 unidades e esticado para o
//! quadrado recebido, de modo que todas as medidas acompanham o tamanho. O
//! traço é uniforme, numa cor só, e as pontas das linhas abertas recebem um
//! círculo cheio do diâmetro do traço, o que imita a ponta redonda que o egui
//! não oferece.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use eframe::egui;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};

/// Ícones da barra lateral.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icone {
    /// Silhueta de controle de videogame.
    Controle,
    /// Sol com raios.
    Luz,
    /// Dois gatilhos (L2 e R2) com a marca da resistência.
    Gatilhos,
    /// Touchpad com um dedo deslizando.
    Touchpad,
    /// Giroscópio: aro, órbita inclinada e o centro.
    Sensores,
    /// Alto-falante com duas ondas.
    Audio,
    /// Um monitor e uma TV.
    Monitores,
    /// Círculo meio claro, meio escuro.
    Temas,
    /// Engrenagem com um furo no meio.
    Configuracoes,
    /// Círculo com um "i".
    Sobre,
}

/// Lado da grade em que os ícones são pensados.
const GRADE: f32 = 24.0;

/// Desenha o ícone dentro de `rect` (quadrado, normalmente 18 a 22 pontos),
/// com traço da cor `cor`.
///
/// Se `rect` não for quadrado, o ícone usa o maior quadrado centrado nele.
/// Um `rect` vazio ou inválido não desenha nada.
pub fn desenhar(pintor: &egui::Painter, rect: egui::Rect, icone: Icone, cor: egui::Color32) {
    let lado = rect.width().min(rect.height());
    if !lado.is_finite() || lado <= 0.0 {
        return;
    }
    let quadrado = Rect::from_center_size(rect.center(), egui::vec2(lado, lado));
    let t = Tela::nova(pintor, quadrado, cor);
    match icone {
        Icone::Controle => controle(&t),
        Icone::Luz => luz(&t),
        Icone::Gatilhos => gatilhos(&t),
        Icone::Touchpad => touchpad(&t),
        Icone::Sensores => sensores(&t),
        Icone::Audio => audio(&t),
        Icone::Monitores => monitores(&t),
        Icone::Temas => temas(&t),
        Icone::Configuracoes => configuracoes(&t),
        Icone::Sobre => sobre(&t),
    }
}

/// Pintor já ajustado à grade de 24 unidades do ícone.
struct Tela<'a> {
    /// Onde as formas são entregues.
    pintor: &'a Painter,
    /// Canto superior esquerdo do quadrado do ícone.
    origem: Pos2,
    /// Pontos de tela por unidade da grade.
    escala: f32,
    /// Traço padrão.
    traco: Stroke,
}

impl<'a> Tela<'a> {
    /// Prepara a grade para o quadrado `quadrado`.
    fn nova(pintor: &'a Painter, quadrado: Rect, cor: Color32) -> Self {
        let lado = quadrado.width();
        Self {
            pintor,
            origem: quadrado.min,
            escala: lado / GRADE,
            traco: Stroke::new((lado / 12.0).max(1.2), cor),
        }
    }

    /// Converte um ponto da grade para a tela.
    fn p(&self, x: f32, y: f32) -> Pos2 {
        pos2(
            self.origem.x + x * self.escala,
            self.origem.y + y * self.escala,
        )
    }

    /// Converte uma medida da grade para a tela.
    fn d(&self, medida: f32) -> f32 {
        medida * self.escala
    }

    /// Cor do traço.
    fn cor(&self) -> Color32 {
        self.traco.color
    }

    /// Ponta redonda: círculo cheio do diâmetro do traço.
    fn ponta(&self, ponto: Pos2, largura: f32) {
        self.pintor
            .circle_filled(ponto, largura / 2.0, self.traco.color);
    }

    /// Linha aberta pelos pontos da grade, com pontas redondas.
    fn linha(&self, pontos: &[(f32, f32)]) {
        let tela: Vec<Pos2> = pontos.iter().map(|&(x, y)| self.p(x, y)).collect();
        self.linha_tela(tela, self.traco);
    }

    /// Linha aberta já em coordenadas de tela, com pontas redondas.
    fn linha_tela(&self, pontos: Vec<Pos2>, traco: Stroke) {
        let (Some(&primeiro), Some(&ultimo)) = (pontos.first(), pontos.last()) else {
            return;
        };
        if pontos.len() >= 2 {
            self.pintor.add(Shape::line(pontos, traco));
        }
        self.ponta(primeiro, traco.width);
        self.ponta(ultimo, traco.width);
    }

    /// Contorno fechado em coordenadas de tela.
    fn fechada(&self, pontos: Vec<Pos2>) {
        self.pintor.add(Shape::closed_line(pontos, self.traco));
    }

    /// Círculo vazado.
    fn circulo(&self, x: f32, y: f32, raio: f32) {
        self.pintor
            .circle_stroke(self.p(x, y), self.d(raio), self.traco);
    }

    /// Círculo cheio.
    fn ponto(&self, x: f32, y: f32, raio: f32) {
        self.pintor
            .circle_filled(self.p(x, y), self.d(raio), self.cor());
    }

    /// Pontos de um arco da grade, do ângulo `de` ao ângulo `ate` (radianos,
    /// y para baixo, zero à direita), acrescentados a `saida`.
    fn arco(&self, saida: &mut Vec<Pos2>, centro: (f32, f32), raio: f32, de: f32, ate: f32) {
        // Passos suficientes para a curva ficar lisa em qualquer tamanho.
        let passos = ((ate - de).abs() / TAU * 48.0).ceil().max(2.0) as usize;
        for i in 0..=passos {
            let a = de + (ate - de) * i as f32 / passos as f32;
            saida.push(self.p(centro.0 + raio * a.cos(), centro.1 + raio * a.sin()));
        }
    }

    /// Contorno de retângulo com cantos arredondados, em pontos de tela.
    fn retangulo(&self, min: (f32, f32), max: (f32, f32), raio: f32) -> Vec<Pos2> {
        let mut pontos = Vec::new();
        let (x0, y0, x1, y1) = (min.0 + raio, min.1 + raio, max.0 - raio, max.1 - raio);
        self.arco(&mut pontos, (x1, y0), raio, -FRAC_PI_2, 0.0);
        self.arco(&mut pontos, (x1, y1), raio, 0.0, FRAC_PI_2);
        self.arco(&mut pontos, (x0, y1), raio, FRAC_PI_2, PI);
        self.arco(&mut pontos, (x0, y0), raio, PI, PI + FRAC_PI_2);
        pontos
    }
}

/// Converte graus em radianos.
fn graus(g: f32) -> f32 {
    g.to_radians()
}

/// Controle: corpo com duas empunhaduras, direcional à esquerda e dois
/// botões à direita.
fn controle(t: &Tela) {
    // Metade direita, do meio do topo ao meio da base; a esquerda é o espelho.
    let mut direita = vec![t.p(12.0, 6.0), t.p(15.5, 6.0)];
    // Ombro.
    t.arco(&mut direita, (15.5, 10.0), 4.0, graus(-90.0), graus(-15.0));
    // Empunhadura.
    t.arco(&mut direita, (18.6, 17.2), 2.4, graus(-5.0), graus(140.0));
    direita.push(t.p(14.6, 15.2));
    direita.push(t.p(12.0, 15.2));

    let espelho = |q: &Pos2| pos2(2.0 * t.p(12.0, 0.0).x - q.x, q.y);
    let mut corpo = direita.clone();
    corpo.extend(direita.iter().rev().skip(1).map(espelho));
    corpo.pop(); // o último ponto repete o primeiro
    t.fechada(corpo);

    // Direcional: uma cruz pequena.
    let fino = Stroke::new(t.traco.width * 0.8, t.cor());
    t.linha_tela(vec![t.p(6.4, 10.4), t.p(9.6, 10.4)], fino);
    t.linha_tela(vec![t.p(8.0, 8.8), t.p(8.0, 12.0)], fino);

    // Botões.
    t.ponto(15.4, 11.4, 1.15);
    t.ponto(17.6, 9.2, 1.15);
}

/// Luz: sol com miolo vazado e oito raios.
fn luz(t: &Tela) {
    t.circulo(12.0, 12.0, 4.0);
    for i in 0..8 {
        let a = i as f32 * TAU / 8.0;
        let (c, s) = (a.cos(), a.sin());
        t.linha(&[
            (12.0 + 7.0 * c, 12.0 + 7.0 * s),
            (12.0 + 9.0 * c, 12.0 + 9.0 * s),
        ]);
    }
}

/// Gatilhos: L2 e R2 de frente, com a marca da resistência em alturas
/// diferentes.
fn gatilhos(t: &Tela) {
    for (x0, marca) in [(3.5_f32, 12.5_f32), (13.5, 15.5)] {
        let x1 = x0 + 7.0;
        let meio = (x0 + x1) / 2.0;
        let raio = (x1 - x0) / 2.0;
        // Topo curvo e base reta com cantos arredondados.
        let mut forma = Vec::new();
        t.arco(&mut forma, (meio, 8.5), raio, PI, TAU);
        t.arco(&mut forma, (x1 - 1.5, 18.5), 1.5, 0.0, FRAC_PI_2);
        t.arco(&mut forma, (x0 + 1.5, 18.5), 1.5, FRAC_PI_2, PI);
        t.fechada(forma);
        // Marca da resistência.
        t.linha(&[(x0 + 2.2, marca), (x1 - 2.2, marca)]);
    }
}

/// Touchpad: placa arredondada com um dedo e o rastro dele.
fn touchpad(t: &Tela) {
    t.fechada(t.retangulo((2.5, 5.5), (21.5, 18.5), 3.0));
    // Rastro curvo (Bézier quadrática) que termina perto do dedo.
    let (a, b, c) = (
        (6.5_f32, 15.0_f32),
        (9.5_f32, 10.0_f32),
        (13.0_f32, 11.2_f32),
    );
    let rastro: Vec<Pos2> = (0..=16)
        .map(|i| {
            let s = i as f32 / 16.0;
            let r = 1.0 - s;
            t.p(
                r * r * a.0 + 2.0 * r * s * b.0 + s * s * c.0,
                r * r * a.1 + 2.0 * r * s * b.1 + s * s * c.1,
            )
        })
        .collect();
    t.linha_tela(rastro, t.traco);
    // Dedo.
    t.ponto(16.5, 11.5, 2.0);
}

/// Áudio: alto-falante com duas ondas.
fn audio(t: &Tela) {
    t.fechada(vec![
        t.p(3.5, 9.5),
        t.p(7.0, 9.5),
        t.p(11.5, 5.5),
        t.p(11.5, 18.5),
        t.p(7.0, 14.5),
        t.p(3.5, 14.5),
    ]);
    for (raio, abertura) in [(3.5_f32, 45.0_f32), (7.5, 48.0)] {
        let mut onda = Vec::new();
        t.arco(
            &mut onda,
            (12.0, 12.0),
            raio,
            graus(-abertura),
            graus(abertura),
        );
        t.linha_tela(onda, t.traco);
    }
}

/// Monitores: a TV atrás e o monitor da mesa na frente.
fn monitores(t: &Tela<'_>) {
    let caixa = |x: f32, y: f32, l: f32, a: f32, r: f32| {
        let area = Rect::from_min_max(t.p(x, y), t.p(x + l, y + a));
        t.pintor
            .rect_stroke(area, t.d(r), t.traco, egui::StrokeKind::Middle);
    };
    // A TV: só o que aparece por trás do monitor.
    t.linha(&[
        (6.0, 8.0),
        (6.0, 6.0),
        (7.5, 4.5),
        (19.5, 4.5),
        (21.0, 6.0),
        (21.0, 13.5),
        (19.5, 15.0),
        (14.0, 15.0),
    ]);
    t.linha(&[(17.5, 15.0), (17.5, 19.0)]);
    t.linha(&[(15.0, 19.0), (20.0, 19.0)]);
    caixa(2.5, 10.5, 8.5, 6.3, 1.2);
    t.linha(&[(6.75, 17.0), (6.75, 19.3)]);
    t.linha(&[(4.5, 19.3), (9.0, 19.3)]);
}

/// Temas: círculo dividido, metade vazada (claro) e metade cheia (escuro).
fn temas(t: &Tela) {
    let mut metade = Vec::new();
    t.arco(&mut metade, (12.0, 12.0), 8.5, graus(-90.0), graus(90.0));
    t.pintor
        .add(Shape::convex_polygon(metade, t.cor(), Stroke::NONE));
    t.circulo(12.0, 12.0, 8.5);
}

/// Sobre: círculo com um "i".
fn sobre(t: &Tela) {
    t.circulo(12.0, 12.0, 9.0);
    t.ponto(12.0, 7.8, 1.25);
    t.linha(&[(12.0, 11.0), (12.0, 16.5)]);
}

/// Configurações: engrenagem de seis dentes com um furo no meio.
fn configuracoes(t: &Tela) {
    const DENTES: u8 = 6;
    let mut forma = Vec::with_capacity(usize::from(DENTES) * 4);
    for i in 0..DENTES {
        let meio = f32::from(i) * TAU / f32::from(DENTES);
        // Flanco, topo do dente e o outro flanco.
        for (desvio, raio) in [(-0.3_f32, 7.0_f32), (-0.18, 9.6), (0.18, 9.6), (0.3, 7.0)] {
            let (seno, cosseno) = (meio + desvio).sin_cos();
            forma.push(t.p(12.0 + raio * cosseno, 12.0 + raio * seno));
        }
    }
    t.fechada(forma);
    t.circulo(12.0, 12.0, 3.0);
}

fn sensores(t: &Tela) {
    t.circulo(12.0, 12.0, 8.5);
    // A órbita, uma elipse inclinada que passa por fora do aro.
    let (seno, cosseno) = (-0.45_f32).sin_cos();
    let orbita = (0..24_u8)
        .map(|i| {
            let a = f32::from(i) * TAU / 24.0;
            let (x, y) = (10.5 * a.cos(), 3.6 * a.sin());
            t.p(12.0 + x * cosseno - y * seno, 12.0 + x * seno + y * cosseno)
        })
        .collect();
    t.fechada(orbita);
    t.ponto(12.0, 12.0, 1.8);
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Todos os ícones.
    const TODOS: [Icone; 10] = [
        Icone::Controle,
        Icone::Luz,
        Icone::Gatilhos,
        Icone::Touchpad,
        Icone::Sensores,
        Icone::Audio,
        Icone::Monitores,
        Icone::Temas,
        Icone::Configuracoes,
        Icone::Sobre,
    ];

    /// Desenha um ícone num quadro de teste e devolve quantas formas saíram.
    fn formas(icone: Icone, rect: Rect) -> usize {
        let ctx = egui::Context::default();
        let saida = ctx.run_pass(egui::RawInput::default(), |ctx| {
            let pintor = Painter::new(ctx.clone(), egui::LayerId::background(), rect);
            desenhar(&pintor, rect, icone, Color32::WHITE);
        });
        let total = saida.shapes.len();
        saida.drop_without_applying_deltas();
        total
    }

    #[test]
    fn cada_icone_gera_formas() {
        let rect = Rect::from_min_size(pos2(10.0, 10.0), egui::vec2(20.0, 20.0));
        for icone in TODOS {
            assert!(formas(icone, rect) > 0, "{icone:?} não desenhou nada");
        }
    }

    #[test]
    fn rect_minusculo_e_nao_quadrado() {
        let minusculo = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(0.5, 0.5));
        let largo = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(40.0, 18.0));
        for icone in TODOS {
            assert!(formas(icone, minusculo) > 0);
            assert!(formas(icone, largo) > 0);
        }
    }

    #[test]
    fn rect_vazio_ou_invalido_nao_entra_em_panico() {
        let zero = Rect::from_min_size(pos2(5.0, 5.0), egui::Vec2::ZERO);
        for icone in TODOS {
            formas(icone, zero);
            formas(icone, Rect::NOTHING);
            formas(icone, Rect::NAN);
        }
    }
}
