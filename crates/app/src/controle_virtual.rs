//! Controle virtual para os jogos (issues 2, 15 e 33).
//!
//! O aplicativo serve um controle USB virtual por USB/IP na própria máquina
//! ([`ds_usbip`], [`ds_virtual`]), e o usbip-win2 (driver de terceiros, já
//! assinado) o põe no Windows. Os jogos veem um Xbox 360 com fio (XInput) ou
//! um DualSense de cabo, com os drivers do próprio Windows. O controle real,
//! pelo Bluetooth, é escondido dos jogos pelo HidHide, para não aparecer em
//! dobro; o aplicativo continua vendo.
//!
//! As duas ferramentas são usadas pela linha de comando que vem com elas
//! (`usbip.exe` e `HidHideCLI.exe`), e não pelas chamadas de baixo nível:
//! assim o código fica sem `unsafe` e acompanha as versões do usbip-win2,
//! cujo formato interno de anexação muda entre versões.
//!
//! Aqui ficam os tipos e as contas, iguais em todo sistema. O que liga o
//! controle virtual de fato (`Virtual` e as funções que falam com as
//! ferramentas) é de cada sistema e vem de
//! [`crate::sistema::controle_virtual`]. Por ora só existe no Windows; nos
//! outros sistemas `Virtual::ligar` sempre falha.
//!
//! **Nada disto foi testado com os drivers instalados.** O CLAUDE.md manda
//! testar o usbip-win2 e o HidHide só numa VM, por causa das telas azuis
//! conhecidas do usbip-win2 (issue 15).

use std::fmt;

use ds_nucleo::Transporte;

use crate::idioma::{com, t};

/// Que controle os jogos veem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ParaJogos {
    /// Nenhum controle virtual: os jogos veem o DualSense como o Windows o
    /// mostra.
    #[default]
    Nenhum,
    /// Xbox 360 com fio, para os jogos que só leem a XInput. O botão PS vira
    /// o botão Xbox.
    Xbox360,
    /// DualSense de cabo, para os jogos que conhecem o DualSense.
    DualSense,
}

impl ParaJogos {
    /// Todos, na ordem da tela.
    pub const TODOS: [Self; 3] = [Self::Nenhum, Self::Xbox360, Self::DualSense];

    /// Nome na tela.
    #[must_use]
    pub fn nome(self) -> &'static str {
        let t = t();
        match self {
            Self::Nenhum => t.nenhum,
            Self::Xbox360 => t.controle_de_xbox,
            Self::DualSense => t.dualsense_de_cabo,
        }
    }

    /// Nome no arquivo de ajustes.
    #[must_use]
    pub const fn chave(self) -> &'static str {
        match self {
            Self::Nenhum => "none",
            Self::Xbox360 => "xbox360",
            Self::DualSense => "dualsense",
        }
    }

    /// Lê o nome do arquivo de ajustes. Aceita também o `nenhum` do
    /// `ajustes.txt` de antes (issue 62).
    #[must_use]
    pub fn da_chave(chave: &str) -> Option<Self> {
        if chave.eq_ignore_ascii_case("nenhum") {
            return Some(Self::Nenhum);
        }
        Self::TODOS
            .into_iter()
            .find(|tipo| tipo.chave().eq_ignore_ascii_case(chave))
    }
}

/// Os jogos comuns ficam sem os botões? É o que acontece com o controle real
/// pelo Bluetooth, num sistema que só entende o relatório simples: o DSR
/// precisa do completo, e a tela Testar responde enquanto o jogo não recebe
/// nada. `transporte` é o do controle ligado, se há um.
#[must_use]
pub fn jogos_sem_os_botoes(
    escolha: ParaJogos,
    transporte: Option<Transporte>,
    sistema_so_entende_o_simples: bool,
) -> bool {
    sistema_so_entende_o_simples
        && escolha == ParaJogos::Nenhum
        && transporte == Some(Transporte::Bluetooth)
}

