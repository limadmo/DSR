//! Windows.

use eframe::wgpu::Backends;

/// APIs de vídeo que bastam neste sistema: só o DirectX 12.
///
/// Medido com uma NVIDIA e uma AMD no mesmo computador, aplicativo parado na
/// bandeja (issue 47): com o padrão do eframe, que abre também o Vulkan e o
/// OpenGL, 41 threads, 254 acordadas por segundo e 270 MB em uso; só com o
/// DirectX 12, 28 threads, 152 acordadas e 200 MB.
pub const APIS_DE_VIDEO: Option<Backends> = Some(Backends::DX12);
