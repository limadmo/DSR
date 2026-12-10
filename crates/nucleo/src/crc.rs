//! CRC32 usado nos relatórios por Bluetooth.
//!
//! É o CRC-32 comum (polinômio refletido `0xEDB88320`), calculado sobre um
//! byte de semente seguido dos dados. A semente diz o tipo do relatório.

/// Semente dos relatórios de entrada.
pub const SEMENTE_ENTRADA: u8 = 0xA1;
/// Semente dos relatórios de saída.
pub const SEMENTE_SAIDA: u8 = 0xA2;
/// Semente dos relatórios de configuração (feature).
pub const SEMENTE_CONFIGURACAO: u8 = 0xA3;

const POLINOMIO: u32 = 0xEDB8_8320;
const TABELA: [u32; 256] = gerar_tabela();

#[allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "só roda na compilação, para montar TABELA: um erro aqui para a compilação, não o driver"
)]
const fn gerar_tabela() -> [u32; 256] {
    let mut tabela = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut valor = i as u32;
        let mut bit = 0;
        while bit < 8 {
            valor = if valor & 1 == 1 {
                (valor >> 1) ^ POLINOMIO
            } else {
                valor >> 1
            };
            bit += 1;
        }
        tabela[i] = valor;
        i += 1;
    }
    tabela
}

#[allow(
    clippy::indexing_slicing,
    reason = "o índice é mascarado com 0xFF e a tabela tem 256 posições: não há como sair dela"
)]
const fn avancar(crc: u32, byte: u8) -> u32 {
    TABELA[((crc ^ byte as u32) & 0xFF) as usize] ^ (crc >> 8)
}

/// Calcula o CRC32 de `semente` seguido de `dados`.
#[must_use]
pub fn crc32_com_semente(semente: u8, dados: &[u8]) -> u32 {
    let mut crc = avancar(0xFFFF_FFFF, semente);
    for &byte in dados {
        crc = avancar(crc, byte);
    }
    !crc
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Valor de conferência público do CRC-32: `"123456789"` dá `0xCBF43926`.
    #[test]
    fn confere_com_o_valor_padrao_do_crc32() {
        assert_eq!(crc32_com_semente(b'1', b"23456789"), 0xCBF4_3926);
    }

    #[test]
    fn a_semente_muda_o_resultado() {
        let dados = [1u8, 2, 3];
        assert_ne!(
            crc32_com_semente(SEMENTE_ENTRADA, &dados),
            crc32_com_semente(SEMENTE_SAIDA, &dados)
        );
    }
}
