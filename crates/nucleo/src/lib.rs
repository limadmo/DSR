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
// Este crate vai dentro de um driver de kernel, onde um pânico derruba o
// sistema. Fora dos testes, nenhum caminho de pânico que o clippy saiba
// apontar pode entrar: índice que pode sair do buffer, conta que pode
// estourar, `unwrap`, `expect` e os pânicos explícitos.
#![cfg_attr(
    not(test),
    deny(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable,
        clippy::todo,
        clippy::unimplemented
    )
)]

/// Lê um `i16` em little-endian num deslocamento fixo de um array de tamanho
/// fixo.
///
/// Com o array e o deslocamento constantes, quem confere o limite é o
/// compilador: um deslocamento fora do array não compila, e não sobra caminho
/// de pânico para a execução.
macro_rules! i16_em {
    ($dados:expr, $inicio:literal) => {
        i16::from_le_bytes([$dados[$inicio], $dados[$inicio + 1]])
    };
}

pub mod calibracao;
pub mod crc;
pub mod entrada;
pub mod gatilho;
pub mod haptica;
pub mod microfone;
pub mod saida;
pub mod som;
pub mod toque;
pub mod versao;

/// Identificador de fabricante da Sony no USB e no Bluetooth.
pub const ID_FABRICANTE: u16 = 0x054C;
/// Identificador de produto do DualSense.
pub const ID_PRODUTO_DUALSENSE: u16 = 0x0CE6;
/// Identificador de produto do DualSense Edge.
pub const ID_PRODUTO_DUALSENSE_EDGE: u16 = 0x0DF2;
/// Número de série do DualSense virtual do DSR. É por ele que a procura do
/// controle reconhece o virtual e o deixa de fora.
pub const NUMERO_DE_SERIE_DO_VIRTUAL: &str = "PS5R0001";

/// Por onde o controle está ligado. Muda o formato dos relatórios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transporte {
    /// Cabo USB.
    Usb,
    /// Bluetooth. Os relatórios levam CRC32 no fim.
    Bluetooth,
}
