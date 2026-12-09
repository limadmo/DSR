//! Protocolo do controle DualSense.
//!
//! Este crate só transforma bytes: lê os relatórios que o controle envia e
//! monta os que ele recebe. Não fala com o aparelho, não aloca memória e não
//! depende de sistema operacional. Quem fala com o aparelho é cada casca: o
//! driver de kernel no Windows e os programas em modo usuário no Linux e no
//! macOS.
//!
//! Os deslocamentos e constantes foram conferidos contra o driver
//! `hid-playstation` do Linux e o projeto `dualsensectl`. Nenhum código
//! deles foi copiado.

#![no_std]

pub mod calibracao;
pub mod crc;
pub mod entrada;
pub mod gatilho;
pub mod haptica;
pub mod saida;
pub mod versao;

/// Identificador de fabricante da Sony no USB e no Bluetooth.
pub const ID_FABRICANTE: u16 = 0x054C;
/// Identificador de produto do DualSense.
pub const ID_PRODUTO_DUALSENSE: u16 = 0x0CE6;
/// Identificador de produto do DualSense Edge.
pub const ID_PRODUTO_DUALSENSE_EDGE: u16 = 0x0DF2;

/// Por onde o controle está ligado. Muda o formato dos relatórios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transporte {
    /// Cabo USB.
    Usb,
    /// Bluetooth. Os relatórios levam CRC32 no fim.
    Bluetooth,
}
