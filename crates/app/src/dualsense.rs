//! O DualSense desenhado em vetor, visto de cima, nas proporções do controle
//! de verdade: laterais claras, miolo escuro, touchpad com a barra de luz dos
//! lados, analógicos com anel texturizado, direcional e botões de ação
//! translúcidos.
//!
//! As medidas estão numa grade de 640 × 474 unidades e foram tiradas de uma
//! foto do controle visto de cima. O desenho é próprio: não usa imagem nem
//! logotipo, e o botão PS aparece como um botão redondo simples.
//!
//! O contorno passa por pontos de referência com curvas Catmull-Rom
//! centrípetas, e as formas côncavas (o corpo e o miolo) viram malhas de
//! triângulos uma vez só, na primeira vez que o controle é desenhado.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::OnceLock;

use eframe::egui::{
    Align2, AsIdSalt, Color32, CornerRadius, FontId, Id, Mesh, Painter, Pos2, Rect, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2, lerp, pos2, vec2,
};

use ds_nucleo::entrada::{Botoes, Direcional};

use crate::desenho::{self, Cena};
use crate::relevo;
use crate::tema::{self, Paleta, Pele};

/// Largura da grade do desenho.
pub(crate) const LARGURA: f32 = 640.0;
/// Altura da grade do desenho, com os gatilhos em cima e a sombra embaixo.
const ALTURA: f32 = 474.0;
/// Eixo de simetria.
pub(crate) const MEIO: f32 = LARGURA / 2.0;
/// Pontos de cada trecho das curvas.
const PASSOS: usize = 6;

/// Metade esquerda do contorno, de cima (no eixo) até embaixo (no eixo).
const CONTORNO_ESQUERDO: [[f32; 2]; 28] = [
    [320.0, 48.0],
    [250.0, 48.0],
    [197.0, 49.0],
    [184.0, 54.0],
    [150.0, 54.0],
    [110.0, 57.0],
    [75.0, 64.0],
    [50.0, 77.0],
    [33.0, 99.0],
    [24.0, 135.0],
    [19.0, 185.0],
    [18.0, 245.0],
    [20.0, 305.0],
    [24.0, 362.0],
    [31.0, 404.0],
    [42.0, 434.0],
    [60.0, 452.0],
    [80.0, 457.0],
    [100.0, 453.0],
    [116.0, 441.0],
    [126.0, 418.0],
    [136.0, 386.0],
    [148.0, 354.0],
    [162.0, 332.0],
    [180.0, 322.0],
    [215.0, 318.0],
    [270.0, 318.0],
    [320.0, 318.0],
];
/// Ponto do contorno onde a divisa entre a lateral clara e o miolo escuro
/// encontra o pé da empunhadura.
const ENCONTRO: usize = 17;

/// Divisa entre a lateral clara e o miolo escuro, do canto do touchpad até o
/// pé da empunhadura esquerda.
const DIVISA_ESQUERDA: [[f32; 2]; 10] = [
    [201.0, 179.0],
    [176.0, 190.0],
    [157.0, 210.0],
    [144.0, 240.0],
    [135.0, 274.0],
    [125.0, 314.0],
    [113.0, 355.0],
    [101.0, 395.0],
    [90.0, 430.0],
    [80.0, 457.0],
];

/// Cantos do touchpad, com o raio de cada um.
pub(crate) const TOUCHPAD: [([f32; 2], f32); 4] = [
    ([189.0, 49.0], 10.0),
    ([451.0, 49.0], 10.0),
    ([439.0, 179.0], 22.0),
    ([201.0, 179.0], 22.0),
];

/// Faixa de luz do lado esquerdo do touchpad, contornando o canto de baixo.
const LUZ_ESQUERDA: [[f32; 2]; 7] = [
    [186.0, 60.0],
    [191.5, 120.0],
    [196.5, 157.0],
    [200.5, 170.0],
    [209.0, 179.5],
    [222.0, 183.0],
    [240.0, 183.5],
];

/// Ombro L1, que aparece por trás da borda de cima da lateral.
pub(crate) const OMBRO_ESQUERDO: [[f32; 2]; 8] = [
    [48.0, 90.0],
    [50.0, 66.0],
    [75.0, 55.0],
    [110.0, 48.0],
    [150.0, 45.0],
    [180.0, 45.0],
    [188.0, 49.0],
    [188.0, 70.0],
];

/// Um braço do direcional apontando para fora: ao longo do braço e de lado.
pub(crate) const BRACO: [[f32; 2]; 9] = [
    [12.0, 0.0],
    [24.0, -17.0],
    [43.0, -17.0],
    [47.0, -14.0],
    [48.0, -10.0],
    [48.0, 10.0],
    [47.0, 14.0],
    [43.0, 17.0],
    [24.0, 17.0],
];

pub(crate) const DIRECIONAL: Pos2 = pos2(108.0, 153.0);
pub(crate) const ACAO: Pos2 = pos2(532.0, 153.0);
pub(crate) const AFASTAMENTO_DA_ACAO: f32 = 48.0;
const RAIO_DA_ACAO: f32 = 22.5;
pub(crate) const ANALOGICOS: [Pos2; 2] = [pos2(206.0, 245.0), pos2(434.0, 245.0)];
/// Quanto a cabeça do analógico anda no desenho.
const CURSO_DO_ANALOGICO: f32 = 10.0;
pub(crate) const BOTAO_PS: Pos2 = pos2(320.0, 246.0);
pub(crate) const BOTAO_DO_MUDO: Pos2 = pos2(320.0, 288.0);
pub(crate) const CREATE: Pos2 = pos2(163.0, 82.0);
pub(crate) const OPTIONS: Pos2 = pos2(477.0, 82.0);

pub(crate) const COR_DO_TRIANGULO: Color32 = Color32::from_rgb(0x3D, 0xDB, 0xB0);
pub(crate) const COR_DO_CIRCULO: Color32 = Color32::from_rgb(0xFF, 0x5D, 0x73);
pub(crate) const COR_DO_XIS: Color32 = Color32::from_rgb(0x7A, 0xB2, 0xFF);
pub(crate) const COR_DO_QUADRADO: Color32 = Color32::from_rgb(0xF0, 0x8F, 0xE0);
pub(crate) const COR_DO_MUDO: Color32 = Color32::from_rgb(0xFF, 0x8A, 0x3D);
/// Verde do botão no estilo do Xbox.
const VERDE_DO_XBOX: Color32 = Color32::from_rgb(0x2E, 0xC8, 0x3C);

// ---------------------------------------------------------------------------
// Geometria, montada uma vez

/// Formas do controle na grade do desenho.
struct Geometria {
    contorno: Vec<Pos2>,
    triangulos_do_contorno: Vec<[u32; 3]>,
    miolo: Vec<Pos2>,
    triangulos_do_miolo: Vec<[u32; 3]>,
    /// O miolo em triângulos pequenos, para o degradê de várias cores.
    miolo_fino: (Vec<Pos2>, Vec<[u32; 3]>),
    divisas: [Vec<Pos2>; 2],
    touchpad: Vec<Pos2>,
    luz: [Vec<Pos2>; 2],
    ombros: [Vec<Pos2>; 2],
}

fn geometria() -> &'static Geometria {
    static GEOMETRIA: OnceLock<Geometria> = OnceLock::new();
    GEOMETRIA.get_or_init(montar)
}

