//! Háptica por Bluetooth: o relatório de saída 0x32.
//!
//! A háptica do DualSense são dois atuadores, um em cada empunhadura, movidos
//! por um sinal de áudio. Por USB esse sinal vai nos canais 3 e 4 do áudio
//! comum do controle, e este crate não participa: conferido no controle real
//! em 09/12/2026, um tom de 40 Hz no canal 3 tremeu só a empunhadura esquerda
//! e no canal 4, só a direita, sem nenhum pedido de vibração por HID antes.
//! Por Bluetooth o controle não aparece como dispositivo de áudio: o sinal vai
//! dentro de um relatório HID, em quadros de 32 amostras, e é isso que este
//! módulo monta.
//!
//! Conferido num DualSense real em 09/12/2026: um tom nos dois atuadores e em
//! cada um em separado, com o primeiro valor de cada amostra no atuador
//! esquerdo. O formato veio da leitura de projetos de terceiros (fatos, sem
//! código copiado); não há documentação da Sony.
//!
//! Disposição do relatório, com o byte de identificador:
//!
//! | Bytes | Conteúdo |
//! |---|---|
//! | 0 | identificador 0x32 |
//! | 1 | sequência nos 4 bits altos |
//! | 2 a 10 | sub-pacote de controle: cabeçalho 0x91, tamanho 7, sete bytes |
//! | 11 a 76 | sub-pacote de háptica: cabeçalho 0x92, tamanho 64, um quadro |
//! | 77 a 137 | zeros |
//! | 138 a 141 | CRC, com a semente dos relatórios de saída |
//!
//! Dos sete bytes do sub-pacote de controle só os dois últimos têm
//! significado conhecido: a reserva de som ([`crate::som::RESERVA`]) e um
//! contador que avança a cada quadro. Os outros cinco são os valores que
//! funcionaram no controle real.
//!
//! Quem envia precisa manter o ritmo: um relatório a cada
//! [`NANOSSEGUNDOS_POR_QUADRO`]. Mais devagar, o controle fica sem sinal e a
//! vibração falha; mais rápido, os quadros se acumulam.
//!
//! # Convivência com o resto
//!
//! Conferido no mesmo controle em 09/12/2026, por Bluetooth:
//!
//! - **Depois da vibração comum, a háptica precisa de um estado neutro.** Logo
//!   depois de [`crate::saida::Saida::com_vibracao`] (modo V2, ligada e
//!   desligada), o tom foi ignorado. Com um relatório de
//!   [`crate::saida::Saida::nova`] antes, sem os bits de vibração, o mesmo tom
//!   funcionou. Quem alterna entre as duas coisas manda o estado neutro antes
//!   de voltar à háptica.
//! - **Os relatórios de estado não interrompem o tom.** Cor da barra de luz e
//!   efeito de gatilho, mandados no meio de um tom de 8 segundos, foram
//!   aplicados e o tremor seguiu constante.
//! - **A leitura continua, mais devagar.** Durante o tom chegaram cerca de 590
//!   relatórios de entrada por segundo, contra cerca de 695 sem ele, e nenhum
//!   se perdeu pelo contador do Bluetooth.
//! - **O cabo USB ligado junto não atrapalha.** Com o controle nos dois
//!   transportes, o tom mandado pelo Bluetooth chegou igual.
//! - Um tom de 30 segundos saiu constante, sem cortes.

use crate::crc::{SEMENTE_SAIDA, crc32_com_semente};
use crate::saida::gravar;

/// Identificador do relatório de saída que leva um quadro de háptica.
pub const ID_DO_RELATORIO: u8 = 0x32;
/// Tamanho do relatório, com o byte de identificador.
pub const TAMANHO: usize = 142;
/// Amostras por segundo, em cada atuador.
pub const AMOSTRAS_POR_SEGUNDO: u32 = 3000;
/// Amostras de um quadro.
pub const AMOSTRAS_POR_QUADRO: usize = 32;
/// Tempo de um quadro, e portanto o intervalo entre relatórios: 32 amostras
/// a 3000 por segundo, cerca de 10,667 ms.
pub const NANOSSEGUNDOS_POR_QUADRO: u64 = 10_666_667;

pub(crate) const BYTES_POR_QUADRO: usize = AMOSTRAS_POR_QUADRO * 2;
const INICIO_DO_CONTROLE: usize = 2;
const INICIO_DA_HAPTICA: usize = 11;
const INICIO_DO_QUADRO: usize = INICIO_DA_HAPTICA + 2;
const INICIO_DO_CRC: usize = TAMANHO - 4;