/// Em que pé está o controle virtual.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Situacao {
    /// Desligado.
    #[default]
    Desligado,
    /// Anexando ao Windows.
    Ligando,
    /// O Windows está usando o controle virtual. No Xbox, o lugar na XInput
    /// (0 a 3), quando o Windows já escolheu.
    Ligado(Option<u8>),
    /// Não deu certo, com o motivo.
    Falhou(String),
}

impl fmt::Display for Situacao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let t = t();
        match self {
            Self::Desligado => f.write_str(t.desligado),
            Self::Ligando => f.write_str(t.virtual_ligando),
            Self::Ligado(Some(lugar)) => {
                f.write_str(&com(t.virtual_ligado_jogador, &[&(lugar + 1)]))
            }
            Self::Ligado(None) => f.write_str(t.ligado),
            Self::Falhou(motivo) => f.write_str(&com(t.virtual_falhou, &[motivo])),
        }
    }
}

/// O que lembrar de desfazer no HidHide. Guardado num arquivo, para desfazer
/// na próxima abertura se o aplicativo fechar sem desfazer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Escondidos {
    /// O caminho do aplicativo registrado como liberado.
    pub(crate) aplicativo: Option<String>,
    /// Os dispositivos escondidos.
    pub(crate) dispositivos: Vec<String>,
}

impl Escondidos {
    /// Uma linha por item: `aplicativo=<caminho>` ou `dispositivo=<id>`.
    pub(crate) fn para_texto(&self) -> String {
        let mut texto = String::new();
        if let Some(a) = &self.aplicativo {
            texto.push_str(&format!("aplicativo={a}\n"));
        }
        for d in &self.dispositivos {
            texto.push_str(&format!("dispositivo={d}\n"));
        }
        texto
    }

    pub(crate) fn de_texto(texto: &str) -> Self {
        let mut e = Self::default();
        for linha in texto.lines() {
            if let Some(a) = linha.strip_prefix("aplicativo=") {
                e.aplicativo = Some(a.to_owned());
            } else if let Some(d) = linha.strip_prefix("dispositivo=") {
                e.dispositivos.push(d.to_owned());
            }
        }
        e
    }

    pub(crate) fn vazio(&self) -> bool {
        self.aplicativo.is_none() && self.dispositivos.is_empty()
    }
}

/// Os identificadores de instância do DualSense real pelo Bluetooth, entre
/// as linhas que o PowerShell devolveu. Só os do Bluetooth (serviço HID
/// 00001124): o controle virtual aparece como USB e não pode ser escondido.
pub(crate) fn do_bluetooth(linhas: &str) -> Vec<String> {
    const HID_BLUETOOTH: &str = "{00001124-0000-1000-8000-00805F9B34FB}";
    linhas
        .lines()
        .map(str::trim)
        .filter(|l| {
            let maiusculo = l.to_ascii_uppercase();
            maiusculo.contains(HID_BLUETOOTH)
                && maiusculo.contains("VID&0002054C")
                && (maiusculo.contains("PID&0CE6") || maiusculo.contains("PID&0DF2"))
        })
        .map(str::to_owned)
        .collect()
}

/// A porta que o `usbip.exe attach -t` escreveu (o último número da saída).
pub(crate) fn porta_da_saida(saida: &str) -> Option<u32> {
    saida
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse().ok())
        .next_back()
}

/// Recurso lido do controle pelo Bluetooth no formato do USB: sem os 4
/// bytes de CRC do fim, completado com zeros até o tamanho do USB.
///
/// Inferência, não conferida: o conteúdo antes do CRC é o mesmo do USB nos
/// relatórios 0x05, 0x09 e 0x20.
pub(crate) fn recurso_para_usb<const N: usize>(lido: &[u8], bluetooth: bool) -> Option<[u8; N]> {
    let util = if bluetooth {
        lido.get(..lido.len().checked_sub(4)?)?
    } else {
        lido
    };
    let mut r = [0u8; N];
    let n = util.len().min(N);
    r[..n].copy_from_slice(&util[..n]);
    Some(r)
}

/// O lado do aplicativo de cada controle virtual: por ele o serviço entrega
/// o estado do controle de verdade e recolhe o que os jogos pedem. É igual em
/// todo sistema; o que muda é como o controle virtual chega aos jogos.
#[derive(Debug, Clone)]
pub enum Painel {
    /// Xbox 360.
    Xbox(ds_virtual::xbox360::Painel),
    /// DualSense de cabo.
    DualSense(ds_virtual::dualsense::Painel),
}

