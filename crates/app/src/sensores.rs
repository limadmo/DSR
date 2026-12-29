//! Giroscópio e acelerômetro em unidades de gente, e a inclinação do
//! controle tirada deles.
//!
//! O serviço lê o controle centenas de vezes por segundo e passa cada leitura
//! a [`Inclinacao::atualizar`]: o giroscópio dá o movimento rápido e a
//! gravidade, medida pelo acelerômetro, corrige o desvio aos poucos (filtro
//! complementar). Os eixos são os de
//! [`ds_nucleo::entrada::Entrada::giroscopio`]: x para a direita, y para cima
//! e z para o jogador.

use std::collections::VecDeque;

use ds_nucleo::calibracao::{
    ACELEROMETRO_UNIDADES_POR_G, Calibracao, GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO,
};

/// Em quanto tempo a gravidade puxa a inclinação para o que ela mede, em
/// segundos. Menor obedece mais ao acelerômetro e treme mais.
const CONSTANTE_DE_TEMPO: f32 = 0.35;
/// Fora desta distância de 1 g o controle está sendo sacudido, e a
/// gravidade medida não serve para corrigir.
const TOLERANCIA_DA_GRAVIDADE: f32 = 0.25;
/// Quanto tempo o botão de zerar observa o controle parado, em segundos.
pub const TEMPO_PARA_ZERAR: f32 = 1.0;
/// Pausa no histórico que faz o gráfico recomeçar, em segundos.
const LACUNA: f64 = 0.5;
/// Maior passo de tempo aceito entre duas leituras, em segundos. Acima
/// disso (controle reconectado, janela parada), a leitura recomeça.
const MAIOR_PASSO: f32 = 0.1;
/// Giro, em graus por segundo, que já conta como o controle na mão. Parado
/// na mesa, o giroscópio calibrado fica bem abaixo disso.
const GIRO_DE_QUEM_PEGOU: f32 = 6.0;

/// Uma leitura dos sensores, já calibrada.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Leitura {
    /// Giro em graus por segundo: arfagem (x), guinada (y) e rolagem (z).
    pub giro: [f32; 3],
    /// Aceleração em g, nos eixos x, y e z. Parado, mede +1 g no eixo que
    /// aponta para cima.
    pub aceleracao: [f32; 3],
}

impl Leitura {
    /// Converte os valores brutos com a calibração do controle ou, sem ela,
    /// com a faixa nominal dos sensores.
    pub fn de(
        giroscopio: [i16; 3],
        acelerometro: [i16; 3],
        calibracao: Option<&Calibracao>,
    ) -> Self {
        let c = calibracao.copied().unwrap_or(Calibracao::RESERVA);
        let por_grau = GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO as f32;
        let por_g = ACELEROMETRO_UNIDADES_POR_G as f32;
        Self {
            giro: c.giroscopio(giroscopio).map(|v| v as f32 / por_grau),
            aceleracao: c.acelerometro(acelerometro).map(|v| v as f32 / por_g),
        }
    }

    /// Tamanho da aceleração, em g.
    pub fn forca(&self) -> f32 {
        let [x, y, z] = self.aceleracao;
        (x * x + y * y + z * z).sqrt()
    }

    /// O controle está sendo mexido: algum eixo gira a
    /// [`GIRO_DE_QUEM_PEGOU`] ou mais.
    pub fn em_movimento(&self) -> bool {
        self.giro.iter().any(|g| g.abs() >= GIRO_DE_QUEM_PEGOU)
    }
}

/// O que a interface mostra dos sensores.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Movimento {
    /// A última leitura, sem o desvio tirado pelo botão de zerar.
    pub leitura: Leitura,
    /// Frente (arfagem, positiva com a barra de luz subindo) e lados
    /// (rolagem, positiva com a empunhadura esquerda descendo), em radianos,
    /// a partir da posição de repouso.
    pub inclinacao: [f32; 2],
    /// O botão de zerar ainda está observando o controle.
    pub zerando: bool,
}

/// Inclinação do controle, estimada leitura a leitura.
#[derive(Debug, Clone, Default)]
pub struct Inclinacao {
    /// Frente e lados, em radianos, medidos do plano da mesa.
    angulos: Option<[f32; 2]>,
    /// Desvio do giroscópio parado, em graus por segundo.
    vies: [f32; 3],
    /// Ângulos que o 3D mostra como "deitado".
    repouso: [f32; 2],
    zerando: Option<Zerando>,
}

#[derive(Debug, Clone, Default)]
struct Zerando {
    tempo: f32,
    leituras: u32,
    giro: [f32; 3],
    angulos: [f32; 2],
}

