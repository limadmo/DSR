//! Os monitores do Windows, o HDR e a saída de som (cartão DIE-229).
//!
//! Este crate faz três coisas, e só elas:
//!
//! - **ler** como tudo está agora: [`telas`], [`som::saidas`] e
//!   [`som::Padrao::de_agora`];
//! - **trocar**: [`ligar`] escolhe em quais monitores há imagem, [`mudar_o_modo`]
//!   a resolução, [`mudar_o_hdr`] o HDR e [`som::tornar_padrao`] a saída de som;
//! - **voltar**: um [`Retrato`] guarda tudo como estava e devolve igual. Ele
//!   vira texto e volta do texto, para outro processo poder desfazer a troca se
//!   o aplicativo cair no meio.
//!
//! Aqui não há regra do aplicativo (cenas, gesto, contagem): isso fica no
//! `ds-app`. E é aqui, separado, que mora o `unsafe`: o resto do projeto o
//! proíbe, e estas funções do Windows não têm versão segura. Ele fica em dois
//! arquivos, `ccd.rs` (monitores) e `som.rs`, e o que sai do crate é seguro.
//!
//! # O que é documentado e o que não é
//!
//! Imagem, resolução e HDR usam as funções documentadas da Microsoft
//! (`QueryDisplayConfig`, `SetDisplayConfig`, `DisplayConfigSetDeviceInfo` e
//! `ChangeDisplaySettingsEx`). Trocar a saída de som padrão **não** tem função
//! documentada: ver [`som`].
#![cfg(windows)]

mod ccd;
mod edid;
mod erro;
mod retrato;
pub mod som;
mod telas;

pub use erro::Erro;
pub use retrato::{Retrato, Volta};
pub use telas::{Ligacao, Modo, Tela, conferir, firmar, ligar, mudar_o_hdr, mudar_o_modo, telas};
