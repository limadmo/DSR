//! O DualSense pelo HID do sistema, em modo usuário.
//!
//! Este crate acha o controle, abre, prepara (no Bluetooth, tira do modo
//! reduzido e libera a barra de luz), lê o estado e envia pedidos. Os bytes
//! são todos montados e lidos por [`ds_nucleo`]; aqui fica só a conversa com
//! o sistema.
//!
//! Não imprime nada e não encerra o programa: todo problema volta como
//! [`Erro`], para quem chama decidir. É a camada que o aplicativo usa hoje e
//! que, no Windows, pode trocar de lado quando houver driver.

mod controle;

pub use controle::*;
