//! Como a janela fala com a placa de vídeo.
//!
//! O eframe, por padrão, abre todas as APIs de vídeo que o sistema tem para
//! escolher entre elas, e cada uma carrega o driver de cada placa do
//! computador, com as threads dele. Cada sistema diz quais bastam
//! ([`sistema::APIS_DE_VIDEO`]), e a janela tenta primeiro só com essas
//! (issue 47).
//!
//! Há computador em que a escolha do sistema não serve: sem placa que a
//! entenda, ou não há como desenhar, ou sobra o desenho por software, que
//! funciona e gasta o processador. Nos dois casos a janela é aberta de novo
//! com o padrão do eframe, que pode achar a placa por outra API
//! ([`tentativas`], [`Tentativa::conferir`], [`vale_outra`]).
//!
//! Quem escolhe a API pela variável `WGPU_BACKEND` fica com a sua escolha, em
//! tentativa única.

use std::fmt;

use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup};
use eframe::wgpu::{Backends, DeviceType, Dx12SwapchainKind};

use crate::sistema;

/// Uma forma de abrir a janela.
pub struct Tentativa {
    /// O que passar ao eframe.
    pub configuracao: WgpuConfiguration,
    /// Há outra forma depois desta.
    tem_outra: bool,
}

impl Tentativa {
    /// Confere a placa que o eframe achou, antes de montar o aplicativo.
    ///
    /// # Errors
    ///
    /// Só há desenho por software e ainda há outra forma de abrir a janela.
    pub fn conferir(&self, cc: &eframe::CreationContext<'_>) -> Result<(), SoPorSoftware> {
        let tipo = cc
            .wgpu_render_state
            .as_ref()
            .map(|video| video.adapter.get_info().device_type);
        if self.tem_outra && tipo == Some(DeviceType::Cpu) {
            Err(SoPorSoftware)
        } else {
            Ok(())
        }
    }
}

/// As APIs de vídeo escolhidas para o sistema só acharam desenho por
/// software.
#[derive(Debug)]
pub struct SoPorSoftware;

impl fmt::Display for SoPorSoftware {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(crate::idioma::t().erro_so_software)
    }
}

impl std::error::Error for SoPorSoftware {}

/// As formas de abrir a janela, na ordem em que tentar: a escolha do
/// sistema, quando ela vale, e o padrão do eframe.
pub fn tentativas() -> Vec<Tentativa> {
    let padrao = WgpuConfiguration::default();
    let mut do_sistema = padrao.clone();
    let apis = match &mut do_sistema.wgpu_setup {
        WgpuSetup::CreateNew(novo) => {
            let todas = novo.instance_descriptor.backends;
            let apis = apis_do_sistema(Backends::from_env(), sistema::APIS_DE_VIDEO, todas);
            if let Some(apis) = apis {
                novo.instance_descriptor.backends = apis;
            }
            apis
        }
        WgpuSetup::Existing(_) => None,
    };
    let ultima = Tentativa {
        configuracao: padrao,
        tem_outra: false,
    };
    if apis.is_none() {
        return vec![ultima];
    }
    let primeira = Tentativa {
        configuracao: do_sistema,
        tem_outra: true,
    };
    vec![primeira, ultima]
}

/// Como [`tentativas`], para uma janela com partes transparentes. No Windows
/// o DirectX 12 só faz transparência por um caminho próprio, que não é o de
/// sempre.
pub fn tentativas_transparentes() -> Vec<Tentativa> {
    let mut todas = tentativas();
    for tentativa in &mut todas {
        if let WgpuSetup::CreateNew(novo) = &mut tentativa.configuracao.wgpu_setup {
            novo.instance_descriptor
                .backend_options
                .dx12
                .presentation_system = Dx12SwapchainKind::DxgiFromVisual;
        }
    }
    todas
}

/// As APIs da primeira tentativa, se a escolha do sistema valer: a pessoa
/// não escolheu pela variável de ambiente, e o sistema pede menos que o
/// `padrao` do eframe.
fn apis_do_sistema(
    do_ambiente: Option<Backends>,
    do_sistema: Option<Backends>,
    padrao: Backends,
) -> Option<Backends> {
    if do_ambiente.is_some() {
        return None;
    }
    do_sistema.filter(|apis| *apis != padrao && !apis.is_empty())
}

/// A janela não abriu direito nesta tentativa e vale tentar a próxima: a
/// placa não atendeu pelas APIs escolhidas, ou só atendeu por software.
pub fn vale_outra(tentativa: &Tentativa, resultado: &eframe::Result) -> bool {
    tentativa.tem_outra
        && match resultado {
            Err(eframe::Error::Wgpu(_)) => true,
            Err(eframe::Error::AppCreation(erro)) => erro.is::<SoPorSoftware>(),
            _ => false,
        }
}

#[cfg(test)]
mod testes {
    use super::*;

    const PADRAO: Backends = Backends::PRIMARY.union(Backends::GL);

    #[test]
    fn a_escolha_do_sistema_vale_quando_pede_menos_que_o_padrao() {
        assert_eq!(
            apis_do_sistema(None, Some(Backends::DX12), PADRAO),
            Some(Backends::DX12)
        );
        // Sistema sem escolha, ou com a mesma do padrão: tentativa única.
        assert_eq!(apis_do_sistema(None, None, PADRAO), None);
        assert_eq!(apis_do_sistema(None, Some(PADRAO), PADRAO), None);
        assert_eq!(apis_do_sistema(None, Some(Backends::empty()), PADRAO), None);
    }

    #[test]
    fn quem_escolhe_pela_variavel_fica_com_a_sua_escolha() {
        assert_eq!(
            apis_do_sistema(Some(Backends::VULKAN), Some(Backends::DX12), PADRAO),
            None
        );
    }

    #[test]
    fn so_o_problema_de_video_leva_a_outra_tentativa() {
        let com_outra = Tentativa {
            configuracao: WgpuConfiguration::default(),
            tem_outra: true,
        };
        let software: eframe::Result = Err(eframe::Error::AppCreation(Box::new(SoPorSoftware)));
        let sem_placa: eframe::Result = Err(eframe::Error::Wgpu(
            eframe::egui_wgpu::WgpuError::NoSurfaceFormatsAvailable,
        ));
        let outro_erro: eframe::Result = Err(eframe::Error::AppCreation(Box::new(
            std::io::Error::other("sem thread"),
        )));
        assert!(vale_outra(&com_outra, &software));
        assert!(vale_outra(&com_outra, &sem_placa));
        assert!(!vale_outra(&com_outra, &outro_erro));
        assert!(!vale_outra(&com_outra, &Ok(())));

        // Na última tentativa não há para onde ir.
        let ultima = Tentativa {
            configuracao: WgpuConfiguration::default(),
            tem_outra: false,
        };
        assert!(!vale_outra(&ultima, &software));
        assert!(!vale_outra(&ultima, &sem_placa));
    }

    #[test]
    fn as_tentativas_terminam_sempre_no_padrao_do_eframe() {
        let tentativas = tentativas();
        let ultima = tentativas.last().expect("ao menos uma tentativa");
        assert!(!ultima.tem_outra);
        assert!(tentativas.len() <= 2);
        for tentativa in &tentativas[..tentativas.len() - 1] {
            assert!(tentativa.tem_outra);
        }
    }
}
