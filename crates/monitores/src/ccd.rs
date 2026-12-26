//! As funções de vídeo do Windows, com assinatura segura. Só este arquivo e
//! `som.rs` têm `unsafe`. Aqui não há decisão nenhuma: cada função pergunta ou
//! pede uma coisa ao Windows e devolve o que ele disse.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_ADAPTER_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
    DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE, DISPLAYCONFIG_DEVICE_INFO_TYPE,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo,
    DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes, QUERY_DISPLAY_CONFIG_FLAGS,
    QueryDisplayConfig, SET_DISPLAY_CONFIG_FLAGS, SetDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LUID};
use windows::Win32::Graphics::Gdi::{
    CDS_TEST, CDS_TYPE, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
    DISPLAYCONFIG_PATH_MODE_IDX_INVALID, DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH,
    ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_FLAGS, ENUM_DISPLAY_SETTINGS_MODE,
    EnumDisplaySettingsExW,
};
use windows_core::PCWSTR;

use crate::erro::Erro;
use crate::telas::Modo;

pub(crate) type Caminho = DISPLAYCONFIG_PATH_INFO;
pub(crate) type ModoCru = DISPLAYCONFIG_MODE_INFO;

/// Quantas vezes insistir quando um monitor entra ou sai entre a pergunta do
/// tamanho e a leitura.
const TENTATIVAS: u32 = 5;
/// Pedidos que o Windows 11 (24H2) ganhou para separar o HDR das outras cores
/// avançadas. O crate `windows` ainda não os tem; os valores e as estruturas
/// são os do `wingdi.h` do SDK 26100.
const LER_AS_CORES_2: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(15);
const MUDAR_O_HDR: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(16);
/// `highDynamicRangeSupported` e `highDynamicRangeUserEnabled`.
const HDR_EXISTE: u32 = 1 << 4;
const HDR_LIGADO: u32 = 1 << 5;
/// `advancedColorSupported` e `advancedColorEnabled`, do pedido antigo.
const COR_AVANCADA_EXISTE: u32 = 1;
const COR_AVANCADA_LIGADA: u32 = 1 << 1;

/// `DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO_2`.
#[repr(C)]
#[derive(Default)]
struct Cores2 {
    cabeca: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    valor: u32,
    codificacao: u32,
    bits: u32,
    modo: u32,
}

/// `DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO`.
#[repr(C)]
#[derive(Default)]
struct Cores {
    cabeca: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    valor: u32,
    codificacao: u32,
    bits: u32,
}

/// `DISPLAYCONFIG_SET_HDR_STATE` e `DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE`,
/// que têm o mesmo formato: o bit 0 liga.
#[repr(C)]
struct Liga {
    cabeca: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    valor: u32,
}

/// Uma placa de vídeo, pelo número que o Windows deu a ela nesta sessão. Muda
/// quando o computador reinicia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placa(pub u64);

impl Placa {
    pub(crate) const fn de(luid: LUID) -> Self {
        Self(((luid.HighPart.cast_unsigned() as u64) << 32) | luid.LowPart as u64)
    }

    pub(crate) const fn luid(self) -> LUID {
        LUID {
            LowPart: self.0 as u32,
            HighPart: ((self.0 >> 32) as u32).cast_signed(),
        }
    }
}

/// O texto até o primeiro zero.
fn texto(utf16: &[u16]) -> String {
    let fim = utf16.iter().position(|c| *c == 0).unwrap_or(utf16.len());
    String::from_utf16_lossy(&utf16[..fim])
}

/// O texto como o Windows quer: UTF-16 com um zero no fim.
pub(crate) fn utf16(texto: &str) -> Vec<u16> {
    texto.encode_utf16().chain([0]).collect()
}

