//! A saída de som padrão do Windows.
//!
//! Ler as saídas é documentado. Trocar a padrão não é: a Microsoft não tem
//! função pública para isso, e o painel de som usa uma interface COM interna,
//! `IPolicyConfig`. É a mesma que os programas de trocar de saída usam desde o
//! Windows 7, mas ela pode mudar numa atualização, sem aviso. Por isso:
//!
//! - [`conferir_a_troca`] prova, sem mudar nada, que a interface deste Windows
//!   é a que conhecemos: a mesma pergunta feita por ela e pela função
//!   documentada tem de dar a mesma resposta. Se não der, não se troca o som;
//! - [`tornar_padrao`] lê de volta, pela função documentada, se a troca valeu.
#![allow(unsafe_code)]

use std::ffi::c_void;

use windows::Win32::Devices::FunctionDiscovery::{
    PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName,
};
use windows::Win32::Foundation::{PROPERTYKEY, RPC_E_CHANGED_MODE};
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, DigitalAudioDisplayDevice, ERole, IAudioClient, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, PKEY_AudioEndpoint_FormFactor, WAVEFORMATEX,
    eCommunications, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows_core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, PCWSTR, PWSTR};

use crate::ccd::utf16;
use crate::erro::Erro;

/// A classe do Windows (em `AudioSes.dll`) que troca a saída padrão.
const TROCA_DE_SAIDA: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Os três usos do som no Windows. O painel de som troca o primeiro e o
/// segundo juntos; o terceiro é o das chamadas.
const PAPEIS: [ERole; 3] = [eConsole, eMultimedia, eCommunications];

/// Um nome que nenhuma saída tem.
const SAIDA_QUE_NAO_EXISTE: &str = "{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}";

/// A interface interna. A ordem das funções é a da tabela dela: só as que
/// usamos importam, mas as outras seguram o lugar.
#[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait TrocaDeSaida: IUnknown {
    unsafe fn formato_da_mistura(&self, id: PCWSTR, formato: *mut *mut WAVEFORMATEX) -> HRESULT;
    unsafe fn _formato(&self, id: PCWSTR, padrao: i32, formato: *mut *mut WAVEFORMATEX) -> HRESULT;
    unsafe fn _repor_o_formato(&self, id: PCWSTR) -> HRESULT;
    unsafe fn _mudar_o_formato(
        &self,
        id: PCWSTR,
        formato: *mut WAVEFORMATEX,
        mistura: *mut WAVEFORMATEX,
    ) -> HRESULT;
    unsafe fn _periodo(
        &self,
        id: PCWSTR,
        padrao: i32,
        normal: *mut i64,
        minimo: *mut i64,
    ) -> HRESULT;
    unsafe fn _mudar_o_periodo(&self, id: PCWSTR, periodo: *mut i64) -> HRESULT;
    unsafe fn _modo(&self, id: PCWSTR, modo: *mut c_void) -> HRESULT;
    unsafe fn _mudar_o_modo(&self, id: PCWSTR, modo: *mut c_void) -> HRESULT;
    unsafe fn _propriedade(
        &self,
        id: PCWSTR,
        chave: *const PROPERTYKEY,
        valor: *mut c_void,
    ) -> HRESULT;
    unsafe fn _mudar_a_propriedade(
        &self,
        id: PCWSTR,
        chave: *const PROPERTYKEY,
        valor: *mut c_void,
    ) -> HRESULT;
    unsafe fn tornar_padrao(&self, id: PCWSTR, papel: ERole) -> HRESULT;
}

/// Uma saída de som ligada ao computador.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saida {
    /// O que a identifica.
    pub id: String,
    /// O nome inteiro, como no painel de som: "LG TV (NVIDIA …)".
    pub nome: String,
    /// Só a primeira parte do nome. Numa saída de vídeo, é o nome do monitor.
    pub descricao: String,
    /// O som sai pelo cabo de vídeo, HDMI ou DisplayPort.
    pub de_video: bool,
}

/// O COM ligado nesta thread enquanto isto existir.
struct Com {
    fechar: bool,
}

impl Com {
    fn ligar() -> Result<Self, Erro> {
        // SAFETY: não há ponteiro nenhum; cada abertura que deu certo é
        // fechada uma vez, na mesma thread (`Com` não é `Send`: ver o uso, só
        // em variáveis locais).
        let codigo = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // Se a thread já tinha o COM noutro modo, ele serve do mesmo jeito.
        if codigo == RPC_E_CHANGED_MODE {
            return Ok(Self { fechar: false });
        }
        codigo.ok().map_err(recusa)?;
        Ok(Self { fechar: true })
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.fechar {
            // SAFETY: fecha a abertura que deu certo em `ligar`.
            unsafe { CoUninitialize() };
        }
    }
}

fn recusa(erro: windows_core::Error) -> Erro {
    Erro::Recusou(erro.code().0)
}