pub use crate::sistema::controle_virtual::{
    SO_ENTENDE_O_SIMPLES, Virtual, desfazer_o_que_ficou, espelho_do_controle,
    ferramentas_instaladas,
};

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_o_dualsense_do_bluetooth_e_escondido() {
        let linhas = "HID\\{00001124-0000-1000-8000-00805f9b34fb}_VID&0002054c_PID&0ce6\\8&1&0&0000\n\
                      HID\\VID_054C&PID_0CE6&MI_03\\9&2&0&0000\n\
                      HID\\{00001124-0000-1000-8000-00805f9b34fb}_VID&0002054c_PID&0df2\\8&3\n\
                      HID\\{00001124-0000-1000-8000-00805f9b34fb}_VID&0002045e_PID&0b13\\8&4\n";
        let ids = do_bluetooth(linhas);
        assert_eq!(ids.len(), 2);
        assert!(ids[0].ends_with("0000"));
        assert!(ids[1].contains("0df2"));
    }

    #[test]
    fn a_porta_e_o_ultimo_numero_da_saida() {
        assert_eq!(porta_da_saida("3\r\n"), Some(3));
        assert_eq!(
            porta_da_saida("succesfully attached to port 12\n"),
            Some(12)
        );
        assert_eq!(porta_da_saida(""), None);
    }

    #[test]
    fn o_recurso_do_bluetooth_perde_o_crc_e_completa_com_zeros() {
        let lido = [0x09, 1, 2, 3, 0xAA, 0xBB, 0xCC, 0xDD];
        let r: [u8; 10] = recurso_para_usb(&lido, true).unwrap();
        assert_eq!(r, [0x09, 1, 2, 3, 0, 0, 0, 0, 0, 0]);
        let r: [u8; 4] = recurso_para_usb(&lido, false).unwrap();
        assert_eq!(r, [0x09, 1, 2, 3]);
        assert!(recurso_para_usb::<4>(&[1, 2], true).is_none());
    }

    #[test]
    fn o_que_esconder_vai_e_volta_do_arquivo() {
        let e = Escondidos {
            aplicativo: Some("C:\\dsr.exe".to_owned()),
            dispositivos: vec!["HID\\A".to_owned(), "BTHENUM\\B".to_owned()],
        };
        assert_eq!(Escondidos::de_texto(&e.para_texto()), e);
        assert!(Escondidos::default().vazio());
    }

    #[test]
    fn so_o_controle_real_pelo_bluetooth_deixa_os_jogos_sem_os_botoes() {
        let bluetooth = Some(Transporte::Bluetooth);
        assert!(jogos_sem_os_botoes(ParaJogos::Nenhum, bluetooth, true));
        // O controle virtual entrega os botões.
        assert!(!jogos_sem_os_botoes(ParaJogos::DualSense, bluetooth, true));
        assert!(!jogos_sem_os_botoes(ParaJogos::Xbox360, bluetooth, true));
        // Pelo cabo o relatório é um só, e sem controle não há o que avisar.
        let cabo = Some(Transporte::Usb);
        assert!(!jogos_sem_os_botoes(ParaJogos::Nenhum, cabo, true));
        assert!(!jogos_sem_os_botoes(ParaJogos::Nenhum, None, true));
        // O sistema que lê o relatório completo não perde nada.
        assert!(!jogos_sem_os_botoes(ParaJogos::Nenhum, bluetooth, false));
    }

    #[test]
    fn as_chaves_do_arquivo_de_ajustes_voltam() {
        for tipo in ParaJogos::TODOS {
            assert_eq!(ParaJogos::da_chave(tipo.chave()), Some(tipo));
        }
        assert_eq!(ParaJogos::da_chave("outro"), None);
        // O nome do `ajustes.txt` de antes.
        assert_eq!(ParaJogos::da_chave("nenhum"), Some(ParaJogos::Nenhum));
    }
}
