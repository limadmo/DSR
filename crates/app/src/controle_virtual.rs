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
//! **Nada disto foi testado com os drivers instalados.** O CLAUDE.md manda
//! testar o usbip-win2 e o HidHide só numa VM, por causa das telas azuis
//! conhecidas do usbip-win2 (issue 15).

#![cfg_attr(not(windows), allow(dead_code))]

use std::fmt;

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
    pub const fn nome(self) -> &'static str {
        match self {
            Self::Nenhum => "Nenhum",
            Self::Xbox360 => "Controle Xbox",
            Self::DualSense => "DualSense de cabo",
        }
    }

    /// Nome no arquivo de ajustes.
    #[must_use]
    pub const fn chave(self) -> &'static str {
        match self {
            Self::Nenhum => "nenhum",
            Self::Xbox360 => "xbox360",
            Self::DualSense => "dualsense",
        }
    }

    /// Lê o nome do arquivo de ajustes.
    #[must_use]
    pub fn da_chave(chave: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|t| t.chave() == chave)
    }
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
        match self {
            Self::Desligado => write!(f, "Desligado"),
            Self::Ligando => write!(f, "Ligando…"),
            Self::Ligado(Some(lugar)) => write!(f, "Ligado, jogador {}", lugar + 1),
            Self::Ligado(None) => write!(f, "Ligado"),
            Self::Falhou(motivo) => write!(f, "Não funcionou: {motivo}"),
        }
    }
}

/// O que lembrar de desfazer no HidHide. Guardado num arquivo, para desfazer
/// na próxima abertura se o aplicativo fechar sem desfazer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Escondidos {
    /// O caminho do aplicativo registrado como liberado.
    aplicativo: Option<String>,
    /// Os dispositivos escondidos.
    dispositivos: Vec<String>,
}

impl Escondidos {
    /// Uma linha por item: `aplicativo=<caminho>` ou `dispositivo=<id>`.
    fn para_texto(&self) -> String {
        let mut texto = String::new();
        if let Some(a) = &self.aplicativo {
            texto.push_str(&format!("aplicativo={a}\n"));
        }
        for d in &self.dispositivos {
            texto.push_str(&format!("dispositivo={d}\n"));
        }
        texto
    }

