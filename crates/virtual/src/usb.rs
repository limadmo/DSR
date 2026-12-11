//! Pedidos de controle padrão do USB (capítulo 9 da especificação), comuns
//! a todo aparelho virtual.

use ds_usbip::urb::{Direcao, Envio, Resposta};

/// `bmRequestType`: o tipo nos bits 5 e 6.
const TIPO: u8 = 0x60;
/// Tipo padrão.
const PADRAO: u8 = 0x00;

const GET_STATUS: u8 = 0x00;
const CLEAR_FEATURE: u8 = 0x01;
const SET_FEATURE: u8 = 0x03;
const SET_ADDRESS: u8 = 0x05;
const GET_DESCRIPTOR: u8 = 0x06;
const GET_CONFIGURATION: u8 = 0x08;
const SET_CONFIGURATION: u8 = 0x09;
const GET_INTERFACE: u8 = 0x0A;
const SET_INTERFACE: u8 = 0x0B;

/// Tipo de descritor: aparelho.
pub const DESCRITOR_DE_APARELHO: u8 = 0x01;
/// Tipo de descritor: configuração.
pub const DESCRITOR_DE_CONFIGURACAO: u8 = 0x02;
/// Tipo de descritor: texto.
pub const DESCRITOR_DE_TEXTO: u8 = 0x03;
/// Tipo de descritor: relatório HID.
pub const DESCRITOR_DE_RELATORIO_HID: u8 = 0x22;

/// O pacote de configuração de 8 bytes de um pedido de controle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setup {
    /// `bmRequestType`: direção, tipo e destinatário.
    pub tipo: u8,
    /// `bRequest`.
    pub pedido: u8,
    /// `wValue`.
    pub valor: u16,
    /// `wIndex`.
    pub indice: u16,
    /// `wLength`: o máximo que o pedido aceita de volta, ou o que vem.
    pub tamanho: u16,
}

impl Setup {
    /// Lê os 8 bytes, com os números em little-endian, como no USB.
    #[must_use]
    pub const fn de(b: [u8; 8]) -> Self {
        Self {
            tipo: b[0],
            pedido: b[1],
            valor: u16::from_le_bytes([b[2], b[3]]),
            indice: u16::from_le_bytes([b[4], b[5]]),
            tamanho: u16::from_le_bytes([b[6], b[7]]),
        }
    }

    /// O pedido é dos padrão (não de classe nem de fabricante).
    #[must_use]
    pub const fn padrao(self) -> bool {
        self.tipo & TIPO == PADRAO
    }
}

/// Os descritores fixos de um aparelho.
#[derive(Debug, Clone, Copy)]
pub struct Descritores {
    /// Descritor de aparelho, 18 bytes.
    pub aparelho: &'static [u8],
    /// Descritor de configuração completo, com interfaces e endpoints.
    pub configuracao: &'static [u8],
    /// Textos, a partir do índice 1. O índice 0 é a lista de idiomas.
    pub textos: &'static [&'static str],
    /// Descritores de relatório HID, pela interface.
    pub relatorios_hid: &'static [(u16, &'static [u8])],
}

impl Descritores {
    /// Monta o descritor de texto do índice pedido, em UTF-16LE. O índice 0
    /// é a lista de idiomas: só inglês dos EUA (0x0409), como é costume.
    #[must_use]
    pub fn texto(&self, indice: u8) -> Option<Vec<u8>> {
        if indice == 0 {
            return Some(vec![4, DESCRITOR_DE_TEXTO, 0x09, 0x04]);
        }
        let texto = self.textos.get(usize::from(indice) - 1)?;
        let mut d = vec![0, DESCRITOR_DE_TEXTO];
        for unidade in texto.encode_utf16() {
            d.extend_from_slice(&unidade.to_le_bytes());
        }
        d[0] = u8::try_from(d.len()).ok()?;
        Some(d)
    }
}

