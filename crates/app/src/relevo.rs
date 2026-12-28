//! O relevo do controle nos temas do GTA 6: cortes em zigue-zague na casca e
//! duas palmeiras impressas no touchpad.
//!
//! O desenho é próprio. Do controle da edição do jogo vêm só os motivos e
//! onde ficam: lâminas que descem do canto do L1, dentes embaixo do R1, um
//! leque debaixo dos botões de ação e franjas nas empunhaduras, diferentes de
//! cada lado. As medidas estão na grade do desenho do controle
//! ([`crate::dualsense`]).

use std::sync::OnceLock;

use eframe::egui::{Pos2, Vec2, pos2};

use crate::dualsense;

/// O maior número de riscos que o sombreador do 3D aceita.
pub(crate) const LIMITE: usize = 288;
/// Meia largura do folíolo da palmeira, em relação ao comprimento.
pub(crate) const MEIA_LARGURA: f32 = 0.085;
/// Até onde vai a sombra do degrau de um corte.
pub(crate) const SOMBRA: f32 = 6.0;
/// De onde vem a luz que marca os cortes: do alto, à esquerda.
pub(crate) const LUZ: Vec2 = Vec2::new(-0.6, -0.8);

/// Um risco reto. Num corte, o lado fundo fica à direita de quem vai de `de`
/// para `ate`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Risco {
    pub de: Pos2,
    pub ate: Pos2,
    /// Quanto a sombra do degrau alcança em cada ponta, de 0 a 1: ela nasce e
    /// morre nos vértices do corte.
    pub alcance: [f32; 2],
}

impl Risco {
    /// Para o lado fundo.
    pub fn para_o_fundo(&self) -> Vec2 {
        let ao_longo = (self.ate - self.de).normalized();
        Vec2::new(-ao_longo.y, ao_longo.x)
    }
}

/// Os riscos do controle inteiro.
pub(crate) struct Relevo {
    /// Folíolos da palmeira da esquerda; a da direita é o espelho.
    pub palmeira: Vec<Risco>,
    pub esquerda: Vec<Risco>,
    pub direita: Vec<Risco>,
}

/// Uma linha quebrada: cada vértice e quanto o lado que chega nele encurva, em
/// relação ao comprimento.
type Corte = &'static [(f32, f32, f32)];

const ESQUERDA: [Corte; 4] = [
    // Lâminas que descem do canto do L1 e passam por trás do direcional.
    &[
        (131.0, 60.0, 0.0),
        (156.0, 97.0, -0.08),
        (106.0, 62.0, 0.05),
        (143.0, 108.0, -0.08),
        (82.0, 68.0, 0.05),
        (112.0, 106.0, -0.08),
        (56.0, 77.0, 0.06),
        (88.0, 124.0, -0.08),
        (40.0, 102.0, 0.06),
        (68.0, 136.0, -0.08),
        (33.0, 124.0, 0.06),
        (47.0, 147.0, -0.08),
    ],
    // Entre o direcional e o touchpad.
    &[
        (162.0, 139.0, 0.0),
        (189.0, 146.0, -0.06),
        (163.0, 152.0, -0.06),
        (188.0, 158.0, -0.06),
    ],
    // Debaixo do direcional.
    &[
        (94.0, 183.0, 0.0),
        (71.0, 212.0, 0.1),
        (122.0, 192.0, -0.1),
        (160.0, 183.0, -0.06),
        (131.0, 216.0, 0.1),
        (153.0, 207.0, -0.08),
    ],
    // Franja da empunhadura: desce pela borda e volta em dentes.
    &[
        (27.0, 164.0, 0.0),
        (43.0, 178.0, -0.08),
        (26.0, 180.0, 0.05),
        (72.0, 258.0, -0.12),
        (48.0, 233.0, 0.06),
        (76.0, 288.0, -0.08),
        (60.0, 270.0, 0.05),
        (78.0, 344.0, -0.08),
        (64.0, 312.0, 0.05),
        (72.0, 398.0, -0.08),
        (61.0, 358.0, 0.05),
        (57.0, 422.0, -0.05),
        (50.0, 354.0, 0.04),
        (44.0, 392.0, -0.05),
        (39.0, 328.0, 0.04),
        (32.0, 370.0, -0.05),
        (28.0, 304.0, 0.04),
        (25.0, 336.0, -0.05),
    ],
];