    fn de_texto(texto: &str) -> Self {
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

    fn vazio(&self) -> bool {
        self.aplicativo.is_none() && self.dispositivos.is_empty()
    }
}

/// Os identificadores de instância do DualSense real pelo Bluetooth, entre
/// as linhas que o PowerShell devolveu. Só os do Bluetooth (serviço HID
/// 00001124): o controle virtual aparece como USB e não pode ser escondido.
fn do_bluetooth(linhas: &str) -> Vec<String> {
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
fn porta_da_saida(saida: &str) -> Option<u32> {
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
fn recurso_para_usb<const N: usize>(lido: &[u8], bluetooth: bool) -> Option<[u8; N]> {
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

pub use sistema::*;

#[cfg(windows)]
mod sistema {
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Receiver, TryRecvError};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::thread;

    use ds_hid::Controle;
    use ds_nucleo::Transporte;
    use ds_usbip::PORTA_PADRAO;
    use ds_usbip::servidor::{self, AparelhoVirtual};
    use ds_virtual::dualsense::{self, DualSense, Espelho};
    use ds_virtual::xbox360::{self, Xbox360};

    use super::{Escondidos, ParaJogos, Situacao, do_bluetooth, porta_da_saida, recurso_para_usb};

    /// Não abre janela de console para as ferramentas.
    const SEM_JANELA: u32 = 0x0800_0000;
    /// Arquivo, na pasta de ajustes, com o que desfazer no HidHide.
    const ARQUIVO_DO_HIDHIDE: &str = "hidhide.txt";

    /// O lado do aplicativo de cada controle virtual.
    #[derive(Debug, Clone)]
    pub enum Painel {
        /// Xbox 360.
        Xbox(xbox360::Painel),
        /// DualSense de cabo.
        DualSense(dualsense::Painel),
    }

    /// Um controle virtual ligado.
    pub struct Virtual {
        tipo: ParaJogos,
        painel: Painel,
        parar: Arc<AtomicBool>,
        /// Porta do usbip-win2, quando a anexação respondeu.
        porta: Arc<Mutex<Option<u32>>>,
        escondidos: Arc<Mutex<Escondidos>>,
        resultado: Receiver<Result<(), String>>,
        situacao: Situacao,
    }

    fn caminho_do_programa(partes: &[&str]) -> Option<PathBuf> {
        let base = std::env::var_os("ProgramFiles").map(PathBuf::from)?;
        let caminho = partes.iter().fold(base, |c, p| c.join(p));
        caminho.is_file().then_some(caminho)
    }

    /// O `usbip.exe` do usbip-win2, onde o instalador oficial o põe.
    fn usbip() -> Option<PathBuf> {
        caminho_do_programa(&["USBip", "usbip.exe"])
    }

    /// O `HidHideCLI.exe`, onde o instalador oficial o põe (de conhecimento,
    /// não conferido).
    fn hidhide() -> Option<PathBuf> {
        caminho_do_programa(&[
            "Nefarius Software Solutions",
            "HidHide",
            "x64",
            "HidHideCLI.exe",
        ])
    }

    /// As duas ferramentas estão instaladas. `Err` diz qual falta.
    ///
    /// # Errors
    ///
    /// Falta o usbip-win2 ou o HidHide.
    pub fn ferramentas_instaladas() -> Result<(), String> {
        if usbip().is_none() {
            return Err("o usbip-win2 não está instalado".to_owned());
        }
        if hidhide().is_none() {
            return Err("o HidHide não está instalado".to_owned());
        }
        Ok(())
    }

    /// Roda uma ferramenta e devolve a saída. Falha com a mensagem dela.
    fn rodar(programa: &PathBuf, argumentos: &[&str]) -> Result<String, String> {
        let saida = Command::new(programa)
            .args(argumentos)
            .creation_flags(SEM_JANELA)
            .output()
            .map_err(|e| format!("{} não abriu: {e}", programa.display()))?;
        let texto = String::from_utf8_lossy(&saida.stdout).into_owned();
        if saida.status.success() {
            Ok(texto)
        } else {
            let erro = String::from_utf8_lossy(&saida.stderr);
            let nome = programa
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            Err(format!(
                "{nome} falhou: {}",
                erro.trim().lines().last().unwrap_or(texto.trim())
            ))
        }
    }

    /// Os identificadores de instância do DualSense real pelo Bluetooth e os
    /// dos pais deles, pelo PowerShell.
    fn instancias_do_controle_real() -> Result<Vec<String>, String> {
        let roteiro = "Get-PnpDevice -PresentOnly | ForEach-Object { $_.InstanceId; \
                       if ($_.InstanceId -match '00001124') { \
                       (Get-PnpDeviceProperty -InstanceId $_.InstanceId \
                       -KeyName DEVPKEY_Device_Parent -ErrorAction SilentlyContinue).Data } }";
        let saida = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", roteiro])
            .creation_flags(SEM_JANELA)
            .output()
            .map_err(|e| format!("o PowerShell não abriu: {e}"))?;
        let texto = String::from_utf8_lossy(&saida.stdout);
        // Cada id do Bluetooth vem seguido da linha do pai; o pai do HID é o
        // serviço do Bluetooth do mesmo controle.
        let linhas: Vec<&str> = texto.lines().map(str::trim).collect();
        let mut ids = Vec::new();
        for (i, linha) in linhas.iter().enumerate() {
            if !do_bluetooth(linha).is_empty() {
                ids.push((*linha).to_owned());
                if let Some(pai) = linhas.get(i + 1).filter(|p| p.starts_with("BTHENUM")) {
                    ids.push((*pai).to_owned());
                }
            }
        }
        Ok(ids)
    }

    fn arquivo_do_hidhide() -> Option<PathBuf> {
        crate::inicio::pasta_de_configuracao()
            .ok()
            .map(|p| p.join(ARQUIVO_DO_HIDHIDE))
    }

    fn guardar(escondidos: &Escondidos) {
        if let Some(arquivo) = arquivo_do_hidhide() {
            let _ = if escondidos.vazio() {
                std::fs::remove_file(arquivo)
            } else {
                std::fs::write(arquivo, escondidos.para_texto())
            };
        }
    }

    /// Esconde o controle real dos outros programas e libera este.
    fn esconder(escondidos: &Mutex<Escondidos>) -> Result<(), String> {
        let programa = hidhide().ok_or("o HidHide não está instalado")?;
        let ids = instancias_do_controle_real()?;
        if ids.is_empty() {
            return Err("o DualSense pelo Bluetooth não foi achado para esconder".to_owned());
        }
        let eu = std::env::current_exe()
            .map_err(|e| format!("o caminho do aplicativo não foi lido: {e}"))?
            .to_string_lossy()
            .into_owned();
        rodar(&programa, &["--app-reg", &eu])?;
        {
            let mut e = escondidos.lock().unwrap_or_else(PoisonError::into_inner);
            e.aplicativo = Some(eu);
            guardar(&e);
        }
        for id in &ids {
            rodar(&programa, &["--dev-hide", id])?;
            let mut e = escondidos.lock().unwrap_or_else(PoisonError::into_inner);
            e.dispositivos.push(id.clone());
            guardar(&e);
        }
        // O liga-geral do HidHide fica ligado depois: desligar mostraria o
        // que o usuário escondeu por conta própria.
        rodar(&programa, &["--cloak-on"]).map(|_| ())
    }

    /// Desfaz o que foi escondido.
    fn mostrar(escondidos: &Escondidos) {
        let Some(programa) = hidhide() else {
            return;
        };
        for id in &escondidos.dispositivos {
            let _ = rodar(&programa, &["--dev-unhide", id]);
        }
        if let Some(a) = &escondidos.aplicativo {
            let _ = rodar(&programa, &["--app-unreg", a]);
        }
        guardar(&Escondidos::default());
    }

    /// Desfaz o que uma abertura anterior deixou escondido (o aplicativo
    /// fechou sem desfazer). Chame ao abrir.
    pub fn desfazer_o_que_ficou() {
        let Some(arquivo) = arquivo_do_hidhide() else {
            return;
        };
        if let Ok(texto) = std::fs::read_to_string(arquivo) {
            mostrar(&Escondidos::de_texto(&texto));
        }
    }

    /// Lê do controle real os recursos que o DualSense virtual repete:
    /// calibração, pareamento e firmware. O que não for lido fica neutro.
    pub fn espelho_do_controle(controle: &Controle) -> Espelho {
        let bluetooth = controle.transporte() == Transporte::Bluetooth;
        let mut espelho = Espelho::neutro();
        let ler = |id: u8, tamanho: usize| controle.ler_recurso(id, tamanho).ok();
        if let Some(r) = ler(0x05, 41).and_then(|l| recurso_para_usb(&l, bluetooth)) {
            espelho.calibracao = r;
        }
        if let Some(r) = ler(0x09, 20).and_then(|l| recurso_para_usb(&l, bluetooth)) {
            espelho.pareamento = r;
        }
        if let Some(r) = ler(0x20, 64).and_then(|l| recurso_para_usb(&l, bluetooth)) {
            espelho.firmware = r;
        }
        espelho
    }

    /// Serve o aparelho em 127.0.0.1 até `parar`.
    fn servir<A: AparelhoVirtual + Send + 'static>(
        mut aparelho: A,
        parar: Arc<AtomicBool>,
    ) -> Result<(), String> {
        let escuta = TcpListener::bind((Ipv4Addr::LOCALHOST, PORTA_PADRAO))
            .map_err(|e| format!("a porta {PORTA_PADRAO} do USB/IP está ocupada: {e}"))?;
        thread::Builder::new()
            .name("ps5-revenge usb/ip".to_owned())
            .spawn(move || {
                let continuar = || !parar.load(Ordering::Relaxed);
                let _ = servidor::servir(&escuta, &mut aparelho, continuar);
            })
            .map(|_| ())
            .map_err(|e| format!("o servidor USB/IP não começou: {e}"))
    }

    impl Virtual {
        /// Liga o controle virtual: abre o servidor e, em segundo plano,
        /// anexa pelo usbip-win2 e esconde o controle real. Acompanhe por
        /// [`Virtual::situacao`].
        ///
        /// # Errors
        ///
        /// Falta uma ferramenta, ou a porta do USB/IP está ocupada.
        pub fn ligar(tipo: ParaJogos, espelho: Espelho) -> Result<Self, String> {
            ferramentas_instaladas()?;
            let parar = Arc::new(AtomicBool::new(false));
            let (painel, busid) = match tipo {
                ParaJogos::Nenhum => return Err("nenhum controle pedido".to_owned()),
                ParaJogos::Xbox360 => {
                    let (aparelho, painel) = Xbox360::novo();
                    servir(aparelho, Arc::clone(&parar))?;
                    (Painel::Xbox(painel), xbox360::BUSID)
                }
                ParaJogos::DualSense => {
                    let (aparelho, painel) = DualSense::novo(espelho);
                    servir(aparelho, Arc::clone(&parar))?;
                    (Painel::DualSense(painel), dualsense::BUSID)
                }
            };
            let porta = Arc::new(Mutex::new(None));
            let escondidos = Arc::new(Mutex::new(Escondidos::default()));
            let (envia, resultado) = mpsc::channel();
            let (porta_da_linha, escondidos_da_linha) =
                (Arc::clone(&porta), Arc::clone(&escondidos));
            thread::Builder::new()
                .name("ps5-revenge anexar".to_owned())
                .spawn(move || {
                    let feito = anexar(busid, &porta_da_linha)
                        .and_then(|()| esconder(&escondidos_da_linha));
                    let _ = envia.send(feito);
                })
                .map_err(|e| format!("a anexação não começou: {e}"))?;
            Ok(Self {
                tipo,
                painel,
                parar,
                porta,
                escondidos,
                resultado,
                situacao: Situacao::Ligando,
            })
        }

        /// Que controle é.
        pub fn tipo(&self) -> ParaJogos {
            self.tipo
        }

        /// O lado do aplicativo.
        pub fn painel(&self) -> &Painel {
            &self.painel
        }

        /// Em que pé está.
        pub fn situacao(&mut self) -> Situacao {
            match self.resultado.try_recv() {
                Ok(Ok(())) | Err(TryRecvError::Disconnected) => {
                    if !matches!(self.situacao, Situacao::Falhou(_)) {
                        self.situacao = Situacao::Ligado(None);
                    }
                }
                Ok(Err(e)) => self.situacao = Situacao::Falhou(e),
                Err(TryRecvError::Empty) => {}
            }
            if let (Situacao::Ligado(_), Painel::Xbox(p)) = (&self.situacao, &self.painel) {
                self.situacao = Situacao::Ligado(p.lugar());
            }
            self.situacao.clone()
        }
    }

    /// `usbip.exe attach -r 127.0.0.1 -b <busid> --once -t`. Com `--once`, o
    /// usbip-win2 não tenta de novo quando a conexão cai: fechar o servidor
    /// já desanexa.
    fn anexar(busid: &str, porta: &Mutex<Option<u32>>) -> Result<(), String> {
        let programa = usbip().ok_or("o usbip-win2 não está instalado")?;
        let saida = rodar(
            &programa,
            &["attach", "-r", "127.0.0.1", "-b", busid, "--once", "-t"],
        )?;
        *porta.lock().unwrap_or_else(PoisonError::into_inner) = porta_da_saida(&saida);
        Ok(())
    }

    impl Drop for Virtual {
        fn drop(&mut self) {
            if let (Some(programa), Some(porta)) = (
                usbip(),
                *self.porta.lock().unwrap_or_else(PoisonError::into_inner),
            ) {
                let _ = rodar(&programa, &["detach", "-p", &porta.to_string()]);
            }
            self.parar.store(true, Ordering::Relaxed);
            // Destrava a espera por conexão, se não houver nenhuma.
            let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, PORTA_PADRAO));
            let escondidos = self
                .escondidos
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            mostrar(&escondidos);
        }
    }
}

