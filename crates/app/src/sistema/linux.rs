//! Linux, e qualquer sistema que não seja o Windows nem o macOS.
//!
//! O que é só do Linux está em [`inicio`] (as pastas do padrão XDG). O som do
//! PC e o controle virtual vêm de [`super::linux_e_macos`], igual ao macOS.
//!
//! # O que falta neste sistema
//!
//! Ainda são só substitutos, que dizem "só existe no Windows" (issue 7):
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

/// O som do PC ainda não vai ao controle neste sistema (issue 7).
pub const TEM_SOM_DO_PC: bool = false;

/// O medidor de voz ainda não existe neste sistema (issue 7).
pub const TEM_MEDIDOR_DE_VOZ: bool = false;

/// Trocar os monitores pelo controle ainda não existe neste sistema.
pub const TEM_MONITORES: bool = false;

/// O laço de eventos do residente, que não tem janela, não precisa de nada
/// de especial neste sistema: o ícone da bandeja roda numa thread própria.
pub fn preparar_o_laco_do_residente<T: 'static>(
    _laco: &mut winit::event_loop::EventLoopBuilder<T>,
) {
}

/// Começar junto com o sistema, no Linux: o arquivo `dsr.desktop` em
/// `~/.config/autostart` (padrão XDG, que GNOME, KDE e os outros seguem).
pub mod inicio {
    use std::path::PathBuf;

    use super::super::linux_e_macos::arquivo;
    use super::super::linux_e_macos::caminho_do_ambiente;

    pub use arquivo::{Lugar, desligar, ligado, ligar};

    /// Pasta onde o aplicativo guarda o que é dele.
    pub fn pasta_de_configuracao() -> Option<PathBuf> {
        caminho_de_configuracao_xdg().map(|p| p.join("dsr"))
    }

    /// `$XDG_CONFIG_HOME`, ou `~/.config` sem ela.
    fn caminho_de_configuracao_xdg() -> Option<PathBuf> {
        caminho_do_ambiente("XDG_CONFIG_HOME")
            .or_else(|| caminho_do_ambiente("HOME").map(|casa| casa.join(".config")))
    }

    /// Onde fica a entrada no sistema.
    pub fn lugar() -> Option<Lugar> {
        caminho_de_configuracao_xdg().map(|pasta| arquivo::Lugar {
            arquivo: pasta.join("autostart/dsr.desktop"),
            formato: arquivo::Formato::Desktop,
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
