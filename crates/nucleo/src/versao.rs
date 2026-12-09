//! Versão do controle: o relatório de configuração 0x20.
//!
//! O controle informa a versão do hardware, a do firmware e uma "versão de
//! recursos", que é a que diz o que o aparelho sabe fazer. É por ela que se
//! escolhe o modo de vibração: ver [`Versao::vibracao_indicada`].
//!
//! Disposição do relatório, com o byte de identificador:
//!
//! | Bytes | Conteúdo |
//! |---|---|
//! | 0 | identificador 0x20 |
//! | 1 a 11 | data em que o firmware foi gerado, em texto |
//! | 12 a 19 | hora em que o firmware foi gerado, em texto |
//! | 24 a 27 | versão do hardware |
//! | 28 a 31 | versão do firmware |
//! | 44 e 45 | versão de recursos: menor e maior |
//! | 60 a 63 | CRC, só no Bluetooth |

use crate::crc::{SEMENTE_CONFIGURACAO, crc32_com_semente};
use crate::saida::ModoDeVibracao;
use crate::{ID_PRODUTO_DUALSENSE_EDGE, Transporte};

/// Identificador do relatório de versão.
pub const ID_DO_RELATORIO: u8 = 0x20;
/// Tamanho do relatório de versão, com o byte de identificador. No
/// Bluetooth, os quatro últimos bytes são o CRC32.
pub const TAMANHO: usize = 64;

/// Primeira versão de recursos do DualSense que usa a vibração V2.
const PRIMEIRA_COM_VIBRACAO_V2: VersaoDeRecursos = VersaoDeRecursos {
    maior: 2,
    menor: 21,
};

/// Motivo de o relatório de versão não ter sido lido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroVersao {
    /// Menos de [`TAMANHO`] bytes ou identificador diferente de
    /// [`ID_DO_RELATORIO`].
    RelatorioDesconhecido,
    /// O CRC do relatório por Bluetooth não confere.
    CrcInvalido,
}

/// Versão de recursos: diz o que o controle sabe fazer. Compara-se pela
/// parte maior e depois pela menor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct VersaoDeRecursos {
    /// Parte maior.
    pub maior: u8,
    /// Parte menor.
    pub menor: u8,
}

/// O que o controle informa sobre si mesmo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Versao {
    /// Data em que o firmware foi gerado, em texto ASCII, como "Mmm dd aaaa".
    pub data_do_firmware: [u8; 11],
    /// Hora em que o firmware foi gerado, em texto ASCII, como "hh:mm:ss".
    pub hora_do_firmware: [u8; 8],
    /// Versão do hardware, como o controle informa.
    pub hardware: u32,
    /// Versão do firmware, como o controle informa.
    pub firmware: u32,
    /// Versão de recursos.
    pub recursos: VersaoDeRecursos,
}

impl Versao {
    /// Lê o relatório de versão, com o byte de identificador na frente.
    ///
    /// Só os [`TAMANHO`] primeiros bytes são usados. No Bluetooth o CRC é
    /// conferido; no USB não há CRC.
    ///
    /// # Errors
    ///
    /// [`ErroVersao::RelatorioDesconhecido`] quando o buffer é curto ou o
    /// identificador não é o da versão; [`ErroVersao::CrcInvalido`] quando o
    /// CRC do Bluetooth não confere.
    pub fn interpretar(dados: &[u8], transporte: Transporte) -> Result<Self, ErroVersao> {
        let r = match dados.first_chunk::<TAMANHO>() {
            Some(r) if r[0] == ID_DO_RELATORIO => r,
            _ => return Err(ErroVersao::RelatorioDesconhecido),
        };
        if transporte == Transporte::Bluetooth {
            let (conteudo, crc) = r
                .split_last_chunk::<4>()
                .ok_or(ErroVersao::RelatorioDesconhecido)?;
            if crc32_com_semente(SEMENTE_CONFIGURACAO, conteudo) != u32::from_le_bytes(*crc) {
                return Err(ErroVersao::CrcInvalido);
            }
        }

        let mut data_do_firmware = [0u8; 11];
        if let Some(data) = r.get(1..12) {
            data_do_firmware.copy_from_slice(data);
        }
        let mut hora_do_firmware = [0u8; 8];
        if let Some(hora) = r.get(12..20) {
            hora_do_firmware.copy_from_slice(hora);
        }
        Ok(Self {
            data_do_firmware,
            hora_do_firmware,
            hardware: u32::from_le_bytes([r[24], r[25], r[26], r[27]]),
            firmware: u32::from_le_bytes([r[28], r[29], r[30], r[31]]),
            recursos: VersaoDeRecursos {
                maior: r[45],
                menor: r[44],
            },
        })
    }