/// Sub-pacote de controle: identificador 0x11, com byte de tamanho.
const CABECALHO_DO_CONTROLE: u8 = 0x91;
/// Sub-pacote de háptica: identificador 0x12, com byte de tamanho.
pub(crate) const CABECALHO_DA_HAPTICA: u8 = 0x92;
/// Sub-pacote de controle sem o contador: cabeçalho, tamanho, os cinco bytes
/// de significado desconhecido que funcionaram no controle real e a reserva
/// de som ([`crate::som::RESERVA`]).
pub(crate) const CONTROLE_SEM_CONTADOR: [u8; 8] =
    [CABECALHO_DO_CONTROLE, 7, 0xFE, 0, 0, 0, 0, 0xFF];
const CONTADOR: usize = INICIO_DO_CONTROLE + CONTROLE_SEM_CONTADOR.len();

/// Um instante do sinal: um valor para cada atuador, de -128 a 127.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Amostra {
    /// Atuador da empunhadura esquerda.
    pub esquerda: i8,
    /// Atuador da empunhadura direita.
    pub direita: i8,
}

impl Amostra {
    /// Os dois atuadores parados.
    pub const SILENCIO: Self = Self {
        esquerda: 0,
        direita: 0,
    };
}

/// Um quadro: [`AMOSTRAS_POR_QUADRO`] amostras seguidas, que duram
/// [`NANOSSEGUNDOS_POR_QUADRO`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quadro {
    amostras: [Amostra; AMOSTRAS_POR_QUADRO],
}

impl Quadro {
    /// Quadro com os atuadores parados.
    #[must_use]
    pub const fn silencio() -> Self {
        Self {
            amostras: [Amostra::SILENCIO; AMOSTRAS_POR_QUADRO],
        }
    }

    /// Quadro com as amostras dadas, na ordem em que serão tocadas.
    #[must_use]
    pub const fn novo(amostras: [Amostra; AMOSTRAS_POR_QUADRO]) -> Self {
        Self { amostras }
    }

    /// As amostras do quadro.
    #[must_use]
    pub const fn amostras(&self) -> &[Amostra; AMOSTRAS_POR_QUADRO] {
        &self.amostras
    }

    /// Como o quadro vai no relatório: esquerda e direita intercaladas.
    pub(crate) fn bytes(&self) -> [u8; BYTES_POR_QUADRO] {
        let mut bytes = [0u8; BYTES_POR_QUADRO];
        let (pares, _) = bytes.as_chunks_mut::<2>();
        for (par, amostra) in pares.iter_mut().zip(&self.amostras) {
            *par = [
                amostra.esquerda.cast_unsigned(),
                amostra.direita.cast_unsigned(),
            ];
        }
        bytes
    }
}

impl Default for Quadro {
    fn default() -> Self {
        Self::silencio()
    }
}

/// Monta o relatório de um quadro.
///
/// Da `sequencia` só contam os 4 bits baixos. O `contador` deve avançar de
/// um em um a cada quadro. Para não cuidar dos dois à mão, use [`Fluxo`].
#[must_use]
pub fn relatorio(sequencia: u8, contador: u8, quadro: &Quadro) -> [u8; TAMANHO] {
    let mut r = [0u8; TAMANHO];
    r[0] = ID_DO_RELATORIO;
    r[1] = (sequencia & 0x0F) << 4;
    gravar(&mut r, INICIO_DO_CONTROLE, &CONTROLE_SEM_CONTADOR);
    r[CONTADOR] = contador;
    r[INICIO_DA_HAPTICA] = CABECALHO_DA_HAPTICA;
    r[INICIO_DA_HAPTICA + 1] = BYTES_POR_QUADRO as u8;
    gravar(&mut r, INICIO_DO_QUADRO, &quadro.bytes());
    if let Some(conteudo) = r.get(..INICIO_DO_CRC) {
        let crc = crc32_com_semente(SEMENTE_SAIDA, conteudo);
        gravar(&mut r, INICIO_DO_CRC, &crc.to_le_bytes());
    }
    r
}

/// Cuida da sequência e do contador de um envio contínuo de quadros.
///
/// Crie um ao começar a tocar e chame [`Fluxo::proximo`] a cada quadro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fluxo {
    sequencia: u8,
    contador: u8,
}

impl Fluxo {
    /// Fluxo no começo: sequência e contador em zero.
    #[must_use]
    pub const fn novo() -> Self {
        Self {
            sequencia: 0,
            contador: 0,
        }
    }

