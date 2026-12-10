//! Contas de 3D: vetores e matrizes 4 × 4, sem biblioteca de fora.
//!
//! O espaço é o do controle, em milímetros: x para a direita, y para cima e
//! z para o jogador, como nos sensores do DualSense.

use std::ops::{Add, AddAssign, Mul, Neg, Sub};

/// Vetor ou ponto em 3D.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct V3 {
    /// Direita.
    pub x: f32,
    /// Cima.
    pub y: f32,
    /// Para o jogador.
    pub z: f32,
}

/// Atalho para montar um [`V3`].
pub const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

impl V3 {
    /// Produto escalar.
    pub fn dot(self, outro: Self) -> f32 {
        self.x * outro.x + self.y * outro.y + self.z * outro.z
    }

    /// Produto vetorial.
    pub fn cross(self, outro: Self) -> Self {
        v3(
            self.y * outro.z - self.z * outro.y,
            self.z * outro.x - self.x * outro.z,
            self.x * outro.y - self.y * outro.x,
        )
    }

    /// Comprimento.
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    /// O mesmo vetor com comprimento 1; o vetor nulo continua nulo.
    pub fn normalized(self) -> Self {
        let comprimento = self.length();
        if comprimento > 1e-12 {
            self * (1.0 / comprimento)
        } else {
            Self::default()
        }
    }

    /// Mistura linear: `t = 0` dá `self`, `t = 1` dá `outro`.
    pub fn lerp(self, outro: Self, t: f32) -> Self {
        self + (outro - self) * t
    }
}

impl Add for V3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl AddAssign for V3 {
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}

impl Sub for V3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f32> for V3 {
    type Output = Self;
    fn mul(self, k: f32) -> Self {
        v3(self.x * k, self.y * k, self.z * k)
    }
}

impl Neg for V3 {
    type Output = Self;
    fn neg(self) -> Self {
        v3(-self.x, -self.y, -self.z)
    }
}

/// Matriz 4 × 4 guardada em colunas, como o WGSL espera.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct M4(pub [[f32; 4]; 4]);

impl M4 {
    /// Identidade.
    pub const IDENTIDADE: Self = Self([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]);

    /// Translação.
    pub const fn translacao(v: V3) -> Self {
        Self([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [v.x, v.y, v.z, 1.0],
        ])
    }

    /// Escala em cada eixo; `-1` em x espelha.
    pub const fn escala(v: V3) -> Self {
        Self([
            [v.x, 0.0, 0.0, 0.0],
            [0.0, v.y, 0.0, 0.0],
            [0.0, 0.0, v.z, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    /// Giro em torno de x, pela regra da mão direita.
    pub fn giro_x(angulo: f32) -> Self {
        let (s, c) = angulo.sin_cos();
        Self([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, c, s, 0.0],
            [0.0, -s, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    /// Giro em torno de y, pela regra da mão direita.
    pub fn giro_y(angulo: f32) -> Self {
        let (s, c) = angulo.sin_cos();
        Self([
            [c, 0.0, -s, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [s, 0.0, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    /// Giro em torno de z, pela regra da mão direita.
    pub fn giro_z(angulo: f32) -> Self {
        let (s, c) = angulo.sin_cos();
        Self([
            [c, s, 0.0, 0.0],
            [-s, c, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    /// Perspectiva com a profundidade de 0 a 1, como no `wgpu`.
    pub fn perspectiva(campo_vertical: f32, aspecto: f32, perto: f32, longe: f32) -> Self {
        let f = 1.0 / (campo_vertical / 2.0).tan();
        let aspecto = aspecto.max(1e-3);
        Self([
            [f / aspecto, 0.0, 0.0, 0.0],
            [0.0, f, 0.0, 0.0],
            [0.0, 0.0, longe / (perto - longe), -1.0],
            [0.0, 0.0, perto * longe / (perto - longe), 0.0],
        ])
    }

    /// Câmera no `olho`, olhando para o `alvo`.
    pub fn olhar(olho: V3, alvo: V3, cima: V3) -> Self {
        let frente = (alvo - olho).normalized();
        let lado = frente.cross(cima).normalized();
        let acima = lado.cross(frente);
        Self([
            [lado.x, acima.x, -frente.x, 0.0],
            [lado.y, acima.y, -frente.y, 0.0],
            [lado.z, acima.z, -frente.z, 0.0],
            [-lado.dot(olho), -acima.dot(olho), frente.dot(olho), 1.0],
        ])
    }

    /// Aplica a um ponto, com a divisão por w.
    pub fn ponto(&self, p: V3) -> V3 {
        let m = &self.0;
        let x = m[0][0] * p.x + m[1][0] * p.y + m[2][0] * p.z + m[3][0];
        let y = m[0][1] * p.x + m[1][1] * p.y + m[2][1] * p.z + m[3][1];
        let z = m[0][2] * p.x + m[1][2] * p.y + m[2][2] * p.z + m[3][2];
        let w = m[0][3] * p.x + m[1][3] * p.y + m[2][3] * p.z + m[3][3];
        let w = if w.abs() > 1e-12 { w } else { 1.0 };
        v3(x / w, y / w, z / w)
    }
}

impl Mul for M4 {
    type Output = Self;
    fn mul(self, outra: Self) -> Self {
        let mut saida = [[0.0; 4]; 4];
        for (coluna, destino) in saida.iter_mut().enumerate() {
            for (linha, valor) in destino.iter_mut().enumerate() {
                *valor = (0..4).map(|k| self.0[k][linha] * outra.0[coluna][k]).sum();
            }
        }
        Self(saida)
    }
}

/// Passagem suave de 0 (em `a`) para 1 (em `b`), como o `smoothstep` do WGSL.
pub fn suave(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn perto(a: V3, b: V3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn giros_seguem_a_mao_direita() {
        let quarto = std::f32::consts::FRAC_PI_2;
        assert!(perto(
            M4::giro_x(quarto).ponto(v3(0.0, 1.0, 0.0)),
            v3(0.0, 0.0, 1.0)
        ));
        assert!(perto(
            M4::giro_y(quarto).ponto(v3(0.0, 0.0, 1.0)),
            v3(1.0, 0.0, 0.0)
        ));
        assert!(perto(
            M4::giro_z(quarto).ponto(v3(1.0, 0.0, 0.0)),
            v3(0.0, 1.0, 0.0)
        ));
    }

    #[test]
    fn a_composicao_aplica_da_direita_para_a_esquerda() {
        let m = M4::translacao(v3(10.0, 0.0, 0.0)) * M4::escala(v3(2.0, 2.0, 2.0));
        assert!(perto(m.ponto(v3(1.0, 1.0, 1.0)), v3(12.0, 2.0, 2.0)));
    }

    #[test]
    fn a_camera_poe_o_alvo_no_centro_da_tela() {
        let olho = v3(0.0, 300.0, 400.0);
        let vista = M4::olhar(olho, V3::default(), v3(0.0, 1.0, 0.0));
        let projecao = M4::perspectiva(0.5, 1.5, 10.0, 2000.0);
        let centro = (projecao * vista).ponto(V3::default());
        assert!(centro.x.abs() < 1e-4 && centro.y.abs() < 1e-4);
        assert!(centro.z > 0.0 && centro.z < 1.0);
        // O que fica mais longe tem profundidade maior.
        let longe = (projecao * vista).ponto(v3(0.0, -300.0, -400.0));
        assert!(longe.z > centro.z);
    }
}