    /// Modo de vibração indicado para este controle.
    ///
    /// O DualSense Edge usa sempre o V2. O DualSense comum usa o V2 a partir
    /// da versão de recursos 2.21 e o clássico antes disso. É a regra do
    /// driver do Linux.
    #[must_use]
    pub fn vibracao_indicada(&self, id_do_produto: u16) -> ModoDeVibracao {
        if id_do_produto == ID_PRODUTO_DUALSENSE_EDGE || self.recursos >= PRIMEIRA_COM_VIBRACAO_V2 {
            ModoDeVibracao::V2
        } else {
            ModoDeVibracao::Classico
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::ID_PRODUTO_DUALSENSE;

    /// Relatório montado à mão, com cada campo num valor reconhecível.
    fn relatorio(menor: u8, maior: u8) -> [u8; TAMANHO] {
        let mut r = [0u8; TAMANHO];
        r[0] = ID_DO_RELATORIO;
        r[1..12].copy_from_slice(b"Jun 18 2024");
        r[12..20].copy_from_slice(b"07:15:34");
        r[24..28].copy_from_slice(&0x0100_0208u32.to_le_bytes());
        r[28..32].copy_from_slice(&0x0457_0003u32.to_le_bytes());
        r[44] = menor;
        r[45] = maior;
        r
    }

    fn com_crc(mut r: [u8; TAMANHO]) -> [u8; TAMANHO] {
        let crc = crc32_com_semente(SEMENTE_CONFIGURACAO, &r[..60]);
        r[60..].copy_from_slice(&crc.to_le_bytes());
        r
    }

    #[test]
    fn le_cada_campo_no_seu_lugar() {
        let v = Versao::interpretar(&relatorio(0x15, 0x02), Transporte::Usb).unwrap();
        assert_eq!(&v.data_do_firmware, b"Jun 18 2024");
        assert_eq!(&v.hora_do_firmware, b"07:15:34");
        assert_eq!(v.hardware, 0x0100_0208);
        assert_eq!(v.firmware, 0x0457_0003);
        assert_eq!(
            v.recursos,
            VersaoDeRecursos {
                maior: 2,
                menor: 21
            }
        );
    }

    #[test]
    fn no_bluetooth_confere_o_crc() {
        let certo = com_crc(relatorio(0x15, 0x02));
        assert!(Versao::interpretar(&certo, Transporte::Bluetooth).is_ok());
        let mut errado = certo;
        errado[30] ^= 0x01;
        assert_eq!(
            Versao::interpretar(&errado, Transporte::Bluetooth),
            Err(ErroVersao::CrcInvalido)
        );
        // No USB os quatro últimos bytes não são CRC.
        assert!(Versao::interpretar(&errado, Transporte::Usb).is_ok());
    }

    #[test]
    fn recusa_buffer_curto_e_identificador_errado() {
        let r = relatorio(0, 0);
        assert_eq!(
            Versao::interpretar(&r[..63], Transporte::Usb),
            Err(ErroVersao::RelatorioDesconhecido)
        );
        let mut outro = r;
        outro[0] = 0x05;
        assert_eq!(
            Versao::interpretar(&outro, Transporte::Usb),
            Err(ErroVersao::RelatorioDesconhecido)
        );
        assert_eq!(
            Versao::interpretar(&[], Transporte::Bluetooth),
            Err(ErroVersao::RelatorioDesconhecido)
        );
    }

    #[test]
    fn a_vibracao_v2_comeca_na_versao_2_21() {
        let modo = |menor, maior, produto| {
            Versao::interpretar(&relatorio(menor, maior), Transporte::Usb)
                .unwrap()
                .vibracao_indicada(produto)
        };
        assert_eq!(modo(20, 2, ID_PRODUTO_DUALSENSE), ModoDeVibracao::Classico);
        assert_eq!(modo(21, 2, ID_PRODUTO_DUALSENSE), ModoDeVibracao::V2);
        assert_eq!(modo(0, 3, ID_PRODUTO_DUALSENSE), ModoDeVibracao::V2);
        assert_eq!(modo(255, 1, ID_PRODUTO_DUALSENSE), ModoDeVibracao::Classico);
        // O Edge usa o V2 em qualquer versão.
        assert_eq!(modo(0, 0, ID_PRODUTO_DUALSENSE_EDGE), ModoDeVibracao::V2);
    }
}