    /// Monta o relatório do próximo quadro e avança a sequência e o contador.
    pub fn proximo(&mut self, quadro: &Quadro) -> [u8; TAMANHO] {
        let r = relatorio(self.sequencia, self.contador, quadro);
        self.sequencia = self.sequencia.wrapping_add(1) & 0x0F;
        self.contador = self.contador.wrapping_add(1);
        r
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Um seno de 150 Hz com pico 100, 32 amostras a partir da fase zero: o
    /// primeiro quadro que fez um DualSense real tremer, em 09/12/2026.
    const TOM: [i8; AMOSTRAS_POR_QUADRO] = [
        0, 31, 59, 81, 95, 100, 95, 81, 59, 31, 0, -31, -59, -81, -95, -100, -95, -81, -59, -31, 0,
        31, 59, 81, 95, 100, 95, 81, 59, 31, 0, -31,
    ];

    fn quadro_do_tom() -> Quadro {
        Quadro::novo(TOM.map(|valor| Amostra {
            esquerda: valor,
            direita: valor,
        }))
    }

    #[test]
    fn o_tamanho_do_quadro_bate_com_o_ritmo() {
        // 32 amostras a 3000 por segundo, arredondado para o nanossegundo.
        let exato = AMOSTRAS_POR_QUADRO as u64 * 1_000_000_000 / u64::from(AMOSTRAS_POR_SEGUNDO);
        assert_eq!(NANOSSEGUNDOS_POR_QUADRO.abs_diff(exato), 1);
    }

    #[test]
    fn o_relatorio_e_igual_byte_a_byte_ao_que_funcionou_no_controle() {
        let r = relatorio(0, 0, &quadro_do_tom());
        assert_eq!(r.len(), 142);
        assert_eq!(
            r[..16],
            [
                0x32, 0x00, 0x91, 0x07, 0xFE, 0x00, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x92, 0x40, 0x00,
                0x00, 0x1F
            ]
        );
        assert_eq!(
            r[16..32],
            [
                0x1F, 0x3B, 0x3B, 0x51, 0x51, 0x5F, 0x5F, 0x64, 0x64, 0x5F, 0x5F, 0x51, 0x51, 0x3B,
                0x3B, 0x1F
            ]
        );
        assert_eq!(
            r[32..48],
            [
                0x1F, 0x00, 0x00, 0xE1, 0xE1, 0xC5, 0xC5, 0xAF, 0xAF, 0xA1, 0xA1, 0x9C, 0x9C, 0xA1,
                0xA1, 0xAF
            ]
        );
        assert_eq!(r[73..77], [0x00, 0x00, 0xE1, 0xE1]);
        assert!(r[77..138].iter().all(|b| *b == 0));
        assert_eq!(r[138..], [0xF0, 0x64, 0x0F, 0xBA]);
    }

    #[test]
    fn sequencia_e_contador_vao_nos_seus_lugares() {
        let r = relatorio(0x1B, 200, &Quadro::silencio());
        // Só os 4 bits baixos da sequência, nos 4 bits altos do byte 1.
        assert_eq!(r[1], 0xB0);
        assert_eq!(r[2..11], [0x91, 7, 0xFE, 0, 0, 0, 0, 0xFF, 200]);
        assert_eq!(r[11..13], [0x92, 64]);
        assert!(r[13..138].iter().all(|b| *b == 0));
        let crc = crc32_com_semente(SEMENTE_SAIDA, &r[..138]);
        assert_eq!(r[138..], crc.to_le_bytes());
    }

    #[test]
    fn a_esquerda_vem_antes_da_direita_em_cada_amostra() {
        let mut amostras = [Amostra::SILENCIO; AMOSTRAS_POR_QUADRO];
        amostras[0] = Amostra {
            esquerda: 1,
            direita: -1,
        };
        amostras[31] = Amostra {
            esquerda: -128,
            direita: 127,
        };
        let r = relatorio(0, 0, &Quadro::novo(amostras));
        assert_eq!(r[13..15], [0x01, 0xFF]);
        assert_eq!(r[75..77], [0x80, 0x7F]);
    }

    #[test]
    fn o_fluxo_avanca_e_da_a_volta() {
        let quadro = Quadro::silencio();
        let mut fluxo = Fluxo::novo();
        for n in 0..300u32 {
            let r = fluxo.proximo(&quadro);
            assert_eq!(r[1], ((n % 16) as u8) << 4, "sequência no relatório {n}");
            assert_eq!(r[10], (n % 256) as u8, "contador no relatório {n}");
        }
    }

    #[test]
    fn o_primeiro_relatorio_do_fluxo_e_o_que_funcionou_no_controle() {
        let mut fluxo = Fluxo::novo();
        assert_eq!(
            fluxo.proximo(&quadro_do_tom()),
            relatorio(0, 0, &quadro_do_tom())
        );
    }
}