fn enumerador(_com: &Com) -> Result<IMMDeviceEnumerator, Erro> {
    // SAFETY: o COM está ligado, e o tipo pedido é o que a classe entrega.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(recusa)
}

fn trocador(_com: &Com) -> Result<TrocaDeSaida, Erro> {
    // SAFETY: o COM está ligado. O Windows só entrega o objeto se ele disser
    // que tem a interface deste número.
    unsafe { CoCreateInstance(&TROCA_DE_SAIDA, None, CLSCTX_ALL) }.map_err(|_| Erro::SomSemTroca)
}

/// O texto que o Windows entregou, e a memória dele devolvida.
fn tomar(texto: PWSTR) -> String {
    if texto.is_null() {
        return String::new();
    }
    // SAFETY: o Windows entrega texto terminado em zero, alocado por ele com
    // `CoTaskMemAlloc`, e quem recebe é que devolve: aqui, uma vez só, depois
    // de copiar.
    unsafe {
        let copia = String::from_utf16_lossy(texto.as_wide());
        CoTaskMemFree(Some(texto.0.cast_const().cast()));
        copia
    }
}

fn id_de(saida: &IMMDevice) -> Result<String, Erro> {
    // SAFETY: a interface está viva.
    unsafe { saida.GetId() }.map(tomar).map_err(recusa)
}

fn ler_a_saida(saida: &IMMDevice) -> Result<Saida, Erro> {
    // SAFETY: a interface está viva, e as chaves são constantes do Windows.
    let (nome, descricao, forma) = unsafe {
        let ficha = saida.OpenPropertyStore(STGM_READ).map_err(recusa)?;
        (
            ficha.GetValue(&PKEY_Device_FriendlyName),
            ficha.GetValue(&PKEY_Device_DeviceDesc),
            ficha.GetValue(&PKEY_AudioEndpoint_FormFactor),
        )
    };
    Ok(Saida {
        id: id_de(saida)?,
        nome: nome.map(|v| v.to_string()).unwrap_or_default(),
        descricao: descricao.map(|v| v.to_string()).unwrap_or_default(),
        de_video: forma
            .ok()
            .and_then(|v| u32::try_from(&v).ok())
            .is_some_and(|v| v == DigitalAudioDisplayDevice.0.cast_unsigned()),
    })
}

/// As saídas de som ligadas agora. A de uma TV só aparece com imagem nela, e
/// alguns segundos depois.
///
/// # Errors
///
/// O Windows não respondeu.
pub fn saidas() -> Result<Vec<Saida>, Erro> {
    let com = Com::ligar()?;
    // SAFETY: as interfaces estão vivas, e o índice fica dentro da conta.
    unsafe {
        let lista = enumerador(&com)?
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .map_err(recusa)?;
        let quantas = lista.GetCount().map_err(recusa)?;
        (0..quantas)
            .map(|i| ler_a_saida(&lista.Item(i).map_err(recusa)?))
            .collect()
    }
}

/// A saída padrão de cada uso.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Padrao {
    /// Na ordem: sistema, música e vídeo, chamadas.
    pub(crate) ids: [Option<String>; 3],
}

impl Padrao {
    /// Como está agora.
    ///
    /// # Errors
    ///
    /// O Windows não respondeu. Computador sem saída nenhuma não é erro.
    pub fn de_agora() -> Result<Self, Erro> {
        let com = Com::ligar()?;
        let enumerador = enumerador(&com)?;
        Ok(Self {
            ids: PAPEIS.map(|papel| padrao_de(&enumerador, papel)),
        })
    }

    /// A saída que se ouve: a do sistema.
    #[must_use]
    pub fn principal(&self) -> Option<&str> {
        self.ids[0].as_deref()
    }

    /// Põe de volta a saída de cada uso, só onde mudou. O que não está mais
    /// ligado fica como está.
    ///
    /// # Errors
    ///
    /// O Windows recusou alguma. As outras voltaram.
    pub fn repor(&self) -> Result<(), Erro> {
        let com = Com::ligar()?;
        let enumerador = enumerador(&com)?;
        let mut resultado = Ok(());
        for (papel, id) in PAPEIS.into_iter().zip(&self.ids) {
            let Some(id) = id else { continue };
            if padrao_de(&enumerador, papel).as_deref() == Some(id) || !esta_ligada(&enumerador, id)
            {
                continue;
            }
            if let Err(erro) = trocar(&com, &enumerador, id, papel) {
                resultado = Err(erro);
            }
        }
        resultado
    }
}

fn padrao_de(enumerador: &IMMDeviceEnumerator, papel: ERole) -> Option<String> {
    // SAFETY: a interface está viva.
    let saida = unsafe { enumerador.GetDefaultAudioEndpoint(eRender, papel) }.ok()?;
    id_de(&saida).ok()
}