/// Os caminhos (de uma área da placa a um monitor) e os modos deles.
pub(crate) fn consultar(
    opcoes: QUERY_DISPLAY_CONFIG_FLAGS,
) -> Result<(Vec<Caminho>, Vec<ModoCru>), Erro> {
    for _ in 0..TENTATIVAS {
        let (mut quantos_caminhos, mut quantos_modos) = (0, 0);
        // SAFETY: os dois ponteiros são de variáveis vivas desta função.
        let codigo = unsafe {
            GetDisplayConfigBufferSizes(opcoes, &raw mut quantos_caminhos, &raw mut quantos_modos)
        };
        if codigo != ERROR_SUCCESS {
            return Err(Erro::Recusou(codigo.0.cast_signed()));
        }
        let mut caminhos = vec![Caminho::default(); quantos_caminhos as usize];
        let mut modos = vec![ModoCru::default(); quantos_modos as usize];
        // SAFETY: as duas listas têm o tamanho que os contadores dizem, e o
        // Windows escreve no máximo isso; ele devolve nos contadores quanto
        // escreveu.
        let codigo = unsafe {
            QueryDisplayConfig(
                opcoes,
                &raw mut quantos_caminhos,
                caminhos.as_mut_ptr(),
                &raw mut quantos_modos,
                modos.as_mut_ptr(),
                None,
            )
        };
        if codigo == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        if codigo != ERROR_SUCCESS {
            return Err(Erro::Recusou(codigo.0.cast_signed()));
        }
        caminhos.truncate(quantos_caminhos as usize);
        modos.truncate(quantos_modos as usize);
        return Ok((caminhos, modos));
    }
    Err(Erro::Recusou(ERROR_INSUFFICIENT_BUFFER.0.cast_signed()))
}

/// Pede uma configuração ao Windows, ou só a confere, conforme as `opcoes`.
/// Sem `caminhos`, as opções dizem tudo.
pub(crate) fn configurar(
    caminhos: &[Caminho],
    modos: &[ModoCru],
    opcoes: SET_DISPLAY_CONFIG_FLAGS,
) -> Result<(), Erro> {
    let caminhos = (!caminhos.is_empty()).then_some(caminhos);
    let modos = (!modos.is_empty()).then_some(modos);
    // SAFETY: as listas são fatias vivas durante a chamada, e o Windows só lê.
    // Um caminho aponta para o modo por um número, e o Windows recusa os que
    // não existem.
    let codigo = unsafe { SetDisplayConfig(caminhos, modos, opcoes) };
    if codigo == 0 {
        Ok(())
    } else {
        Err(Erro::Recusou(codigo))
    }
}

/// Faz um pedido de informação: preenche `pacote`, que começa com a cabeça.
///
/// # Safety
///
/// `T` é uma estrutura `repr(C)` do Windows cuja primeira parte é
/// `DISPLAYCONFIG_DEVICE_INFO_HEADER`, do formato que o `pedido` espera, e em
/// que qualquer valor de bytes vale.
unsafe fn perguntar<T>(
    pacote: &mut T,
    pedido: DISPLAYCONFIG_DEVICE_INFO_TYPE,
    placa: Placa,
    numero: u32,
) -> Result<(), Erro> {
    let cabeca = std::ptr::from_mut(pacote).cast::<DISPLAYCONFIG_DEVICE_INFO_HEADER>();
    // SAFETY: quem chama garante que `T` começa com a cabeça, e o tamanho dito
    // nela é o de `T` inteiro: o Windows não escreve além dele.
    let codigo = unsafe {
        cabeca.write(DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: pedido,
            size: size_of::<T>() as u32,
            adapterId: placa.luid(),
            id: numero,
        });
        DisplayConfigGetDeviceInfo(cabeca)
    };
    if codigo == 0 {
        Ok(())
    } else {
        Err(Erro::Recusou(codigo))
    }
}

/// O nome que o monitor diz ter e o caminho dele no sistema, que o identifica.
pub(crate) fn nome_do_monitor(placa: Placa, numero: u32) -> Result<(String, String), Erro> {
    let mut pacote = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
    // SAFETY: a estrutura é a deste pedido, e só tem números.
    unsafe {
        perguntar(
            &mut pacote,
            DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            placa,
            numero,
        )?;
    }
    Ok((
        texto(&pacote.monitorFriendlyDeviceName),
        texto(&pacote.monitorDevicePath),
    ))
}

