//! Campo de distâncias do controle visto de cima.
//!
//! Para cada ponto do plano xz, em milímetros, guarda quatro distâncias com
//! sinal (negativas dentro):
//!
//! 0. até o contorno do controle;
//! 1. até o miolo escuro, sem o touchpad e a barra de luz;
//! 2. até o touchpad;
//! 3. até as faixas da barra de luz (sem sinal).
//!
//! O modelo usa o campo para dar forma ao corpo, e a placa de vídeo usa a
//! mesma tabela, como textura, para pintar a casca, o miolo, o touchpad e a
//! luz com bordas nítidas.

use eframe::egui::Pos2;

use super::malha::{distancia_a_linha, distancia_ao_poligono};
use crate::dualsense::{self, MEIO};

/// Unidades da grade do desenho 2D por milímetro: o controle tem 160 mm de
/// largura e 640 unidades.
pub const UNIDADES_POR_MM: f32 = 4.0;
/// Linha da grade do desenho que vira z = 0.
pub const CENTRO_DA_GRADE: f32 = 250.0;
/// Folga do campo em volta do controle, para a sombra caber.
const FOLGA: f32 = 24.0;
/// Margem entre o touchpad e o miolo, onde corre a barra de luz.
const MARGEM_DA_LUZ: f32 = 1.6;

/// Ponto da grade do desenho 2D em milímetros (x, z).
pub fn em_mm(p: Pos2) -> [f32; 2] {
    [
        (p.x - MEIO) / UNIDADES_POR_MM,
        (p.y - CENTRO_DA_GRADE) / UNIDADES_POR_MM,
    ]
}

/// Tabela de distâncias sobre uma grade regular do plano xz.
#[derive(Debug, Clone)]
pub struct Campo {
    /// x e z da primeira amostra, em milímetros.
    pub origem: [f32; 2],
    /// Distância entre amostras, em milímetros.
    pub passo: f32,
    /// Amostras em x.
    pub largura: usize,
    /// Amostras em z.
    pub altura: usize,
    /// As quatro distâncias de cada amostra, linha por linha.
    pub dados: Vec<[f32; 4]>,
}

impl Campo {
    /// Mede as distâncias com amostras a cada `passo` milímetros.
    pub fn montar(passo: f32) -> Self {
        let formas = dualsense::formas_de_cima();
        let converter = |pontos: &[Pos2]| pontos.iter().copied().map(em_mm).collect::<Vec<_>>();
        let contorno = converter(formas.contorno);
        let miolo = converter(formas.miolo);
        let touchpad = converter(formas.touchpad);
        let luz = formas.luz.map(converter);

        let (mut minimo, mut maximo) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in &contorno {
            for eixo in 0..2 {
                minimo[eixo] = minimo[eixo].min(p[eixo]);
                maximo[eixo] = maximo[eixo].max(p[eixo]);
            }
        }
        let passo = passo.max(0.05);
        let origem = [minimo[0] - FOLGA, minimo[1] - FOLGA];
        let largura = ((maximo[0] - minimo[0] + 2.0 * FOLGA) / passo).ceil() as usize + 1;
        let altura = ((maximo[1] - minimo[1] + 2.0 * FOLGA) / passo).ceil() as usize + 1;

        let mut dados = Vec::with_capacity(largura * altura);
        for linha in 0..altura {
            let z = origem[1] + linha as f32 * passo;
            for coluna in 0..largura {
                let x = origem[0] + coluna as f32 * passo;
                let d_contorno = distancia_ao_poligono(&contorno, x, z);
                let d_touchpad = distancia_ao_poligono(&touchpad, x, z);
                // O miolo, sem o touchpad nem a faixa da barra de luz.
                let d_miolo = distancia_ao_poligono(&miolo, x, z).max(MARGEM_DA_LUZ - d_touchpad);
                let d_luz = luz
                    .iter()
                    .map(|faixa| distancia_a_linha(faixa, x, z))
                    .fold(f32::MAX, f32::min);
                dados.push([d_contorno, d_miolo, d_touchpad, d_luz]);
            }
        }
        Self {
            origem,
            passo,
            largura,
            altura,
            dados,
        }
    }

    /// As quatro distâncias em (x, z), misturando as amostras vizinhas.
    /// Fora da tabela, vale a borda mais próxima.
    pub fn amostrar(&self, x: f32, z: f32) -> [f32; 4] {
        let u = ((x - self.origem[0]) / self.passo).clamp(0.0, (self.largura - 1) as f32);
        let v = ((z - self.origem[1]) / self.passo).clamp(0.0, (self.altura - 1) as f32);
        let (c0, l0) = (u.floor() as usize, v.floor() as usize);
        let (c1, l1) = (
            (c0 + 1).min(self.largura - 1),
            (l0 + 1).min(self.altura - 1),
        );
        let (fu, fv) = (u - c0 as f32, v - l0 as f32);
        let ler = |c: usize, l: usize| self.dados[l * self.largura + c];
        let (a, b, c, d) = (ler(c0, l0), ler(c1, l0), ler(c0, l1), ler(c1, l1));
        std::array::from_fn(|i| {
            let cima = a[i] + (b[i] - a[i]) * fu;
            let baixo = c[i] + (d[i] - c[i]) * fu;
            cima + (baixo - cima) * fv
        })
    }
}

#[cfg(test)]
mod testes {
    use eframe::egui::pos2;

    use super::*;

    #[test]
    fn o_campo_separa_dentro_e_fora() {
        let campo = Campo::montar(2.0);
        // Centro do controle: dentro do contorno e no miolo.
        let [contorno, miolo, touchpad, _] = campo.amostrar(0.0, 5.0);
        assert!(contorno < -10.0, "{contorno}");
        assert!(miolo < 0.0, "{miolo}");
        assert!(touchpad > 0.0, "{touchpad}");
        // Meio do touchpad: dentro dele e fora do miolo.
        let [_, miolo, touchpad, _] = campo.amostrar(0.0, -35.0);
        assert!(touchpad < -5.0, "{touchpad}");
        assert!(miolo > 0.0, "{miolo}");
        // Longe do controle: fora de tudo.
        let [contorno, ..] = campo.amostrar(0.0, -70.0);
        assert!(contorno > 15.0, "{contorno}");
    }

    #[test]
    fn a_grade_do_desenho_vira_milimetros() {
        assert_eq!(em_mm(pos2(320.0, 250.0)), [0.0, 0.0]);
        assert_eq!(em_mm(pos2(0.0, 290.0)), [-80.0, 10.0]);
    }
}
