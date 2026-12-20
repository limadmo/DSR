//! Linux, e qualquer sistema que não seja o Windows nem o macOS.

use eframe::wgpu::Backends;

/// APIs de vídeo que bastam neste sistema: o padrão do eframe.
///
/// Ainda não há medição neste sistema que justifique outra escolha
/// (issue 50).
pub const APIS_DE_VIDEO: Option<Backends> = None;