/// O nome da área da placa (`\\.\DISPLAY1`), para as funções antigas.
pub(crate) fn nome_da_area(placa: Placa, numero: u32) -> Result<String, Erro> {
    let mut pacote = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
    // SAFETY: a estrutura é a deste pedido, e só tem números.
    unsafe {
        perguntar(
            &mut pacote,
            DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            placa,
            numero,
        )?;
    }
    Ok(texto(&pacote.viewGdiDeviceName))
}

/// O caminho da placa no sistema, que não muda quando o computador reinicia.
pub(crate) fn nome_da_placa(placa: Placa) -> Result<String, Erro> {
    let mut pacote = DISPLAYCONFIG_ADAPTER_NAME::default();
    // SAFETY: a estrutura é a deste pedido, e só tem números.
    unsafe {
        perguntar(
            &mut pacote,
            DISPLAYCONFIG_DEVICE_INFO_GET_ADAPTER_NAME,
            placa,
            0,
        )?;
    }
    Ok(texto(&pacote.adapterDevicePath))
}

/// O HDR de um monitor com imagem: ligado ou não. `None` se ele não tem HDR.
pub(crate) fn hdr(placa: Placa, numero: u32) -> Option<bool> {
    let mut novo = Cores2::default();
    // SAFETY: a estrutura é a deste pedido no SDK, e só tem números.
    if unsafe { perguntar(&mut novo, LER_AS_CORES_2, placa, numero) }.is_ok() {
        return (novo.valor & HDR_EXISTE != 0).then_some(novo.valor & HDR_LIGADO != 0);
    }
    // Antes do 24H2 só há o pedido antigo, em que cor avançada quer dizer HDR.
    let mut antigo = Cores::default();
    // SAFETY: a estrutura é a deste pedido, e só tem números.
    unsafe {
        perguntar(
            &mut antigo,
            DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
            placa,
            numero,
        )
    }
    .ok()?;
    (antigo.valor & COR_AVANCADA_EXISTE != 0).then_some(antigo.valor & COR_AVANCADA_LIGADA != 0)
}

/// Liga ou desliga o HDR de um monitor com imagem.
pub(crate) fn mudar_o_hdr(placa: Placa, numero: u32, ligado: bool) -> Result<(), Erro> {
    let pedir = |pedido| {
        let pacote = Liga {
            cabeca: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: pedido,
                size: size_of::<Liga>() as u32,
                adapterId: placa.luid(),
                id: numero,
            },
            valor: u32::from(ligado),
        };
        // SAFETY: o pacote começa com a cabeça, diz o tamanho dele inteiro e
        // fica vivo durante a chamada; o Windows só lê.
        let codigo = unsafe { DisplayConfigSetDeviceInfo(&raw const pacote.cabeca) };
        if codigo == 0 {
            Ok(())
        } else {
            Err(Erro::Recusou(codigo))
        }
    };
    // O pedido novo primeiro; antes do 24H2, o antigo.
    pedir(MUDAR_O_HDR).or_else(|_| pedir(DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE))
}

fn ler_o_modo(area: &[u16], qual: ENUM_DISPLAY_SETTINGS_MODE) -> Option<Modo> {
    let mut cru = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: o nome da área termina em zero, e a estrutura diz o tamanho
    // dela, que é o que o Windows preenche.
    let achou = unsafe {
        EnumDisplaySettingsExW(
            PCWSTR(area.as_ptr()),
            qual,
            &raw mut cru,
            ENUM_DISPLAY_SETTINGS_FLAGS(0),
        )
    };
    achou.as_bool().then_some(Modo {
        largura: cru.dmPelsWidth,
        altura: cru.dmPelsHeight,
        hz: cru.dmDisplayFrequency,
    })
}

/// A resolução em uso numa área com imagem.
pub(crate) fn modo_de_agora(area: &str) -> Option<Modo> {
    ler_o_modo(&utf16(area), ENUM_CURRENT_SETTINGS)
}