fn esta_ligada(enumerador: &IMMDeviceEnumerator, id: &str) -> bool {
    let id = utf16(id);
    // SAFETY: a interface está viva, e o nome termina em zero.
    unsafe {
        enumerador
            .GetDevice(PCWSTR(id.as_ptr()))
            .and_then(|saida| saida.GetState())
            .is_ok_and(|estado| estado == DEVICE_STATE_ACTIVE)
    }
}

/// Troca a saída de um uso e confere pela função documentada.
fn trocar(com: &Com, enumerador: &IMMDeviceEnumerator, id: &str, papel: ERole) -> Result<(), Erro> {
    let cru = utf16(id);
    // SAFETY: a interface está viva, o nome termina em zero, e a função só o
    // lê. O lugar dela na tabela é o que `conferir_a_troca` prova.
    unsafe { trocador(com)?.tornar_padrao(PCWSTR(cru.as_ptr()), papel) }
        .ok()
        .map_err(recusa)?;
    if padrao_de(enumerador, papel).as_deref() == Some(id) {
        Ok(())
    } else {
        Err(Erro::FicouDiferente)
    }
}

/// Faz desta a saída padrão, nos três usos.
///
/// # Errors
///
/// Ela não está ligada, este Windows não deixa trocar, ou a troca não valeu.
pub fn tornar_padrao(id: &str) -> Result<(), Erro> {
    let com = Com::ligar()?;
    let enumerador = enumerador(&com)?;
    if !esta_ligada(&enumerador, id) {
        return Err(Erro::SemSaida);
    }
    for papel in PAPEIS {
        if padrao_de(&enumerador, papel).as_deref() != Some(id) {
            trocar(&com, &enumerador, id, papel)?;
        }
    }
    Ok(())
}

/// Um formato de som: canais, amostras por segundo, bits e tamanho do que vem
/// depois. Lê e devolve a memória.
fn tomar_o_formato(formato: *mut WAVEFORMATEX) -> Option<(u16, u32, u16, u16)> {
    if formato.is_null() {
        return None;
    }
    // SAFETY: o Windows entrega uma estrutura inteira, alocada com
    // `CoTaskMemAlloc`, e quem recebe a devolve, uma vez só. A estrutura não é
    // alinhada: lê-se a cópia.
    unsafe {
        let copia = formato.read_unaligned();
        CoTaskMemFree(Some(formato.cast_const().cast()));
        Some((
            copia.nChannels,
            copia.nSamplesPerSec,
            copia.wBitsPerSample,
            copia.cbSize,
        ))
    }
}

/// Prova que a interface interna deste Windows é a que conhecemos, **sem mudar
/// nada**: o formato da saída em uso, perguntado por ela e pela função
/// documentada, tem de ser o mesmo; e pedir como padrão uma saída que não
/// existe tem de ser recusado, com a padrão no mesmo lugar.
///
/// # Errors
///
/// [`Erro::SomSemTroca`]: não é a interface que conhecemos, ou não há como
/// saber, porque não há saída de som nenhuma.
pub fn conferir_a_troca() -> Result<(), Erro> {
    let com = Com::ligar()?;
    let enumerador = enumerador(&com)?;
    let trocador = trocador(&com)?;
    let antes = PAPEIS.map(|papel| padrao_de(&enumerador, papel));

    // SAFETY: a interface está viva.
    let saida = unsafe { enumerador.GetDefaultAudioEndpoint(eRender, eConsole) }
        .map_err(|_| Erro::SomSemTroca)?;
    let id = utf16(&id_de(&saida)?);
    // SAFETY: a interface está viva; o cliente de som só é perguntado, nunca
    // iniciado.
    let documentado = tomar_o_formato(unsafe {
        saida
            .Activate::<IAudioClient>(CLSCTX_ALL, None)
            .and_then(|cliente| cliente.GetMixFormat())
            .map_err(recusa)?
    });
    let mut formato = std::ptr::null_mut();
    // SAFETY: a interface está viva, o nome termina em zero, e o Windows
    // escreve um ponteiro no lugar dado.
    let codigo = unsafe { trocador.formato_da_mistura(PCWSTR(id.as_ptr()), &raw mut formato) };
    if codigo.is_err() || documentado.is_none() || tomar_o_formato(formato) != documentado {
        return Err(Erro::SomSemTroca);
    }

    let ninguem = utf16(SAIDA_QUE_NAO_EXISTE);
    // SAFETY: como acima. Não há saída com este nome, e o pedido é recusado.
    let codigo = unsafe { trocador.tornar_padrao(PCWSTR(ninguem.as_ptr()), eConsole) };
    let depois = PAPEIS.map(|papel| padrao_de(&enumerador, papel));
    if codigo.is_err() && antes == depois {
        Ok(())
    } else {
        Err(Erro::SomSemTroca)
    }
}