#[cfg(not(windows))]
mod sistema {
    use ds_virtual::dualsense::Espelho;

    use super::{ParaJogos, Situacao};

    /// Fora do Windows não há controle virtual ainda.
    pub enum Painel {}

    /// Fora do Windows não há controle virtual ainda.
    pub struct Virtual(Painel);

    /// Fora do Windows, sempre falta.
    ///
    /// # Errors
    ///
    /// Sempre.
    pub fn ferramentas_instaladas() -> Result<(), String> {
        Err("por enquanto, o controle virtual só existe no Windows".to_owned())
    }

    /// Nada a desfazer.
    pub fn desfazer_o_que_ficou() {}

    /// Sempre neutro.
    pub fn espelho_do_controle(_controle: &ds_hid::Controle) -> Espelho {
        Espelho::neutro()
    }

    impl Virtual {
        /// Sempre falha.
        ///
        /// # Errors
        ///
        /// Sempre.
        pub fn ligar(_tipo: ParaJogos, _espelho: Espelho) -> Result<Self, String> {
            Err("por enquanto, o controle virtual só existe no Windows".to_owned())
        }

        /// Nunca chega aqui.
        pub fn tipo(&self) -> ParaJogos {
            match self.0 {}
        }

        /// Nunca chega aqui.
        pub fn painel(&self) -> &Painel {
            &self.0
        }

        /// Nunca chega aqui.
        pub fn situacao(&mut self) -> Situacao {
            match self.0 {}
        }
    }
}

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
            aplicativo: Some("C:\\ps5-revenge.exe".to_owned()),
            dispositivos: vec!["HID\\A".to_owned(), "BTHENUM\\B".to_owned()],
        };
        assert_eq!(Escondidos::de_texto(&e.para_texto()), e);
        assert!(Escondidos::default().vazio());
    }

    #[test]
    fn as_chaves_do_arquivo_de_ajustes_voltam() {
        for t in ParaJogos::TODOS {
            assert_eq!(ParaJogos::da_chave(t.chave()), Some(t));
        }
        assert_eq!(ParaJogos::da_chave("outro"), None);
    }
}
