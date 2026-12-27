//! O que muda de um sistema para outro (issue 50).
//!
//! O código do aplicativo é um só para Windows, Linux e macOS. O que cada
//! sistema faz do seu jeito mora aqui, num lugar por sistema, e os três
//! oferecem as mesmas coisas com os mesmos nomes. O resto do aplicativo usa
//! `sistema::…` sem saber em qual está, e levar o aplicativo a outro sistema
//! é preencher o lugar dele.
//!
//! Aqui não entra regra do aplicativo: só a resposta de cada sistema. O que
//! fazer com a resposta fica no código comum.
//!
//! O que passa por aqui:
//!
//! - [`APIS_DE_VIDEO`]: as APIs de vídeo que bastam (usadas em
//!   [`crate::video`]).
//! - [`inicio`]: onde fica a entrada de começar com o sistema e a pasta de
//!   configuração (usado em [`crate::inicio`]).
//! - [`som_do_pc`]: captura do som do PC, compressão e o medidor de voz
//!   (usado em [`crate::som_do_pc`]).
//! - [`controle_virtual`]: o controle virtual para os jogos (usado em
//!   [`crate::controle_virtual`]).
//! - [`monitores`]: ler e trocar os monitores, o HDR e a saída de som (usado
//!   em [`crate::monitores`]).
//! - [`TEM_SOM_DO_PC`], [`TEM_MEDIDOR_DE_VOZ`] e [`TEM_MONITORES`]: se a
//!   interface mostra esses recursos.
//! - [`preparar_o_laco_do_residente`]: o que o laço de eventos do processo
//!   sem janela precisa em cada sistema (usado em [`crate::residente`]).
//! - [`tirar_a_sombra`]: a janela do aviso sem o contorno que o sistema põe
//!   (usado em [`crate::interface::aviso`]).
//!
//! Os arquivos:
//!
//! - `windows/`: um arquivo por assunto.
//! - `linux.rs` e `macos.rs`: o que é só de cada um.
//! - `linux_e_macos.rs`: o que os dois fazem do mesmo jeito (a entrada de
//!   começar com o sistema num arquivo, e os substitutos do som do PC, do
//!   controle virtual e dos monitores). No Windows ele entra só nos testes, para o compilador
//!   daqui conferir os tipos.

#[cfg(not(any(windows, target_os = "macos")))]
mod linux;
#[cfg(any(not(windows), test))]
#[cfg_attr(all(windows, test), allow(dead_code))]
mod linux_e_macos;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(not(any(windows, target_os = "macos")))]
use linux as deste;
#[cfg(target_os = "macos")]
use macos as deste;
#[cfg(windows)]
use windows as deste;

pub use deste::{
    APIS_DE_VIDEO, TEM_MEDIDOR_DE_VOZ, TEM_MONITORES, TEM_SOM_DO_PC, controle_virtual, inicio,
    monitores, preparar_o_laco_do_residente, som_do_pc, tirar_a_sombra,
};

/// O que os testes de mais de um sistema usam.
#[cfg(test)]
pub(crate) mod testes {
    use std::fs;
    use std::path::PathBuf;

    /// Pasta temporária só deste teste, apagada no fim.
    pub(crate) struct Pasta(pub(crate) PathBuf);

    impl Pasta {
        pub(crate) fn nova(nome: &str) -> Self {
            let pasta =
                std::env::temp_dir().join(format!("dsr-teste-{nome}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&pasta);
            fs::create_dir_all(&pasta).expect("pasta temporária");
            Self(pasta)
        }
    }

    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