/// Formas do controle visto de cima, na grade do desenho, para o modelo em 3D.
pub(crate) struct FormasDeCima {
    /// Contorno inteiro, fechado.
    pub contorno: &'static [Pos2],
    /// Miolo escuro, fechado. Os dois últimos pontos ficam debaixo do touchpad.
    pub miolo: &'static [Pos2],
    /// Touchpad, fechado.
    pub touchpad: &'static [Pos2],
    /// Faixas da barra de luz, abertas.
    pub luz: [&'static [Pos2]; 2],
}

/// As formas de cima, montadas uma vez só.
pub(crate) fn formas_de_cima() -> FormasDeCima {
    let g = geometria();
    FormasDeCima {
        contorno: &g.contorno,
        miolo: &g.miolo,
        touchpad: &g.touchpad,
        luz: [&g.luz[0], &g.luz[1]],
    }
}

fn ponto([x, y]: [f32; 2]) -> Pos2 {
    pos2(x, y)
}

fn espelhar(p: Pos2) -> Pos2 {
    pos2(LARGURA - p.x, p.y)
}

fn montar() -> Geometria {
    // Contorno inteiro: a metade esquerda de cima para baixo e a direita, de
    // baixo para cima, sem repetir os dois pontos do eixo.
    let esquerda: Vec<Pos2> = CONTORNO_ESQUERDO.iter().copied().map(ponto).collect();
    let mut referencias = esquerda.clone();
    let ultimo_da_esquerda = esquerda.len().saturating_sub(1);
    referencias.extend(
        esquerda
            .iter()
            .take(ultimo_da_esquerda)
            .skip(1)
            .rev()
            .copied()
            .map(espelhar),
    );
    let contorno = curva(&referencias, true);

    // Miolo: divisa esquerda descendo, o contorno por baixo entre os dois
    // encontros, a divisa direita subindo e dois pontos escondidos debaixo do
    // touchpad.
    let divisa_esquerda = curva(
        &DIVISA_ESQUERDA
            .iter()
            .copied()
            .map(ponto)
            .collect::<Vec<_>>(),
        false,
    );
    let divisa_direita: Vec<Pos2> = divisa_esquerda.iter().copied().map(espelhar).collect();
    let encontro_esquerdo = ENCONTRO * PASSOS;
    let encontro_direito = (referencias.len() - ENCONTRO) * PASSOS;
    let mut miolo = divisa_esquerda.clone();
    miolo.extend(
        contorno
            .iter()
            .take(encontro_direito)
            .skip(encontro_esquerdo + 1)
            .copied(),
    );
    miolo.extend(divisa_direita.iter().rev().copied());
    miolo.push(pos2(425.0, 150.0));
    miolo.push(pos2(215.0, 150.0));

    let luz_esquerda = curva(
        &LUZ_ESQUERDA.iter().copied().map(ponto).collect::<Vec<_>>(),
        false,
    );
    let luz_direita = luz_esquerda.iter().copied().map(espelhar).collect();

    let ombro_esquerdo: Vec<Pos2> = OMBRO_ESQUERDO.iter().copied().map(ponto).collect();
    let ombro_direito = ombro_esquerdo.iter().rev().copied().map(espelhar).collect();

    let triangulos_do_miolo = triangular(&miolo);
    Geometria {
        triangulos_do_contorno: triangular(&contorno),
        miolo_fino: subdividir(miolo.clone(), triangulos_do_miolo.clone(), 16.0),
        triangulos_do_miolo,
        contorno,
        miolo,
        divisas: [divisa_esquerda, divisa_direita],
        touchpad: poligono_arredondado(&TOUCHPAD),
        luz: [luz_esquerda, luz_direita],
        ombros: [ombro_esquerdo, ombro_direito],
    }
}

/// O ponto está dentro do contorno do controle, com uma folga da borda.
pub(crate) fn na_casca(p: Pos2) -> bool {
    const FOLGA: f32 = 3.0;
    let contorno = &geometria().contorno;
    let mut dentro = false;
    for (indice, a) in contorno.iter().enumerate() {
        let b = contorno[(indice + 1) % contorno.len()];
        if a.distance(p) < FOLGA {
            return false;
        }
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            dentro = !dentro;
        }
    }
    dentro
}

/// Curva Catmull-Rom centrípeta pelos pontos de referência. Passa por todos
/// eles; a centrípeta não faz laçadas onde os pontos ficam desiguais.
fn curva(pontos: &[Pos2], fechada: bool) -> Vec<Pos2> {
    let n = pontos.len();
    if n < 2 {
        return pontos.to_vec();
    }
    let obter = |indice: isize| -> Pos2 {
        if fechada {
            let n = n as isize;
            pontos[indice.rem_euclid(n) as usize]
        } else if indice < 0 {
            // Reflete o primeiro trecho para ter um ponto antes do começo.
            pontos[0] + (pontos[0] - pontos[1])
        } else if indice as usize >= n {
            pontos[n - 1] + (pontos[n - 1] - pontos[n - 2])
        } else {
            pontos[indice as usize]
        }
    };
    let trechos = if fechada { n } else { n - 1 };
    let mut saida = Vec::with_capacity(trechos * PASSOS + 1);
    for trecho in 0..trechos {
        let i = trecho as isize;
        let (p0, p1, p2, p3) = (obter(i - 1), obter(i), obter(i + 1), obter(i + 2));
        for passo in 0..PASSOS {
            saida.push(catmull_rom(p0, p1, p2, p3, passo as f32 / PASSOS as f32));
        }
    }
    if !fechada {
        saida.push(pontos[n - 1]);
    }
    saida
}

fn catmull_rom(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, fracao: f32) -> Pos2 {
    let intervalo = |a: Pos2, b: Pos2| (a - b).length().sqrt().max(1e-3);
    let t0 = 0.0;
    let t1 = t0 + intervalo(p1, p0);
    let t2 = t1 + intervalo(p2, p1);
    let t3 = t2 + intervalo(p3, p2);
    let t = lerp(t1..=t2, fracao);
    let misturar = |a: Vec2, b: Vec2, ta: f32, tb: f32| {
        a * ((tb - t) / (tb - ta)) + b * ((t - ta) / (tb - ta))
    };
    let (v0, v1, v2, v3) = (p0.to_vec2(), p1.to_vec2(), p2.to_vec2(), p3.to_vec2());
    let a1 = misturar(v0, v1, t0, t1);
    let a2 = misturar(v1, v2, t1, t2);
    let a3 = misturar(v2, v3, t2, t3);
    let b1 = misturar(a1, a2, t0, t2);
    let b2 = misturar(a2, a3, t1, t3);
    misturar(b1, b2, t1, t2).to_pos2()
}