const DIREITA: [Corte; 7] = [
    // Dentes embaixo do R1.
    &[
        (519.0, 58.0, 0.0),
        (514.0, 83.0, 0.04),
        (529.0, 60.0, 0.04),
        (528.0, 80.0, 0.04),
        (542.0, 62.0, 0.04),
        (541.0, 84.0, 0.04),
        (553.0, 64.0, 0.04),
        (559.0, 78.0, 0.04),
        (564.0, 67.0, 0.04),
    ],
    // Uma haste comprida, que passa por trás do quadrado e do círculo.
    &[(450.0, 166.0, 0.0), (470.0, 153.0, 0.05)],
    &[
        (500.0, 143.0, 0.0),
        (519.0, 131.0, 0.05),
        (511.0, 149.0, 0.04),
        (566.0, 135.0, 0.08),
    ],
    &[(543.0, 149.0, 0.0), (566.0, 141.0, 0.06)],
    &[(594.0, 144.0, 0.0), (612.0, 150.0, 0.05)],
    // Leque debaixo dos botões de ação.
    &[
        (492.0, 214.0, 0.0),
        (537.0, 257.0, -0.05),
        (504.0, 208.0, 0.06),
        (563.0, 254.0, -0.05),
        (534.0, 216.0, 0.06),
        (584.0, 249.0, -0.05),
        (552.0, 199.0, 0.06),
        (601.0, 238.0, -0.05),
        (566.0, 182.0, 0.06),
        (609.0, 217.0, -0.05),
        (588.0, 176.0, 0.06),
        (613.0, 195.0, -0.05),
    ],
    // Franja da empunhadura, da borda para dentro.
    &[
        (616.0, 260.0, 0.0),
        (577.0, 302.0, 0.08),
        (604.0, 286.0, -0.05),
        (556.0, 345.0, 0.1),
        (587.0, 322.0, -0.05),
        (560.0, 368.0, 0.08),
        (600.0, 329.0, -0.05),
        (584.0, 356.0, 0.06),
        (615.0, 316.0, -0.05),
        (601.0, 362.0, 0.06),
        (613.0, 334.0, -0.05),
    ],
];

/// Os riscos de um lado: cada trecho encurvado vira até três retas, e o que
/// passaria da borda do controle fica de fora.
fn riscos(cortes: &[Corte]) -> Vec<Risco> {
    let mut saida = Vec::new();
    for corte in cortes {
        for par in corte.windows(2) {
            let (de, ate) = (pos2(par[0].0, par[0].1), pos2(par[1].0, par[1].1));
            let vao = ate - de;
            let puxado = de + vao * 0.5 + vao.rot90() * (par[1].2 * 2.0);
            let partes = if vao.length() < 30.0 { 2 } else { 3 };
            let em = |i: usize| {
                let t = i as f32 / partes as f32;
                let (a, b) = (de.lerp(puxado, t), puxado.lerp(ate, t));
                a.lerp(b, t)
            };
            for parte in 0..partes {
                let risco = Risco {
                    de: em(parte),
                    ate: em(parte + 1),
                    alcance: [parte, parte + 1]
                        .map(|i| (i as f32 / partes as f32 * std::f32::consts::PI).sin()),
                };
                if dualsense::na_casca(risco.de) && dualsense::na_casca(risco.ate) {
                    saida.push(risco);
                }
            }
        }
    }
    saida
}

/// A palmeira da esquerda do touchpad: folhas que caem em volta do alto do
/// tronco, com os folíolos pendurados.
fn palmeira() -> Vec<Risco> {
    const PARES: usize = 6;
    let inteiro = |de: Pos2, ate: Pos2| Risco {
        de,
        ate,
        alcance: [1.0; 2],
    };
    let topo = pos2(268.0, 92.0);
    let mut saida = Vec::new();
    // Para onde cada folha aponta, quanto verga até a ponta (graus) e o
    // comprimento.
    for (rumo, vergar, comprimento) in [
        (-168.0_f32, -62.0_f32, 40.0_f32),
        (-138.0, -68.0, 46.0),
        (-100.0, -38.0, 32.0),
        (-62.0, 52.0, 36.0),
        (-34.0, 72.0, 46.0),
        (0.0, 66.0, 38.0),
    ] {
        let mut haste = topo;
        for par in 0..PARES {
            let t = (par as f32 + 0.5) / PARES as f32;
            let rumo = (rumo + vergar * t).to_radians();
            let antes = haste;
            haste += Vec2::angled(rumo) * (comprimento / PARES as f32);
            let tamanho = 15.0 * (0.4 + 0.6 * (t * std::f32::consts::PI).sin());
            let abertura = (58.0 - 34.0 * t).to_radians();
            for lado in [-1.0, 1.0] {
                let ponta = haste + Vec2::angled(rumo + abertura * lado) * tamanho;
                saida.push(inteiro(antes, ponta));
            }
        }
    }
    for (de, ate) in [
        ((267.0, 90.0), (273.0, 130.0)),
        ((271.0, 112.0), (278.0, 150.0)),
        ((275.0, 132.0), (286.0, 168.0)),
    ] {
        saida.push(inteiro(pos2(de.0, de.1), pos2(ate.0, ate.1)));
    }
    saida
}

/// O relevo, montado uma vez só.
pub(crate) fn do_controle() -> &'static Relevo {
    static RELEVO: OnceLock<Relevo> = OnceLock::new();
    RELEVO.get_or_init(|| Relevo {
        palmeira: palmeira(),
        esquerda: riscos(&ESQUERDA),
        direita: riscos(&DIREITA),
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn os_riscos_cabem_no_sombreador() {
        let r = do_controle();
        let total = r.palmeira.len() + r.esquerda.len() + r.direita.len();
        assert!(total <= LIMITE, "{total}");
    }

    /// Um vértice fora da casca apagaria um pedaço do desenho sem avisar.
    #[test]
    fn todo_vertice_dos_cortes_fica_na_casca() {
        for (x, y, _) in ESQUERDA.iter().chain(&DIREITA).copied().flatten() {
            assert!(dualsense::na_casca(pos2(*x, *y)), "{x} {y}");
        }
    }
}