impl Inclinacao {
    /// Junta uma leitura, `passo` segundos depois da anterior.
    pub fn atualizar(&mut self, leitura: &Leitura, passo: f32) {
        let medido = pela_gravidade(leitura.aceleracao);
        self.observar_para_zerar(leitura, medido, passo);
        let Some([frente, lado]) = self.angulos else {
            self.angulos = Some(medido);
            return;
        };
        if !(0.0..=MAIOR_PASSO).contains(&passo) {
            self.angulos = Some(medido);
            return;
        }
        let giro = std::array::from_fn::<f32, 3, _>(|i| leitura.giro[i] - self.vies[i]);
        let previsto = [
            frente + giro[0].to_radians() * passo,
            lado + giro[2].to_radians() * passo,
        ];
        let peso = if (leitura.forca() - 1.0).abs() < TOLERANCIA_DA_GRAVIDADE {
            1.0 - (-passo / CONSTANTE_DE_TEMPO).exp()
        } else {
            0.0
        };
        self.angulos = Some([
            previsto[0] + diferenca(medido[0], previsto[0]) * peso,
            embrulhar(previsto[1] + diferenca(medido[1], previsto[1]) * peso),
        ]);
    }

    /// Começa a zerar: por [`TEMPO_PARA_ZERAR`] segundos, mede o desvio do
    /// giroscópio e a posição atual, que vira o repouso.
    pub fn zerar(&mut self) {
        self.zerando = Some(Zerando::default());
    }

    /// O que a interface mostra, com a última leitura.
    pub fn movimento(&self, leitura: &Leitura) -> Movimento {
        let [frente, lado] = self.angulos.unwrap_or_default();
        Movimento {
            leitura: Leitura {
                giro: std::array::from_fn(|i| leitura.giro[i] - self.vies[i]),
                aceleracao: leitura.aceleracao,
            },
            inclinacao: [frente - self.repouso[0], embrulhar(lado - self.repouso[1])],
            zerando: self.zerando.is_some(),
        }
    }

    fn observar_para_zerar(&mut self, leitura: &Leitura, medido: [f32; 2], passo: f32) {
        let Some(z) = &mut self.zerando else {
            return;
        };
        z.tempo += passo.clamp(0.0, MAIOR_PASSO);
        z.leituras += 1;
        for (soma, valor) in z.giro.iter_mut().zip(leitura.giro) {
            *soma += valor;
        }
        z.angulos[0] += medido[0];
        z.angulos[1] += medido[1];
        if z.tempo < TEMPO_PARA_ZERAR {
            return;
        }
        let n = z.leituras as f32;
        self.vies = z.giro.map(|soma| soma / n);
        self.repouso = z.angulos.map(|soma| soma / n);
        // Parado, a gravidade é a medida certa: a estimativa recomeça dela.
        self.angulos = Some(self.repouso);
        self.zerando = None;
    }
}

/// Frente e lados que a gravidade mostra, em radianos.
pub fn pela_gravidade([x, y, z]: [f32; 3]) -> [f32; 2] {
    [(-z).atan2(x.hypot(y)), x.atan2(y)]
}

/// `a - b`, pelo caminho mais curto na volta.
fn diferenca(a: f32, b: f32) -> f32 {
    embrulhar(a - b)
}

/// Ângulo entre -π e π.
fn embrulhar(angulo: f32) -> f32 {
    angulo.sin().atan2(angulo.cos())
}

/// As leituras dos últimos segundos, para o gráfico.
#[derive(Debug, Default)]
pub struct Historico {
    amostras: VecDeque<(f64, Leitura)>,
}

impl Historico {
    /// Guarda uma leitura do instante `agora` e esquece as mais velhas que
    /// `janela` segundos.
    pub fn guardar(&mut self, agora: f64, leitura: Leitura, janela: f64) {
        // Depois de uma pausa (outra aba, controle parado), o gráfico recomeça
        // em vez de ligar os pontos por cima do buraco.
        if self
            .amostras
            .back()
            .is_some_and(|(quando, _)| agora - quando > LACUNA)
        {
            self.amostras.clear();
        }
        self.amostras.push_back((agora, leitura));
        while self
            .amostras
            .front()
            .is_some_and(|(quando, _)| agora - quando > janela)
        {
            self.amostras.pop_front();
        }
    }

    /// O instante da leitura mais nova.
    pub fn ultima(&self) -> Option<f64> {
        self.amostras.back().map(|(quando, _)| *quando)
    }