/// O que o aparelho guarda dos pedidos padrão.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EstadoUsb {
    /// Configuração escolhida; 0 é nenhuma.
    pub configuracao: u8,
    /// Alternativa escolhida por interface (até 8 interfaces).
    pub alternativas: [u8; 8],
}

/// Responde a um pedido padrão do endpoint 0. `None` se o pedido não é
/// padrão: é de classe ou de fabricante, e fica com o aparelho.
#[must_use]
pub fn responder_padrao(
    envio: &Envio,
    descritores: &Descritores,
    estado: &mut EstadoUsb,
) -> Option<Resposta> {
    let setup = Setup::de(envio.setup);
    let destinatario = setup.tipo & 0x1F;
    // O descritor de relatório HID vem num GET_DESCRIPTOR padrão dirigido à
    // interface.
    if !setup.padrao() {
        return None;
    }
    let [indice_do_descritor, tipo_do_descritor] = setup.valor.to_le_bytes();
    let resposta = match setup.pedido {
        GET_DESCRIPTOR => {
            let dados = match tipo_do_descritor {
                DESCRITOR_DE_APARELHO => Some(descritores.aparelho.to_vec()),
                DESCRITOR_DE_CONFIGURACAO => Some(descritores.configuracao.to_vec()),
                DESCRITOR_DE_TEXTO => descritores.texto(indice_do_descritor),
                DESCRITOR_DE_RELATORIO_HID if destinatario == 1 => descritores
                    .relatorios_hid
                    .iter()
                    .find(|(interface, _)| *interface == setup.indice)
                    .map(|(_, d)| d.to_vec()),
                _ => None,
            };
            dados.map(|d| com_limite(envio, d, setup.tamanho))
        }
        GET_STATUS => Some(com_limite(envio, vec![0, 0], setup.tamanho)),
        GET_CONFIGURATION => Some(com_limite(envio, vec![estado.configuracao], setup.tamanho)),
        GET_INTERFACE => {
            let alternativa = estado
                .alternativas
                .get(usize::from(setup.indice))
                .copied()
                .unwrap_or(0);
            Some(com_limite(envio, vec![alternativa], setup.tamanho))
        }
        SET_CONFIGURATION => {
            estado.configuracao = indice_do_descritor;
            estado.alternativas = [0; 8];
            Some(Resposta::aceita(envio))
        }
        SET_INTERFACE => {
            if let Some(a) = estado.alternativas.get_mut(usize::from(setup.indice)) {
                *a = indice_do_descritor;
            }
            Some(Resposta::aceita(envio))
        }
        SET_ADDRESS | SET_FEATURE | CLEAR_FEATURE => Some(Resposta::aceita(envio)),
        _ => None,
    };
    Some(resposta.unwrap_or_else(|| Resposta::recusada(envio)))
}

