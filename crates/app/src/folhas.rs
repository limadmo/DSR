//! Folhas de palmeira em relevo, para o acabamento do controle desenhado.
//!
//! O desenho é próprio, feito por conta: cada folha é uma haste curva com
//! folíolos dos dois lados, mais compridos no meio. As medidas estão na grade
//! do desenho do controle ([`crate::dualsense`]). Só a metade esquerda é
//! guardada; a direita é o espelho dela, no desenho plano e no 3D.

use std::sync::OnceLock;

use eframe::egui::{Pos2, Vec2, pos2};

use crate::dualsense;

/// O maior número de folíolos que o sombreador do 3D aceita.
pub(crate) const LIMITE: usize = 128;
/// Meia largura do folíolo, em relação ao comprimento.
pub(crate) const MEIA_LARGURA: f32 = 0.075;

/// Um folíolo: largo no meio, com as pontas finas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Foliolo {
    pub de: Pos2,
    pub ate: Pos2,
    /// Está no touchpad, e não na lateral.
    pub no_touchpad: bool,
}

/// Uma folha: onde nasce, para onde aponta (graus, 0 à direita e 90 para
/// baixo), o comprimento, quanto verga até a ponta (graus) e quantos pares de
/// folíolos tem.
struct Folha {
    base: Pos2,
    rumo: f32,
    comprimento: f32,
    vergar: f32,
    pares: usize,
    foliolo: f32,
}

impl Folha {
    fn foliolos(&self, no_touchpad: bool, saida: &mut Vec<Foliolo>) {
        let passo = self.comprimento / self.pares as f32;
        let mut haste = self.base;
        for par in 0..self.pares {
            let t = (par as f32 + 0.5) / self.pares as f32;
            let rumo = (self.rumo + self.vergar * t).to_radians();
            haste += Vec2::angled(rumo) * passo;
            // Curtos no pé e na ponta, compridos no meio.
            let tamanho = self.foliolo * (0.35 + 0.65 * (t * std::f32::consts::PI).sin());
            // Abertos no pé, quase na direção da haste na ponta.
            let abertura = (62.0 - 40.0 * t).to_radians();
            for lado in [-1.0, 1.0] {
                let ate = haste + Vec2::angled(rumo + abertura * lado) * tamanho;
                // O que passaria da borda do controle encolhe até caber.
                let cabe = (0..10)
                    .map(|corte| haste + (ate - haste) * (1.0 - 0.1 * corte as f32))
                    .find(|ponta| no_touchpad || dualsense::na_casca(*ponta));
                if let Some(ate) = cabe
                    && (no_touchpad || dualsense::na_casca(haste))
                {
                    saida.push(Foliolo {
                        de: haste,
                        ate,
                        no_touchpad,
                    });
                }
            }
        }
    }
}

/// Os folíolos da metade esquerda do controle.
pub(crate) fn da_esquerda() -> &'static [Foliolo] {
    static FOLIOLOS: OnceLock<Vec<Foliolo>> = OnceLock::new();
    FOLIOLOS.get_or_init(|| {
        let mut saida = Vec::new();
        for folha in [
            // Sobe pela empunhadura, a partir da borda de fora.
            Folha {
                base: pos2(34.0, 412.0),
                rumo: -52.0,
                comprimento: 172.0,
                vergar: -58.0,
                pares: 10,
                foliolo: 84.0,
            },
            // Desce do alto da lateral, por trás do direcional.
            Folha {
                base: pos2(176.0, 66.0),
                rumo: 172.0,
                comprimento: 150.0,
                vergar: -66.0,
                pares: 10,
                foliolo: 58.0,
            },
        ] {
            folha.foliolos(false, &mut saida);
        }
        // Uma palmeira no touchpad: as folhas abrem em volta do alto do tronco.
        for (rumo, vergar) in [
            (-150.0, -50.0),
            (-105.0, -40.0),
            (-65.0, 40.0),
            (-20.0, 60.0),
            (175.0, -60.0),
        ] {
            Folha {
                base: pos2(272.0, 98.0),
                rumo,
                comprimento: 34.0,
                vergar,
                pares: 5,
                foliolo: 13.0,
            }
            .foliolos(true, &mut saida);
        }
        for (de, ate) in [
            (pos2(272.0, 96.0), pos2(277.0, 134.0)),
            (pos2(276.0, 122.0), pos2(287.0, 162.0)),
        ] {
            saida.push(Foliolo {
                de,
                ate,
                no_touchpad: true,
            });
        }
        saida
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn as_folhas_cabem_no_sombreador() {
        assert!(da_esquerda().len() <= LIMITE, "{}", da_esquerda().len());
    }
}
