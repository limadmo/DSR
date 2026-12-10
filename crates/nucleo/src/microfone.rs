//! Voz do microfone do controle, por Bluetooth.
//!
//! Por USB o microfone é áudio comum do sistema. Por Bluetooth a voz chega
//! dentro de relatórios de entrada 0x31, do mesmo tamanho dos de estado,
//! marcados como áudio: cada um traz um pacote Opus de [`BYTES_DO_PACOTE`]
//! bytes, com 10 ms de som a 48 kHz, num canal só. Este módulo só acha o
//! pacote; descomprimir é com quem chama.
//!
//! O microfone liga pelo bit 0 da máscara do sub-pacote de controle, dentro
//! do fluxo de som ([`crate::som::Fluxo::com_microfone`]), e desliga quando o
//! fluxo segue sem o bit.
//!
//! Conferido num DualSense real em 10/12/2026, por Bluetooth, no Windows
//! (issue 31): com o bit no fluxo 0x36 em silêncio, chegaram 100 pacotes por
//! segundo, todos com o CRC certo e aceitos pelo Opus, e a voz saiu clara.
//! Os relatórios de estado seguiram chegando no meio.
//!
//! Dois cuidados que o teste mostrou:
//!
//! - O bit mandado uma vez só, fora de um fluxo contínuo, não serve.
//! - Outro programa que leia o mesmo controle pode tomar a voz por estado.
//!   Com a Steam aberta, o controle desligou nas duas tentativas; com ela
//!   fechada, nunca.

use crate::crc::{SEMENTE_ENTRADA, crc32_com_semente};
use crate::entrada::{
    CONTEUDO_BLUETOOTH_AUDIO_DO_MICROFONE, ID_BLUETOOTH, MASCARA_DO_CONTEUDO_BLUETOOTH,
    TAMANHO_BLUETOOTH,
};

/// Tamanho do pacote Opus de um relatório de voz.
pub const BYTES_DO_PACOTE: usize = 71;
/// Amostras por segundo da voz.
pub const AMOSTRAS_POR_SEGUNDO: u32 = 48_000;
/// Amostras de um pacote: 10 ms.
pub const AMOSTRAS_POR_PACOTE: usize = 480;

/// Onde o pacote Opus começa no relatório.
const INICIO_DO_PACOTE: usize = 3;

/// O pacote Opus de um relatório de entrada, se ele for de voz e o CRC
/// conferir. Para os outros relatórios (estado, modo reduzido, lixo), `None`.
#[must_use]
pub fn pacote(relatorio: &[u8]) -> Option<&[u8; BYTES_DO_PACOTE]> {
    let quadro = relatorio.first_chunk::<TAMANHO_BLUETOOTH>()?;
    let (conteudo, crc) = quadro.split_last_chunk::<4>()?;
    let [id, marca, ..] = *conteudo else {
        return None;
    };
    if id != ID_BLUETOOTH
        || marca & MASCARA_DO_CONTEUDO_BLUETOOTH != CONTEUDO_BLUETOOTH_AUDIO_DO_MICROFONE
        || crc32_com_semente(SEMENTE_ENTRADA, conteudo) != u32::from_le_bytes(*crc)
    {
        return None;
    }
    conteudo.get(INICIO_DO_PACOTE..)?.first_chunk()
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Relatório do Bluetooth com a marca dada no byte 1 e o CRC certo.
    fn relatorio(marca: u8) -> [u8; TAMANHO_BLUETOOTH] {
        let mut r = [0u8; TAMANHO_BLUETOOTH];
        r[0] = 0x31;
        r[1] = marca;
        for (i, byte) in r[3..74].iter_mut().enumerate() {
            *byte = 0xD4u8.wrapping_add(i as u8);
        }
        let crc = crc32_com_semente(SEMENTE_ENTRADA, &r[..74]);
        r[74..].copy_from_slice(&crc.to_le_bytes());
        r
    }

    #[test]
    fn o_pacote_ocupa_do_byte_3_ao_crc() {
        // Como no controle real: contador nos 4 bits altos, marca 2 nos baixos.
        let r = relatorio(0xA2);
        let pacote = pacote(&r).unwrap();
        assert_eq!(pacote.len(), 71);
        assert_eq!(pacote[0], 0xD4);
        assert_eq!(pacote[..], r[3..74]);
        // 71 bytes de voz e 4 de CRC fecham os 78 do relatório.
        assert_eq!(INICIO_DO_PACOTE + BYTES_DO_PACOTE + 4, TAMANHO_BLUETOOTH);
    }

    #[test]
    fn estado_crc_errado_e_relatorio_curto_nao_sao_voz() {
        assert!(pacote(&relatorio(0x41)).is_none());
        let mut errado = relatorio(0x02);
        errado[20] ^= 1;
        assert!(pacote(&errado).is_none());
        let mut outro = relatorio(0x02);
        outro[0] = 0x01;
        assert!(pacote(&outro).is_none());
        assert!(pacote(&relatorio(0x02)[..40]).is_none());
        assert!(pacote(&[]).is_none());
    }

    #[test]
    fn a_leitura_de_estado_recusa_o_mesmo_relatorio() {
        let r = relatorio(0x72);
        assert!(pacote(&r).is_some());
        assert_eq!(
            crate::entrada::interpretar(&r),
            Err(crate::entrada::ErroEntrada::AudioDoMicrofone)
        );
    }

    #[test]
    fn um_pacote_dura_10_ms() {
        assert_eq!(AMOSTRAS_POR_PACOTE as u32 * 100, AMOSTRAS_POR_SEGUNDO);
    }
}
