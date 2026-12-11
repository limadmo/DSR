//! Controles USB virtuais, servidos por USB/IP ([`ds_usbip`]).
//!
//! No Windows, o usbip-win2 cria no sistema o aparelho que o servidor
//! descreve, e o Windows carrega os próprios drivers: o `xusb22` para o
//! Xbox 360 com fio (os jogos o leem pela XInput) e o HID e o áudio USB para
//! o DualSense de cabo. Nenhum driver nosso (issues 2, 15 e 33).
//!
//! Cada controle virtual tem dois lados:
//!
//! - o aparelho ([`ds_usbip::servidor::AparelhoVirtual`]), que o servidor
//!   usa para responder às transferências;
//! - o painel, que o aplicativo usa para publicar o estado do controle real
//!   e ler o que os jogos mandaram (vibração, luz).

pub mod dualsense;
pub mod usb;
pub mod xbox360;