    /// As leituras, da mais velha à mais nova.
    pub fn amostras(&self) -> impl Iterator<Item = &(f64, Leitura)> + Clone {
        self.amostras.iter()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const PASSO: f32 = 1.0 / 250.0;

    fn parado(aceleracao: [f32; 3]) -> Leitura {
        Leitura {
            giro: [0.0; 3],
            aceleracao,
        }
    }

    fn perto(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.02
    }

    #[test]
    fn a_gravidade_da_frente_e_os_lados() {
        // Deitado na mesa.
        let [f, l] = pela_gravidade([0.0, 1.0, 0.0]);
        assert!(perto(f, 0.0) && perto(l, 0.0));
        // Barra de luz para cima: -1 g em z.
        let [f, _] = pela_gravidade([0.0, 0.0, -1.0]);
        assert!(perto(f, std::f32::consts::FRAC_PI_2));
        // Empunhadura esquerda para baixo: +1 g em x.
        let [_, l] = pela_gravidade([1.0, 0.0, 0.0]);
        assert!(perto(l, std::f32::consts::FRAC_PI_2));
    }

    #[test]
    fn a_leitura_de_reserva_da_um_g_deitado() {
        let leitura = Leitura::de([0; 3], [0, 8192, 0], None);
        assert!(perto(leitura.aceleracao[1], 1.0));
        assert!(perto(leitura.forca(), 1.0));
    }

    #[test]
    fn o_giroscopio_move_e_a_gravidade_traz_de_volta() {
        let mut i = Inclinacao::default();
        let deitado = parado([0.0, 1.0, 0.0]);
        i.atualizar(&deitado, PASSO);
        // Meio segundo girando a frente para cima a 90 °/s, sem a gravidade
        // acompanhar (como se o sensor de aceleração estivesse sacudido).
        let girando = Leitura {
            giro: [90.0, 0.0, 0.0],
            aceleracao: [0.0, 2.0, 0.0],
        };
        for _ in 0..125 {
            i.atualizar(&girando, PASSO);
        }
        let [f, _] = i.movimento(&girando).inclinacao;
        assert!(perto(f, 45f32.to_radians()), "frente {f}");
        // Parado e deitado, a gravidade puxa de volta para zero.
        for _ in 0..1000 {
            i.atualizar(&deitado, PASSO);
        }
        let [f, l] = i.movimento(&deitado).inclinacao;
        assert!(perto(f, 0.0) && perto(l, 0.0), "frente {f}, lados {l}");
    }

    #[test]
    fn zerar_tira_o_desvio_e_marca_o_repouso() {
        let mut i = Inclinacao::default();
        // Parado, inclinado 30° para a frente, com o giroscópio desviando.
        let s = 30f32.to_radians();
        let leitura = Leitura {
            giro: [1.5, -0.5, 0.25],
            aceleracao: [0.0, s.cos(), -s.sin()],
        };
        i.zerar();
        assert!(i.movimento(&leitura).zerando);
        for _ in 0..300 {
            i.atualizar(&leitura, PASSO);
        }
        let m = i.movimento(&leitura);
        assert!(!m.zerando);
        assert!(m.leitura.giro.iter().all(|g| g.abs() < 1e-3));
        assert!(perto(m.inclinacao[0], 0.0) && perto(m.inclinacao[1], 0.0));
        // Parado, o desvio já não gira o 3D.
        for _ in 0..2500 {
            i.atualizar(&leitura, PASSO);
        }
        let [f, l] = i.movimento(&leitura).inclinacao;
        assert!(perto(f, 0.0) && perto(l, 0.0), "frente {f}, lados {l}");
    }

    #[test]
    fn um_passo_grande_recomeca_pela_gravidade() {
        let mut i = Inclinacao::default();
        i.atualizar(&parado([0.0, 1.0, 0.0]), PASSO);
        i.atualizar(&parado([1.0, 0.0, 0.0]), 5.0);
        let [_, l] = i.movimento(&parado([1.0, 0.0, 0.0])).inclinacao;
        assert!(perto(l, std::f32::consts::FRAC_PI_2));
    }

    #[test]
    fn o_historico_esquece_o_que_passou_da_janela() {
        let mut h = Historico::default();
        for i in 0..100 {
            h.guardar(f64::from(i) * 0.1, Leitura::default(), 5.0);
        }
        let primeira = h.amostras().next().map(|(t, _)| *t);
        assert!(primeira.is_some_and(|t| t >= 4.9 - 1e-9));
        assert!(h.ultima().is_some_and(|t| perto(t as f32, 9.9)));
    }
}
