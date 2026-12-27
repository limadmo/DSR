//! Windows.
//!
//! Um arquivo por assunto: [`inicio`] (a chave `Run` do registro),
//! [`som_do_pc`] (captura com o cpal e compressão com o Opus),
//! [`controle_virtual`] (usbip-win2 e HidHide) e [`monitores`] (imagem, HDR e
//! saída de som, pelo `ds-monitores`).
//!
//! # O que falta neste sistema
//!
//! Nada: o Windows é o sistema de referência, e todos os recursos do
//! aplicativo existem aqui.

use eframe::wgpu::Backends;

pub mod controle_virtual;
pub mod inicio;
pub mod monitores;
pub mod som_do_pc;

/// APIs de vídeo que bastam neste sistema: só o DirectX 12.
///
/// Medido com uma NVIDIA e uma AMD no mesmo computador, aplicativo parado na
/// bandeja (issue 47): com o padrão do eframe, que abre também o Vulkan e o
/// OpenGL, 41 threads, 254 acordadas por segundo e 270 MB em uso; só com o
/// DirectX 12, 28 threads, 152 acordadas e 200 MB.
pub const APIS_DE_VIDEO: Option<Backends> = Some(Backends::DX12);

/// O som do PC vai ao alto-falante do controle.
pub const TEM_SOM_DO_PC: bool = true;

/// O medidor de voz do microfone do controle existe.
pub const TEM_MEDIDOR_DE_VOZ: bool = true;

/// O controle leva a imagem, o som e o HDR de um monitor para outro.
pub const TEM_MONITORES: bool = true;

/// O laço de eventos do residente, que não tem janela, não precisa de nada
/// de especial neste sistema.
pub fn preparar_o_laco_do_residente<T: 'static>(
    _laco: &mut winit::event_loop::EventLoopBuilder<T>,
) {
}

/// Tira a sombra da janela sem moldura. Com ela, o Windows desenha uma linha
/// no alto da janela, à vista onde a janela é transparente.
pub fn tirar_a_sombra(janela: &winit::window::Window) {
    use winit::platform::windows::WindowExtWindows as _;
    janela.set_undecorated_shadow(false);
}