/// Polígono convexo com os cantos arredondados.
fn poligono_arredondado(cantos: &[([f32; 2], f32)]) -> Vec<Pos2> {
    const PASSOS_DO_CANTO: usize = 8;
    let n = cantos.len();
    let mut saida = Vec::with_capacity(n * (PASSOS_DO_CANTO + 1));
    for indice in 0..n {
        let (anterior, _) = cantos[(indice + n - 1) % n];
        let (atual, raio) = cantos[indice];
        let (seguinte, _) = cantos[(indice + 1) % n];
        let (a, v, b) = (ponto(anterior), ponto(atual), ponto(seguinte));
        let d1 = (a - v).normalized();
        let d2 = (b - v).normalized();
        let angulo = d1.dot(d2).clamp(-1.0, 1.0).acos();
        let recuo = raio / (angulo / 2.0).tan();
        let centro = v + (d1 + d2).normalized() * (raio / (angulo / 2.0).sin());
        let inicio = (v + d1 * recuo) - centro;
        let fim = (v + d2 * recuo) - centro;
        let (a_inicio, mut a_fim) = (inicio.angle(), fim.angle());
        // Vai pelo arco curto.
        while a_fim - a_inicio > TAU / 2.0 {
            a_fim -= TAU;
        }
        while a_inicio - a_fim > TAU / 2.0 {
            a_fim += TAU;
        }
        for passo in 0..=PASSOS_DO_CANTO {
            let a = lerp(a_inicio..=a_fim, passo as f32 / PASSOS_DO_CANTO as f32);
            saida.push(centro + Vec2::angled(a) * raio);
        }
    }
    saida
}