/// Todas as resoluções que uma área com imagem aceita, com repetição.
pub(crate) fn modos_da_area(area: &str) -> Vec<Modo> {
    let area = utf16(area);
    (0..)
        .map_while(|indice| ler_o_modo(&area, ENUM_DISPLAY_SETTINGS_MODE(indice)))
        .collect()
}

/// Troca a resolução de uma área com imagem. Antes pergunta ao Windows se ela
/// serve, sem trocar nada.
pub(crate) fn mudar_o_modo(area: &str, modo: Modo) -> Result<(), Erro> {
    let area = utf16(area);
    let cru = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        dmFields: DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY,
        dmPelsWidth: modo.largura,
        dmPelsHeight: modo.altura,
        dmDisplayFrequency: modo.hz,
        ..Default::default()
    };
    for como in [CDS_TEST, CDS_TYPE(0)] {
        // SAFETY: o nome termina em zero, a estrutura diz o tamanho dela, as
        // duas ficam vivas durante a chamada, e o Windows só lê.
        let codigo = unsafe {
            ChangeDisplaySettingsExW(
                PCWSTR(area.as_ptr()),
                Some(&raw const cru),
                None,
                como,
                None::<*const c_void>,
            )
        };
        if codigo != DISP_CHANGE_SUCCESSFUL {
            return Err(Erro::Recusou(codigo.0));
        }
    }
    Ok(())
}

/// Tira de um caminho os modos: o Windows escolhe.
pub(crate) fn sem_modo(caminho: &mut Caminho) {
    caminho.sourceInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
    caminho.targetInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
}

/// Onde fica, na área de trabalho, a imagem de um caminho lido sem as opções
/// de modo virtual.
pub(crate) fn posicao(caminho: &Caminho, modos: &[ModoCru]) -> Option<(i32, i32)> {
    // SAFETY: as duas leituras da união são de um número de 32 bits, em que
    // qualquer valor de bytes vale.
    let indice = unsafe { caminho.sourceInfo.Anonymous.modeInfoIdx };
    let modo = modos.get(indice as usize)?;
    if modo.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
        return None;
    }
    // SAFETY: o tipo diz que o modo é de uma área, e a parte lida só tem
    // números.
    let posicao = unsafe { modo.Anonymous.sourceMode.position };
    Some((posicao.x, posicao.y))
}

/// Estruturas que são só números, sem sobra entre os campos: dá para guardar
/// os bytes delas e montar de volta.
pub(crate) trait SoNumeros: Copy + Default {}

impl SoNumeros for Caminho {}
impl SoNumeros for ModoCru {}

// As estruturas não têm sobra: a soma dos campos é o tamanho. Se um dia o
// crate `windows` mudar uma delas, isto não compila.
const _: () = assert!(size_of::<Caminho>() == 72 && size_of::<ModoCru>() == 64);

/// Os bytes de uma estrutura.
pub(crate) fn em_bytes<T: SoNumeros>(valor: &T) -> Vec<u8> {
    // SAFETY: `SoNumeros` só vale para estruturas sem sobra entre os campos,
    // que nasceram zeradas e foram preenchidas pelo Windows: todos os bytes
    // têm valor. A fatia não passa do tamanho dela.
    unsafe { std::slice::from_raw_parts(std::ptr::from_ref(valor).cast::<u8>(), size_of::<T>()) }
        .to_vec()
}

/// A estrutura destes bytes, se forem do tamanho dela.
pub(crate) fn de_bytes<T: SoNumeros>(bytes: &[u8]) -> Option<T> {
    if bytes.len() != size_of::<T>() {
        return None;
    }
    // SAFETY: o tamanho foi conferido, a leitura não precisa de alinhamento, e
    // `SoNumeros` só vale para estruturas em que qualquer valor de bytes vale.
    Some(unsafe { bytes.as_ptr().cast::<T>().read_unaligned() })
}
