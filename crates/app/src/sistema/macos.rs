//! macOS.
//!
//! O que é só do macOS está em [`inicio`] (o LaunchAgent e a pasta em
//! `Library`). O som do PC e o controle virtual vêm de
//! [`super::linux_e_macos`], igual ao Linux.
//!
//! O aplicativo compila e roda neste sistema (issue 54). Nele o sistema já
//! entrega o DualSense aos jogos por conta própria, e por isso o `ds-hid`
//! abre o controle sem tomá-lo dos outros programas.
//!
//! # O que falta neste sistema
//!
//! Ainda são só substitutos, que dizem "só existe no Windows" (issue 8):
//!
//! - o som do PC no alto-falante do controle;
//! - o medidor de voz do microfone do controle;
//! - o controle virtual para os jogos;
//! - trocar os monitores, o HDR e a saída de som pelo controle.

use eframe::wgpu::Backends;

pub use super::linux_e_macos::{controle_virtual, monitores, som_do_pc};

/// APIs de vídeo que bastam neste sistema: o padrão do eframe.
///
/// Ainda não há medição neste sistema que justifique outra escolha
/// (issue 50).
pub const APIS_DE_VIDEO: Option<Backends> = None;

/// O som do PC ainda não vai ao controle neste sistema (issue 8).
pub const TEM_SOM_DO_PC: bool = false;

/// O medidor de voz ainda não existe neste sistema (issue 8).
pub const TEM_MEDIDOR_DE_VOZ: bool = false;

/// Trocar os monitores pelo controle ainda não existe neste sistema.
pub const TEM_MONITORES: bool = false;

/// O residente não tem janela: no macOS ele fica como acessório, só com o
/// ícone na barra de menus, sem ícone no Dock e sem entrar na troca de
/// aplicativos. A janela, que é outro processo, aparece no Dock enquanto
/// estiver aberta.
///
/// Conferido num MacBook com Apple Silicon e macOS 26 (issue 54): o sistema
/// registra o residente como aplicativo sem Dock, o ícone aparece na barra
/// de menus e some ao sair, e a janela entra na frente como outro
/// aplicativo.
pub fn preparar_o_laco_do_residente<T: 'static>(laco: &mut winit::event_loop::EventLoopBuilder<T>) {
    use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};

    laco.with_activation_policy(ActivationPolicy::Accessory);
}

/// Começar junto com o sistema, no macOS: um LaunchAgent em
/// `~/Library/LaunchAgents`.
pub mod inicio {
    use std::path::PathBuf;

    use super::super::linux_e_macos::arquivo;
    use super::super::linux_e_macos::caminho_do_ambiente;

    pub use arquivo::{Lugar, desligar, ligado, ligar};

    /// Pasta onde o aplicativo guarda o que é dele.
    pub fn pasta_de_configuracao() -> Option<PathBuf> {
        caminho_do_ambiente("HOME").map(|casa| casa.join("Library/Application Support/DSR"))
    }

    /// Onde fica a entrada no sistema.
    pub fn lugar() -> Option<Lugar> {
        caminho_do_ambiente("HOME").map(|casa| arquivo::Lugar {
            arquivo: casa.join("Library/LaunchAgents/dsr.plist"),
            formato: arquivo::Formato::Plist,
        })
    }

    /// O aplicativo nunca foi instalado com o nome antigo neste sistema
    /// (issue 48): não há o que trazer.
    pub fn nome_antigo() -> Option<(&'static str, Lugar)> {
        None
    }
}

/// Aqui a janela sem moldura não ganha contorno do sistema.
pub const fn tirar_a_sombra(_janela: &winit::window::Window) {}