/// Triângulos de um polígono simples, côncavo ou não, pelo corte de orelhas.
fn triangular(pontos: &[Pos2]) -> Vec<[u32; 3]> {
    let n = pontos.len();
    if n < 3 {
        return Vec::new();
    }
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (pontos[i], pontos[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    let sentido = area.signum();
    let mut restantes: Vec<usize> = (0..n).collect();
    let mut triangulos = Vec::with_capacity(n);
    let mut i = 0;
    let mut tentativas = 0;
    while restantes.len() > 3 && tentativas < restantes.len() * 2 {
        let m = restantes.len();
        let (ia, ib, ic) = (
            restantes[(i + m - 1) % m],
            restantes[i % m],
            restantes[(i + 1) % m],
        );
        let (a, b, c) = (pontos[ia], pontos[ib], pontos[ic]);
        let cruz = (b - a).x * (c - b).y - (b - a).y * (c - b).x;
        // Pontos alinhados saem sem formar triângulo.
        let degenerado = cruz.abs() <= 1e-4 * ((b - a).length() * (c - b).length()).max(1e-9);
        let orelha = !degenerado
            && cruz * sentido > 0.0
            && !restantes
                .iter()
                .any(|&k| k != ia && k != ib && k != ic && dentro_do_triangulo(pontos[k], a, b, c));
        if orelha || degenerado {
            if orelha {
                triangulos.push([ia as u32, ib as u32, ic as u32]);
            }
            restantes.remove(i % m);
            i %= restantes.len().max(1);
            tentativas = 0;
        } else {
            i = (i + 1) % m;
            tentativas += 1;
        }
    }
    if let [a, b, c] = restantes[..] {
        triangulos.push([a as u32, b as u32, c as u32]);
    }
    triangulos
}

/// Corta os triângulos até nenhum lado passar de `maior_lado`. Dois triângulos
/// vizinhos cortam o lado comum no mesmo ponto, e a malha segue sem frestas.
fn subdividir(
    mut pontos: Vec<Pos2>,
    triangulos: Vec<[u32; 3]>,
    maior_lado: f32,
) -> (Vec<Pos2>, Vec<[u32; 3]>) {
    let mut meios: HashMap<(u32, u32), u32> = HashMap::new();
    let mut prontos = Vec::new();
    let mut fila = triangulos;
    while let Some([a, b, c]) = fila.pop() {
        let lado = |i: u32, j: u32| pontos[i as usize].distance(pontos[j as usize]);
        // O lado mais comprido vai para a frente. No empate, decide o par de
        // pontos, igual para os dois vizinhos.
        let [a, b, c] = [[a, b, c], [b, c, a], [c, a, b]]
            .into_iter()
            .max_by(|x, y| {
                lado(x[0], x[1])
                    .total_cmp(&lado(y[0], y[1]))
                    .then_with(|| chave(x[0], x[1]).cmp(&chave(y[0], y[1])))
            })
            .unwrap_or([a, b, c]);
        if lado(a, b) <= maior_lado {
            prontos.push([a, b, c]);
            continue;
        }
        let meio = *meios.entry(chave(a, b)).or_insert_with(|| {
            pontos.push(pontos[a as usize] + (pontos[b as usize] - pontos[a as usize]) / 2.0);
            pontos.len() as u32 - 1
        });
        fila.push([a, meio, c]);
        fila.push([meio, b, c]);
    }
    (pontos, prontos)
}

/// Os dois pontos de um lado, na mesma ordem para os dois triângulos dele.
fn chave(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

fn dentro_do_triangulo(p: Pos2, a: Pos2, b: Pos2, c: Pos2) -> bool {
    let lado = |u: Pos2, v: Pos2| (v - u).x * (p - u).y - (v - u).y * (p - u).x;
    let (d1, d2, d3) = (lado(a, b), lado(b, c), lado(c, a));
    let negativo = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let positivo = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(negativo && positivo)
}

// ---------------------------------------------------------------------------
// Cores

/// Cores do controle no tema atual.
struct Cores {
    /// A casca é clara (controle branco) ou escura (Midnight Black e afins).
    casca_clara: bool,
    casca: Color32,
    casca_esquerda: Color32,
    touchpad: Color32,
    miolo: Color32,
    miolo_em_cima: Color32,
    /// Fundo das teclas translúcidas da casca.
    tecla: Color32,
    aro: Color32,
    simbolo: Color32,
    /// Ícones de Create e Options, impressos na casca e não numa tecla.
    icone: Color32,
    /// Sulcos em volta do touchpad e da barra de luz apagada.
    sulco: Color32,
    /// Analógicos e botão PS.
    analogico: Color32,
    ombro: Color32,
    pele: Option<Pele>,
}

impl Cores {
    /// Cor do miolo na altura `y` da grade, sem o clarear do alto.
    fn miolo_em(&self, y: f32) -> Color32 {
        self.pele.map_or(self.miolo, |pele| pele.miolo_em(y))
    }

    /// Realce ou sombra de uma cor: clareia as escuras e escurece as claras.
    fn relevo(cor: Color32, quanto: f32) -> Color32 {
        if luminancia(cor) > 0.5 {
            cor.lerp_to_gamma(Color32::BLACK, quanto * 0.7)
        } else {
            cor.lerp_to_gamma(Color32::WHITE, quanto)
        }
    }

    /// A cor da casca no pé do controle, na sombra.
    fn embaixo(&self, casca: Color32) -> Color32 {
        let quanto = if luminancia(casca) > 0.4 { 0.08 } else { 0.25 };
        casca.lerp_to_gamma(Color32::BLACK, quanto)
    }

    fn do_tema(p: &Paleta) -> Self {
        let casca_clara = casca_clara(p);
        let lados = p.pele.and_then(|pele| pele.lados);
        let tom = |quanto: f32| {
            if casca_clara {
                p.corpo.lerp_to_gamma(Color32::BLACK, quanto)
            } else {
                p.corpo.lerp_to_gamma(Color32::WHITE, quanto * 0.8)
            }
        };
        Self {
            casca_clara,
            casca: p.corpo,
            casca_esquerda: lados.map_or(p.corpo, |l| l.esquerdo),
            touchpad: lados.map_or(p.corpo, |l| l.centro),
            miolo: p.miolo,
            miolo_em_cima: p.miolo.lerp_to_gamma(Color32::WHITE, 0.07),
            tecla: p.pele.map_or(tom(0.06), |pele| pele.tecla),
            aro: match (lados, p.pele) {
                (Some(l), _) => l.centro.lerp_to_gamma(Color32::WHITE, 0.12),
                // O vão escuro em volta das teclas do controle branco.
                (None, Some(pele)) if pele.relevo && casca_clara => tom(0.55),
                _ => tom(0.2),
            },
            simbolo: p.pele.map_or(tom(0.42), |pele| pele.simbolo),
            icone: lados.map(|l| l.centro).unwrap_or(
                p.pele
                    .map(|pele| pele.simbolo)
                    .filter(|cor| (luminancia(*cor) - luminancia(p.corpo)).abs() > 0.3)
                    .unwrap_or(tom(0.42)),
            ),
            sulco: lados.map_or(tom(0.18), |l| l.centro.lerp_to_gamma(Color32::BLACK, 0.3)),
            analogico: p.pele.map_or(p.miolo, |pele| pele.analogico),
            ombro: p
                .pele
                .map_or(p.miolo.lerp_to_gamma(Color32::WHITE, 0.12), |pele| {
                    pele.ombro
                }),
            pele: p.pele,
        }
    }
}

/// O controle é claro: o branco e o colorido contam, o preto e o cinza não.
pub(crate) fn casca_clara(p: &Paleta) -> bool {
    luminancia(p.corpo) > 0.4
}

pub(crate) fn luminancia(cor: Color32) -> f32 {
    (0.2126 * f32::from(cor.r()) + 0.7152 * f32::from(cor.g()) + 0.0722 * f32::from(cor.b()))
        / 255.0
}

/// Degradê vertical de `cima` (em `y0`) para `baixo` (em `y1`).
fn degrade(cima: Color32, baixo: Color32, y0: f32, y1: f32, y: f32) -> Color32 {
    cima.lerp_to_gamma(baixo, ((y - y0) / (y1 - y0)).clamp(0.0, 1.0))
}

// ---------------------------------------------------------------------------
// Pintura

/// Converte a grade do desenho para a tela.
struct Mapa {
    origem: Pos2,
    escala: f32,
}

impl Mapa {
    fn p(&self, ponto: Pos2) -> Pos2 {
        self.origem + ponto.to_vec2() * self.escala
    }

    fn d(&self, medida: f32) -> f32 {
        medida * self.escala
    }

    fn todos(&self, pontos: &[Pos2]) -> Vec<Pos2> {
        pontos.iter().map(|p| self.p(*p)).collect()
    }
}

struct Pincel<'a> {
    ui: &'a Ui,
    pintor: Painter,
    m: Mapa,
    p: Paleta,
    c: Cores,
    id: Id,
}

impl Pincel<'_> {
    fn animar(&self, chave: impl AsIdSalt, ligado: bool) -> f32 {
        desenho::animar(self.ui, self.id.with(chave), ligado)
    }

    fn brilho(&self, centro: Pos2, raio: f32, cor: Color32, intensidade: f32) {
        if intensidade > 0.0 {
            tema::brilho(
                &self.pintor,
                self.m.p(centro),
                self.m.d(raio),
                cor,
                intensidade,
            );
        }
    }

    fn malha(
        &self,
        pontos: &[Pos2],
        triangulos: &[[u32; 3]],
        deslocamento: Vec2,
        cor: impl Fn(Pos2) -> Color32,
    ) {
        self.malha_em(&self.pintor, pontos, triangulos, deslocamento, cor);
    }

    fn malha_em(
        &self,
        pintor: &Painter,
        pontos: &[Pos2],
        triangulos: &[[u32; 3]],
        deslocamento: Vec2,
        cor: impl Fn(Pos2) -> Color32,
    ) {
        let mut malha = Mesh::default();
        for ponto in pontos {
            malha.colored_vertex(self.m.p(*ponto + deslocamento), cor(*ponto));
        }
        for [a, b, c] in triangulos {
            malha.add_triangle(*a, *b, *c);
        }
        pintor.add(malha);
    }

    fn traco(&self, largura: f32, cor: Color32) -> Stroke {
        Stroke::new(self.m.d(largura).max(0.8), cor)
    }
}

/// O controle inteiro, como um DualSense visto de cima. As teclas acendem e
/// afundam quando apertadas.
pub fn desenhar(ui: &mut Ui, cena: &Cena<'_>) {
    let p = tema::paleta(ui);
    let escala = (ui.available_width().min(cena.largura_maxima) / LARGURA).clamp(0.4, 1.4);
    let tamanho = vec2(LARGURA, ALTURA) * escala;
    let (resposta, pintor) =
        ui.allocate_painter(vec2(ui.available_width(), tamanho.y), Sense::hover());
    let tempo = ui.input(|i| i.time) as f32;
    let tremor = if cena.tremor > 0.0 {
        vec2((tempo * 93.0).sin() * 3.0, (tempo * 71.0).cos() * 2.0) * cena.tremor * escala
    } else {
        Vec2::ZERO
    };
    let origem = pos2(
        resposta.rect.center().x - tamanho.x / 2.0,
        resposta.rect.top(),
    ) + tremor;
    let pincel = Pincel {
        ui,
        pintor,
        m: Mapa { origem, escala },
        c: Cores::do_tema(&p),
        p,
        id: resposta.id,
    };
    let g = geometria();
    let botoes = cena.entrada.map(|e| e.botoes);
    let apertado = |f: fn(Botoes) -> bool| botoes.is_some_and(f);

    gatilhos(&pincel, cena);
    sombra(&pincel, g);
    ombros(&pincel, g, [apertado(|b| b.l1()), apertado(|b| b.r1())]);
    corpo(&pincel, g);
    touchpad(&pincel, g, cena, apertado(|b| b.touchpad()));
    barra_de_luz(&pincel, g, cena.cor_da_luz);
    leds_e_alto_falante(&pincel, cena.leds_de_jogador);
    create_e_options(
        &pincel,
        [apertado(|b| b.create()), apertado(|b| b.options())],
    );
    direcional(&pincel, cena.entrada.map(|e| e.direcional));
    acao(
        &pincel,
        [
            apertado(|b| b.triangulo()),
            apertado(|b| b.circulo()),
            apertado(|b| b.xis()),
            apertado(|b| b.quadrado()),
        ],
    );
    analogicos(&pincel, cena, [apertado(|b| b.l3()), apertado(|b| b.r3())]);
    centro(
        &pincel,
        apertado(|b| b.ps()),
        apertado(|b| b.mudo()),
        cena.led_do_mudo,
        cena.botao_xbox,
    );
}

/// L2 e R2 acima do controle, com o curso em barra e em porcentagem.
fn gatilhos(k: &Pincel<'_>, cena: &Cena<'_>) {
    let cursos = cena
        .entrada
        .map_or([0, 0], |e| [e.gatilho_esquerdo, e.gatilho_direito]);
    for (indice, (x0, nome)) in [(58.0, "L2"), (462.0, "R2")].into_iter().enumerate() {
        let curso = cursos.get(indice).copied().unwrap_or(0);
        let fracao = desenho::animar_valor(
            k.ui,
            k.id.with(("gatilho", indice)),
            f32::from(curso) / 255.0,
            0.06,
        );
        let caixa = Rect::from_min_max(k.m.p(pos2(x0, 8.0)), k.m.p(pos2(x0 + 120.0, 30.0)));
        let raio = CornerRadius::same(k.m.d(11.0).round().clamp(0.0, 255.0) as u8);
        k.pintor.rect_filled(caixa, raio, k.p.tecla);
        k.pintor
            .rect_stroke(caixa, raio, Stroke::new(1.0, k.p.borda), StrokeKind::Inside);
        // O fim da parte colorida. Quase solto conta como solto.
        let limite = if fracao > 0.01 {
            lerp(caixa.left()..=caixa.right(), fracao)
        } else {
            caixa.left()
        };
        let (colorida, livre) = k.pintor.clip_rect().split_left_right_at_x(limite);
        // A barra cheia, cortada na largura do curso: sólida do começo ao
        // fim. Um retângulo arredondado mais estreito que os cantos virava uma
        // bolha no aperto leve.
        k.pintor
            .with_clip_rect(colorida)
            .rect_filled(caixa, raio, k.p.destaque);
        // O texto é pintado duas vezes, cada uma cortada na sua parte: a letra
        // que cai no limite troca de cor junto com o fundo, e o texto se lê em
        // qualquer curso.
        for (parte, cor) in [(colorida, k.p.sobre_destaque), (livre, k.p.texto)] {
            k.pintor.with_clip_rect(parte).text(
                caixa.center(),
                Align2::CENTER_CENTER,
                format!("{nome}  {}%", u32::from(curso) * 100 / 255),
                FontId::proportional(k.m.d(13.0).max(9.0)),
                cor,
            );
        }
    }
}

/// Sombra suave debaixo do controle: o contorno repetido, cada vez mais
/// baixo e mais fraco.
fn sombra(k: &Pincel<'_>, g: &Geometria) {
    let forca = if k.p.escura { 0.30 } else { 0.10 };
    for (deslocamento, parte) in [(16.0, 0.25), (10.0, 0.35), (5.0, 0.5)] {
        let cor = Color32::from_black_alpha((forca * parte * 255.0) as u8);
        k.malha(
            &g.contorno,
            &g.triangulos_do_contorno,
            vec2(0.0, deslocamento),
            |_| cor,
        );
    }
}

/// L1 e R1, por trás da borda de cima das laterais.
fn ombros(k: &Pincel<'_>, g: &Geometria, apertados: [bool; 2]) {
    for ((pontos, apertado), chave) in g.ombros.iter().zip(apertados).zip(["l1", "r1"]) {
        let t = k.animar(chave, apertado);
        let x = if chave == "l1" {
            120.0
        } else {
            LARGURA - 120.0
        };
        k.brilho(pos2(x, 50.0), 70.0, k.p.destaque, 0.6 * t);
        let cor = k.c.ombro.lerp_to_gamma(k.p.destaque, t);
        k.pintor.add(Shape::convex_polygon(
            k.m.todos(pontos),
            cor,
            k.traco(1.0, Color32::from_black_alpha(90)),
        ));
    }
}

/// Casca clara inteira, o miolo escuro por cima e as bordas.
fn corpo(k: &Pincel<'_>, g: &Geometria) {
    // Cada metade cortada no meio: numa casca de uma cor só, as duas são iguais.
    let meio = k.m.p(pos2(MEIO, 0.0)).x;
    let (esquerda, direita) = k.pintor.clip_rect().split_left_right_at_x(meio);
    for (parte, casca) in [(esquerda, k.c.casca_esquerda), (direita, k.c.casca)] {
        let casca_embaixo = k.c.embaixo(casca);
        k.malha_em(
            &k.pintor.with_clip_rect(parte),
            &g.contorno,
            &g.triangulos_do_contorno,
            Vec2::ZERO,
            |p| degrade(casca, casca_embaixo, 48.0, 457.0, p.y),
        );
    }
    if let Some(pele) = k.c.pele {
        if pele.relevo {
            cortes(k);
        }
        let (pontos, triangulos) = &g.miolo_fino;
        k.malha(pontos, triangulos, Vec2::ZERO, |p| pele.miolo_em(p.y));
    } else {
        let (miolo_em_cima, miolo) = (k.c.miolo_em_cima, k.c.miolo);
        k.malha(&g.miolo, &g.triangulos_do_miolo, Vec2::ZERO, |p| {
            degrade(miolo_em_cima, miolo, 179.0, 400.0, p.y)
        });
    }

    // Reflexo nas laterais escuras; nas claras não aparece.
    if !k.c.casca_clara {
        for x in [100.0, LARGURA - 100.0] {
            k.brilho(pos2(x, 130.0), 110.0, Color32::WHITE, 0.07);
        }
    }

    // Bordas com suavização: o contorno e as duas divisas.
    let borda = if k.p.escura {
        Color32::from_white_alpha(26)
    } else {
        Color32::from_black_alpha(46)
    };
    k.pintor.add(Shape::closed_line(
        k.m.todos(&g.contorno),
        k.traco(1.2, borda),
    ));
    for divisa in &g.divisas {
        for trecho in divisa.windows(2) {
            let cor = k.c.miolo_em(trecho[0].y);
            k.pintor
                .line_segment([k.m.p(trecho[0]), k.m.p(trecho[1])], k.traco(1.0, cor));
        }
    }
}

/// Os cortes em zigue-zague da casca: do lado da sombra, um degrau escuro que
/// se apaga; do lado da luz, um fio claro.
fn cortes(k: &Pincel<'_>) {
    let (sombra, luz) = if k.c.casca_clara {
        (
            Color32::from_black_alpha(64),
            Color32::from_white_alpha(230),
        )
    } else {
        (
            Color32::from_black_alpha(190),
            Color32::from_white_alpha(84),
        )
    };
    let relevo = relevo::do_controle();
    for risco in relevo.esquerda.iter().chain(&relevo.direita) {
        let (de, ate) = (k.m.p(risco.de), k.m.p(risco.ate));
        let fundo = risco.para_o_fundo();
        let virado = fundo.dot(relevo::LUZ);
        if virado > 0.0 {
            // A quina que olha para a luz: um fio claro com a sombra rente a ele,
            // para o corte aparecer também numa casca branca.
            let rente = [risco.de, risco.ate].map(|p| k.m.p(p - fundo * 0.7));
            k.pintor
                .line_segment(rente, k.traco(0.8, sombra.gamma_multiply(0.6)));
            k.pintor
                .line_segment([de, ate], k.traco(0.9, luz.gamma_multiply(virado.sqrt())));
            continue;
        }
        let cor = sombra.gamma_multiply((-virado).sqrt());
        let mut malha = Mesh::default();
        malha.colored_vertex(de, cor);
        malha.colored_vertex(ate, cor);
        for (ponta, alcance) in [risco.de, risco.ate].into_iter().zip(risco.alcance) {
            let fim = ponta + fundo * (relevo::SOMBRA * alcance);
            malha.colored_vertex(k.m.p(fim), Color32::TRANSPARENT);
        }
        malha.add_triangle(0, 1, 3);
        malha.add_triangle(0, 3, 2);
        k.pintor.add(malha);
        k.pintor.line_segment([de, ate], k.traco(0.7, cor));
    }
}

/// As duas palmeiras impressas no touchpad.
fn palmeiras(k: &Pincel<'_>) {
    let cor = if k.c.casca_clara {
        Color32::from_black_alpha(44)
    } else {
        Color32::from_white_alpha(52)
    };
    for risco in &relevo::do_controle().palmeira {
        for espelhada in [false, true] {
            let lado = |p: Pos2| if espelhada { espelhar(p) } else { p };
            let (de, ate) = (lado(risco.de), lado(risco.ate));
            let ao_lado = (ate - de).rot90() * relevo::MEIA_LARGURA;
            let meio = de + (ate - de) * 0.4;
            k.pintor.add(Shape::convex_polygon(
                k.m.todos(&[de, meio + ao_lado, ate, meio - ao_lado]),
                cor,
                Stroke::NONE,
            ));
        }
    }
}

/// Touchpad com os dedos e o rastro.
fn touchpad(k: &Pincel<'_>, g: &Geometria, cena: &Cena<'_>, apertado: bool) {
    let t = k.animar("touchpad", apertado);
    let n = g.touchpad.len() as f32;
    let centro = (g
        .touchpad
        .iter()
        .fold(Vec2::ZERO, |soma, p| soma + p.to_vec2())
        / n)
        .to_pos2();
    let afundar = 1.0 - 0.012 * t;
    let pontos: Vec<Pos2> = g
        .touchpad
        .iter()
        .map(|p| centro + (*p - centro) * afundar)
        .collect();
    let (cima, baixo) = if luminancia(k.c.touchpad) > 0.5 {
        (
            k.c.touchpad.lerp_to_gamma(Color32::WHITE, 0.6),
            k.c.touchpad.lerp_to_gamma(Color32::BLACK, 0.04),
        )
    } else {
        (
            k.c.touchpad.lerp_to_gamma(Color32::WHITE, 0.08),
            k.c.touchpad.lerp_to_gamma(Color32::BLACK, 0.12),
        )
    };
    let (cima, baixo) = (
        cima.lerp_to_gamma(k.p.destaque, 0.25 * t),
        baixo.lerp_to_gamma(k.p.destaque, 0.25 * t),
    );
    let mut malha = Mesh::default();
    malha.colored_vertex(k.m.p(centro), degrade(cima, baixo, 49.0, 179.0, centro.y));
    for p in &pontos {
        malha.colored_vertex(k.m.p(*p), degrade(cima, baixo, 49.0, 179.0, p.y));
    }
    let total = pontos.len() as u32;
    for indice in 0..total {
        malha.add_triangle(0, 1 + indice, 1 + (indice + 1) % total);
    }
    k.pintor.add(malha);
    k.pintor.add(Shape::closed_line(
        k.m.todos(&pontos),
        k.traco(1.4, k.c.sulco.lerp_to_gamma(k.p.destaque, t)),
    ));
    if k.c.pele.is_some_and(|pele| pele.relevo) {
        palmeiras(k);
    }
    let area = Rect::from_min_max(k.m.p(pos2(205.0, 55.0)), k.m.p(pos2(435.0, 173.0)));
    desenho::dedos(&k.pintor, area, cena.rastros, &k.p);
}

/// Barra de luz dos dois lados do touchpad.
fn barra_de_luz(k: &Pincel<'_>, g: &Geometria, cor: Color32) {
    let acesa = cor != Color32::BLACK;
    for caminho in &g.luz {
        let tela = k.m.todos(caminho);
        if acesa {
            for ponto in caminho.iter().step_by(4) {
                k.brilho(*ponto, 28.0, cor, 0.22);
            }
            k.pintor.add(Shape::line(tela.clone(), k.traco(4.2, cor)));
            k.pintor.add(Shape::line(
                tela,
                k.traco(1.4, cor.lerp_to_gamma(Color32::WHITE, 0.6)),
            ));
        } else {
            k.pintor.add(Shape::line(tela, k.traco(2.6, k.c.sulco)));
        }
    }
}

/// LEDs de jogador logo abaixo do touchpad e os furos do alto-falante.
fn leds_e_alto_falante(k: &Pincel<'_>, leds: u8) {
    for indice in 0..5u8 {
        let centro = pos2(MEIO + (f32::from(indice) - 2.0) * 9.0, 187.0);
        if leds & (1 << indice) != 0 {
            k.brilho(centro, 10.0, Color32::WHITE, 0.6);
            k.pintor
                .circle_filled(k.m.p(centro), k.m.d(1.9), Color32::WHITE);
        } else {
            k.pintor.circle_filled(
                k.m.p(centro),
                k.m.d(1.4),
                k.c.miolo_em(centro.y).lerp_to_gamma(Color32::WHITE, 0.1),
            );
        }
    }
    let furo = Color32::from_black_alpha(220);
    let aro = k.c.miolo_em(204.0).lerp_to_gamma(Color32::WHITE, 0.14);
    for (y, quantos) in [(199.0, 6), (209.0, 5)] {
        for indice in 0..quantos {
            let x = MEIO + (indice as f32 - (quantos - 1) as f32 / 2.0) * 10.0;
            let centro = k.m.p(pos2(x, y));
            k.pintor.circle_filled(centro, k.m.d(2.0), furo);
            k.pintor
                .circle_stroke(centro, k.m.d(2.0), k.traco(0.6, aro));
        }
    }
}

/// Create e Options, com os ícones gravados acima.
fn create_e_options(k: &Pincel<'_>, apertados: [bool; 2]) {
    for ((centro, apertado), chave) in [CREATE, OPTIONS]
        .into_iter()
        .zip(apertados)
        .zip(["create", "options"])
    {
        let t = k.animar(chave, apertado);
        k.brilho(centro, 26.0, k.p.destaque, 0.7 * t);
        let caixa = Rect::from_center_size(
            k.m.p(centro),
            vec2(11.0, 25.0) * k.m.escala * (1.0 - 0.05 * t),
        );
        let raio = CornerRadius::same(k.m.d(5.5).round().clamp(0.0, 255.0) as u8);
        k.pintor
            .rect_filled(caixa, raio, k.c.tecla.lerp_to_gamma(k.p.destaque, t));
        k.pintor.rect_stroke(
            caixa,
            raio,
            k.traco(1.0, k.c.aro.lerp_to_gamma(k.p.destaque, t)),
            StrokeKind::Inside,
        );
    }
    let icone = k.traco(1.3, k.c.icone);
    // Create: três raios.
    let base = pos2(CREATE.x, 67.0);
    for ponta in [
        pos2(CREATE.x - 5.5, 60.5),
        pos2(CREATE.x, 58.5),
        pos2(CREATE.x + 5.5, 60.5),
    ] {
        let inicio = base + (ponta - base) * 0.4;
        k.pintor.line_segment([k.m.p(inicio), k.m.p(ponta)], icone);
    }
    // Options: três linhas.
    for y in [58.5, 62.0, 65.5] {
        k.pintor.line_segment(
            [
                k.m.p(pos2(OPTIONS.x - 4.5, y)),
                k.m.p(pos2(OPTIONS.x + 4.5, y)),
            ],
            icone,
        );
    }
}

/// Direcional: quatro braços separados, cada um com a seta gravada.
fn direcional(k: &Pincel<'_>, direcional: Option<Direcional>) {
    use Direcional as D;
    let ligado = |opcoes: &[D]| direcional.is_some_and(|d| opcoes.contains(&d));
    let bracos = [
        (
            vec2(0.0, -1.0),
            ligado(&[D::Cima, D::CimaDireita, D::CimaEsquerda]),
            "cima",
        ),
        (
            vec2(1.0, 0.0),
            ligado(&[D::Direita, D::CimaDireita, D::BaixoDireita]),
            "direita",
        ),
        (
            vec2(0.0, 1.0),
            ligado(&[D::Baixo, D::BaixoDireita, D::BaixoEsquerda]),
            "baixo",
        ),
        (
            vec2(-1.0, 0.0),
            ligado(&[D::Esquerda, D::CimaEsquerda, D::BaixoEsquerda]),
            "esquerda",
        ),
    ];
    for (direcao, apertado, chave) in bracos {
        let t = k.animar(chave, apertado);
        let lado = vec2(-direcao.y, direcao.x);
        let afundar = 1.0 - 0.04 * t;
        k.brilho(DIRECIONAL + direcao * 32.0, 34.0, k.p.destaque, 0.6 * t);
        let pontos: Vec<Pos2> = BRACO
            .iter()
            .map(|[u, v]| k.m.p(DIRECIONAL + (direcao * *u + lado * *v) * afundar))
            .collect();
        k.pintor.add(Shape::convex_polygon(
            pontos,
            k.c.tecla.lerp_to_gamma(k.p.destaque, 0.85 * t),
            k.traco(1.0, k.c.aro.lerp_to_gamma(k.p.destaque, t)),
        ));
        let ponta = DIRECIONAL + direcao * 40.0 * afundar;
        let base = DIRECIONAL + direcao * 33.0 * afundar;
        k.pintor.add(Shape::convex_polygon(
            vec![
                k.m.p(ponta),
                k.m.p(base - lado * 4.5),
                k.m.p(base + lado * 4.5),
            ],
            k.c.simbolo.lerp_to_gamma(k.p.sobre_destaque, t),
            Stroke::NONE,
        ));
    }
}

#[derive(Debug, Clone, Copy, Hash)]
enum Simbolo {
    Triangulo,
    Circulo,
    Xis,
    Quadrado,
}

/// Botões de ação translúcidos, com o símbolo em cinza; apertados, acendem
/// na cor do símbolo.
fn acao(k: &Pincel<'_>, apertados: [bool; 4]) {
    let a = AFASTAMENTO_DA_ACAO;
    let botoes = [
        (vec2(0.0, -a), COR_DO_TRIANGULO, Simbolo::Triangulo),
        (vec2(a, 0.0), COR_DO_CIRCULO, Simbolo::Circulo),
        (vec2(0.0, a), COR_DO_XIS, Simbolo::Xis),
        (vec2(-a, 0.0), COR_DO_QUADRADO, Simbolo::Quadrado),
    ];
    for ((deslocamento, cor, simbolo), apertado) in botoes.into_iter().zip(apertados) {
        let t = k.animar(simbolo, apertado);
        let centro = ACAO + deslocamento;
        let raio = RAIO_DA_ACAO * (1.0 - 0.05 * t);
        k.brilho(centro, 54.0, cor, 0.75 * t);
        let tela = k.m.p(centro);
        k.pintor.circle_filled(
            tela + vec2(0.0, k.m.d(1.5)),
            k.m.d(raio),
            Color32::from_black_alpha(if k.c.casca_clara { 18 } else { 60 }),
        );
        k.pintor
            .circle_filled(tela, k.m.d(raio), k.c.tecla.lerp_to_gamma(cor, 0.3 * t));
        k.pintor.circle_stroke(
            tela,
            k.m.d(raio),
            k.traco(1.1, k.c.aro.lerp_to_gamma(cor, t)),
        );
        let traco = k.traco(
            2.0,
            k.c.simbolo
                .lerp_to_gamma(cor, t)
                .lerp_to_gamma(Color32::WHITE, 0.25 * t),
        );
        desenhar_simbolo(&k.pintor, simbolo, tela, k.m.d(raio * 0.46), traco);
    }
}

fn desenhar_simbolo(pintor: &Painter, simbolo: Simbolo, centro: Pos2, raio: f32, traco: Stroke) {
    match simbolo {
        Simbolo::Triangulo => {
            let pontos = (0..3)
                .map(|i| {
                    centro
                        + vec2(0.0, raio * 0.15)
                        + Vec2::angled(-TAU / 4.0 + TAU * i as f32 / 3.0) * raio * 1.12
                })
                .collect();
            pintor.add(Shape::closed_line(pontos, traco));
        }
        Simbolo::Circulo => {
            pintor.circle_stroke(centro, raio, traco);
        }
        Simbolo::Xis => {
            let d = raio * 0.8;
            pintor.line_segment([centro + vec2(-d, -d), centro + vec2(d, d)], traco);
            pintor.line_segment([centro + vec2(-d, d), centro + vec2(d, -d)], traco);
        }
        Simbolo::Quadrado => {
            let d = raio * 0.8;
            pintor.rect_stroke(
                Rect::from_center_size(centro, Vec2::splat(2.0 * d)),
                1,
                traco,
                StrokeKind::Middle,
            );
        }
    }
}

/// Analógicos: poço escuro, cabeça com anel texturizado e topo côncavo.
fn analogicos(k: &Pincel<'_>, cena: &Cena<'_>, apertados: [bool; 2]) {
    let poco = k.c.miolo_em(245.0).lerp_to_gamma(Color32::BLACK, 0.45);
    let aro_do_poco = if k.c.pele.is_some() { 0.3 } else { 0.08 };
    let aro_do_poco =
        k.c.miolo_em(215.0)
            .lerp_to_gamma(Color32::WHITE, aro_do_poco);
    let cabeca_clara = luminancia(k.c.analogico) > 0.5;
    let anel = Cores::relevo(k.c.analogico, if cabeca_clara { 0.02 } else { 0.09 });
    let textura = Cores::relevo(k.c.analogico, 0.24);
    let topo = Cores::relevo(k.c.analogico, if cabeca_clara { 0.12 } else { 0.05 });
    let borda_do_topo = Cores::relevo(k.c.analogico, 0.2);
    for (indice, (centro, apertado)) in ANALOGICOS.into_iter().zip(apertados).enumerate() {
        let t = k.animar(("analogico", indice), apertado);
        k.pintor.circle_filled(k.m.p(centro), k.m.d(50.0), poco);
        k.pintor
            .circle_stroke(k.m.p(centro), k.m.d(50.0), k.traco(1.0, aro_do_poco));
        if let Some(rastro) = cena.rastros.analogicos.get(indice) {
            let total = rastro.len().max(1) as f32;
            for (ordem, ponto) in rastro.iter().enumerate() {
                let forca = (ordem as f32 + 1.0) / total;
                k.pintor.circle_filled(
                    k.m.p(centro + *ponto * (CURSO_DO_ANALOGICO + 34.0)),
                    k.m.d(3.5) * forca,
                    k.p.destaque.gamma_multiply(0.5 * forca),
                );
            }
        }
        let posicao = cena.entrada.map_or(Vec2::ZERO, |e| {
            let a = if indice == 0 {
                e.analogico_esquerdo
            } else {
                e.analogico_direito
            };
            vec2(
                (f32::from(a.x) - 127.5) / 127.5,
                (f32::from(a.y) - 127.5) / 127.5,
            )
        });
        let cabeca = centro + posicao * CURSO_DO_ANALOGICO;
        let encolher = 1.0 - 0.05 * t;
        k.brilho(cabeca, 64.0, k.p.destaque, 0.65 * t);
        k.pintor.circle_filled(
            k.m.p(cabeca + vec2(0.0, 3.0)),
            k.m.d(43.0),
            Color32::from_black_alpha(110),
        );
        k.pintor.circle_filled(
            k.m.p(cabeca),
            k.m.d(42.0 * encolher),
            anel.lerp_to_gamma(k.p.destaque, 0.35 * t),
        );
        for (raio, quantos) in [(31.5, 30), (35.5, 34), (39.0, 38)] {
            let defasagem = raio * 0.07;
            for passo in 0..quantos {
                let angulo = TAU * passo as f32 / quantos as f32 + defasagem;
                k.pintor.circle_filled(
                    k.m.p(cabeca + Vec2::angled(angulo) * raio * encolher),
                    k.m.d(0.9),
                    textura,
                );
            }
        }
        k.pintor.circle_filled(
            k.m.p(cabeca),
            k.m.d(28.0 * encolher),
            topo.lerp_to_gamma(k.p.destaque, 0.4 * t),
        );
        // Topo côncavo: o reflexo fica embaixo, a sombra em cima.
        k.brilho(cabeca + vec2(0.0, 10.0), 24.0, Color32::WHITE, 0.09);
        k.pintor.circle_stroke(
            k.m.p(cabeca),
            k.m.d(28.0 * encolher),
            k.traco(1.2, borda_do_topo),
        );
    }
}

/// Botão PS (ou no estilo do Guia do Xbox), botão de mudo e o furo do
/// microfone.
fn centro(k: &Pincel<'_>, ps: bool, mudo: bool, led_do_mudo: bool, xbox: bool) {
    let t_ps = k.animar("ps", ps);
    k.brilho(BOTAO_PS, 38.0, k.p.destaque, 0.8 * t_ps);
    let tela = k.m.p(BOTAO_PS);
    k.pintor.circle_filled(
        tela,
        k.m.d(10.5 * (1.0 - 0.06 * t_ps)),
        Cores::relevo(k.c.analogico, 0.16).lerp_to_gamma(k.p.destaque, t_ps),
    );
    k.pintor.circle_stroke(
        tela,
        k.m.d(10.5),
        k.traco(1.0, Cores::relevo(k.c.analogico, 0.3)),
    );
    if xbox {
        // Anel com um X aceso em verde, como no 3D.
        k.brilho(BOTAO_PS, 30.0, VERDE_DO_XBOX, 0.45);
        let traco = k.traco(1.6, VERDE_DO_XBOX);
        k.pintor.circle_stroke(tela, k.m.d(7.4), traco);
        let braco = k.m.d(3.3);
        for lado in [-1.0, 1.0] {
            k.pintor.line_segment(
                [
                    tela + vec2(-braco, -braco * lado),
                    tela + vec2(braco, braco * lado),
                ],
                traco,
            );
        }
    }

    let t_mudo = k.animar("mudo", mudo);
    if led_do_mudo {
        k.brilho(BOTAO_DO_MUDO, 30.0, COR_DO_MUDO, 0.7);
    }
    k.brilho(BOTAO_DO_MUDO, 30.0, k.p.destaque, 0.7 * t_mudo);
    let cor = if led_do_mudo {
        COR_DO_MUDO
    } else {
        k.c.miolo_em(BOTAO_DO_MUDO.y)
            .lerp_to_gamma(Color32::WHITE, 0.55)
    };
    let caixa = Rect::from_center_size(
        k.m.p(BOTAO_DO_MUDO),
        vec2(34.0, 9.0) * k.m.escala * (1.0 - 0.05 * t_mudo),
    );
    let raio = CornerRadius::same(k.m.d(4.5).round().clamp(0.0, 255.0) as u8);
    k.pintor
        .rect_filled(caixa, raio, cor.lerp_to_gamma(k.p.destaque, t_mudo));
    k.pintor.circle_filled(
        k.m.p(pos2(MEIO, 305.0)),
        k.m.d(1.6),
        Color32::from_black_alpha(230),
    );
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_texto_fora_da_parte_colorida_se_le_em_todos_os_temas() {
        for tema in tema::Tema::TODOS {
            for escuro in [false, true] {
                let p = tema.paleta(escuro);
                let c = tema::testes::contraste(p.texto, p.tecla);
                assert!(c >= 4.5, "{tema:?}: {c}");
            }
        }
    }

    #[test]
    fn um_quadrado_vira_dois_triangulos() {
        let quadrado = [
            pos2(0.0, 0.0),
            pos2(10.0, 0.0),
            pos2(10.0, 10.0),
            pos2(0.0, 10.0),
        ];
        assert_eq!(triangular(&quadrado).len(), 2);
    }

    #[test]
    fn um_l_concavo_vira_quatro_triangulos() {
        let l = [
            pos2(0.0, 0.0),
            pos2(10.0, 0.0),
            pos2(10.0, 4.0),
            pos2(4.0, 4.0),
            pos2(4.0, 10.0),
            pos2(0.0, 10.0),
        ];
        assert_eq!(triangular(&l).len(), 4);
    }

    fn area_do_poligono(pontos: &[Pos2]) -> f32 {
        let n = pontos.len();
        (0..n)
            .map(|i| {
                let (a, b) = (pontos[i], pontos[(i + 1) % n]);
                a.x * b.y - b.x * a.y
            })
            .sum::<f32>()
            .abs()
            / 2.0
    }

    fn area_dos_triangulos(pontos: &[Pos2], triangulos: &[[u32; 3]]) -> f32 {
        triangulos
            .iter()
            .map(|[a, b, c]| {
                area_do_poligono(&[
                    pontos[*a as usize],
                    pontos[*b as usize],
                    pontos[*c as usize],
                ])
            })
            .sum()
    }

    #[test]
    fn as_formas_concavas_sao_cobertas_inteiras() {
        let g = geometria();
        for (pontos, triangulos) in [
            (&g.contorno, &g.triangulos_do_contorno),
            (&g.miolo, &g.triangulos_do_miolo),
        ] {
            let poligono = area_do_poligono(pontos);
            let coberta = area_dos_triangulos(pontos, triangulos);
            assert!(
                (poligono - coberta).abs() < poligono * 1e-3,
                "polígono {poligono}, triângulos {coberta}"
            );
        }
    }

    #[test]
    fn a_curva_passa_pelos_pontos_de_referencia() {
        let g = geometria();
        for (indice, referencia) in CONTORNO_ESQUERDO.iter().enumerate() {
            let amostra = g.contorno[indice * PASSOS];
            assert!((amostra - ponto(*referencia)).length() < 1e-3);
        }
    }

    #[test]
    fn o_desenho_e_simetrico() {
        let g = geometria();
        let n = g.contorno.len();
        // A amostra i e a amostra n - i ficam espelhadas no eixo.
        for i in 1..n {
            let a = g.contorno[i];
            let b = g.contorno[n - i];
            assert!((a.x + b.x - LARGURA).abs() < 1e-2, "{a:?} {b:?}");
            assert!((a.y - b.y).abs() < 1e-2, "{a:?} {b:?}");
        }
    }
}