/// Resposta de entrada com os dados cortados no tamanho pedido.
#[must_use]
pub fn com_limite(envio: &Envio, mut dados: Vec<u8>, tamanho: u16) -> Resposta {
    dados.truncate(usize::from(tamanho));
    if envio.direcao == Direcao::Entrada {
        Resposta::com_dados(envio, dados)
    } else {
        Resposta::aceita(envio)
    }
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;

    /// Um envio de controle de entrada com o setup dado.
    pub(crate) fn controle(setup: [u8; 8]) -> Envio {
        Envio {
            sequencia: 1,
            devid: 0x0001_0002,
            direcao: if setup[0] & 0x80 != 0 {
                Direcao::Entrada
            } else {
                Direcao::Saida
            },
            endpoint: 0,
            bandeiras: 0,
            tamanho: u32::from(u16::from_le_bytes([setup[6], setup[7]])),
            quadro_inicial: 0,
            intervalo: 0,
            setup,
            dados: Vec::new(),
            pacotes: None,
        }
    }

    const DESCRITORES: Descritores = Descritores {
        aparelho: &[18, 1, 0, 2, 0, 0, 0, 64, 0, 0, 0, 0, 0, 1, 1, 2, 0, 1],
        configuracao: &[9, 2, 9, 0, 0, 1, 0, 0x80, 50],
        textos: &["Ação"],
        relatorios_hid: &[(3, &[0x05, 0x01])],
    };

    #[test]
    fn le_o_setup_em_little_endian() {
        let s = Setup::de([0x80, 6, 0x00, 0x02, 0x01, 0x00, 0xFF, 0x00]);
        assert_eq!(
            (s.tipo, s.pedido, s.valor, s.indice, s.tamanho),
            (0x80, 6, 0x0200, 1, 255)
        );
        assert!(s.padrao());
        assert!(!Setup::de([0xC1, 1, 0, 0, 0, 0, 8, 0]).padrao());
    }

    #[test]
    fn get_descriptor_corta_no_tamanho_pedido() {
        let mut estado = EstadoUsb::default();
        let r = responder_padrao(
            &controle([0x80, 6, 0, 2, 0, 0, 4, 0]),
            &DESCRITORES,
            &mut estado,
        )
        .unwrap();
        assert_eq!(r.dados, [9, 2, 9, 0]);
        let r = responder_padrao(
            &controle([0x80, 6, 0, 1, 0, 0, 0x40, 0]),
            &DESCRITORES,
            &mut estado,
        )
        .unwrap();
        assert_eq!(r.dados.len(), 18);
    }

    #[test]
    fn textos_em_utf16_e_lista_de_idiomas() {
        assert_eq!(DESCRITORES.texto(0).unwrap(), [4, 3, 9, 4]);
        assert_eq!(
            DESCRITORES.texto(1).unwrap(),
            [10, 3, b'A', 0, b'\xE7', 0, b'\xE3', 0, b'o', 0]
        );
        assert!(DESCRITORES.texto(2).is_none());
    }

    #[test]
    fn relatorio_hid_so_pela_interface_certa() {
        let mut estado = EstadoUsb::default();
        let pedir = |indice: u8, estado: &mut EstadoUsb| {
            responder_padrao(
                &controle([0x81, 6, 0, 0x22, indice, 0, 0xFF, 0]),
                &DESCRITORES,
                estado,
            )
            .unwrap()
        };
        assert_eq!(pedir(3, &mut estado).dados, [0x05, 0x01]);
        assert_eq!(pedir(2, &mut estado).situacao, ds_usbip::urb::RECUSADA);
    }

    #[test]
    fn configuracao_e_alternativas_ficam_guardadas() {
        let mut estado = EstadoUsb::default();
        let r = responder_padrao(
            &controle([0, 9, 1, 0, 0, 0, 0, 0]),
            &DESCRITORES,
            &mut estado,
        );
        assert_eq!(r.unwrap().situacao, 0);
        assert_eq!(estado.configuracao, 1);
        let _ = responder_padrao(
            &controle([1, 0x0B, 1, 0, 2, 0, 0, 0]),
            &DESCRITORES,
            &mut estado,
        );
        assert_eq!(estado.alternativas[2], 1);
        let r = responder_padrao(
            &controle([0x81, 0x0A, 0, 0, 2, 0, 1, 0]),
            &DESCRITORES,
            &mut estado,
        );
        assert_eq!(r.unwrap().dados, [1]);
    }

    #[test]
    fn pedidos_de_classe_ficam_com_o_aparelho_e_desconhecidos_sao_recusados() {
        let mut estado = EstadoUsb::default();
        assert!(
            responder_padrao(
                &controle([0xA1, 1, 0, 1, 0, 0, 8, 0]),
                &DESCRITORES,
                &mut estado
            )
            .is_none()
        );
        let r = responder_padrao(
            &controle([0x80, 0x33, 0, 0, 0, 0, 0, 0]),
            &DESCRITORES,
            &mut estado,
        );
        assert_eq!(r.unwrap().situacao, ds_usbip::urb::RECUSADA);
        let r = responder_padrao(
            &controle([0x80, 6, 0, 6, 0, 0, 10, 0]),
            &DESCRITORES,
            &mut estado,
        );
        assert_eq!(r.unwrap().situacao, ds_usbip::urb::RECUSADA);
    }
}
