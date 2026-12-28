//! Controle virtual para os jogos, no Windows: o servidor USB/IP na própria
//! máquina, anexado pelo usbip-win2, e o controle real escondido pelo
//! HidHide. As duas ferramentas são usadas pela linha de comando que vem com
//! elas (`usbip.exe` e `HidHideCLI.exe`).
//!
//! Os tipos e as contas que não dependem do Windows ficam em
//! [`crate::controle_virtual`].

use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ds_hid::Controle;
use ds_nucleo::Transporte;
use ds_usbip::PORTA_PADRAO;
use ds_usbip::operacao::Aparelho;
use ds_usbip::servidor::{self, AparelhoVirtual};
use ds_usbip::urb::{Envio, Resposta};
use ds_virtual::dualsense::{self, DualSense, Espelho};
use ds_virtual::xbox360::{self, Xbox360};

use crate::controle_virtual::{
    Escondidos, Painel, ParaJogos, Situacao, do_bluetooth, porta_da_saida, recurso_para_usb,
};
use crate::idioma::{com, t};

/// O Windows só entende o relatório simples (`0x01`) do DualSense pelo
/// Bluetooth. Ler a calibração passa o controle para o completo (`0x31`), e
/// ele só volta ao simples quando se religa: até lá, o jogo que usa o caminho
/// comum do Windows vê um controle parado.
pub const SO_ENTENDE_O_SIMPLES: bool = true;
/// Não abre janela de console para as ferramentas.
const SEM_JANELA: u32 = 0x0800_0000;
/// Arquivo, na pasta de ajustes, com o que desfazer no HidHide.
const ARQUIVO_DO_HIDHIDE: &str = "hidhide.txt";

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
    /// O Windows usou o controle virtual e depois o soltou.
    caiu: Arc<AtomicBool>,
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
        return Err(t().sem_usbip.to_owned());
    }
    if hidhide().is_none() {
        return Err(t().sem_hidhide.to_owned());
    }
    Ok(())
}

/// Quanto esperar por uma ferramenta antes de desistir dela.
const PRAZO_DA_FERRAMENTA: Duration = Duration::from_secs(10);
/// Quanto esperar pelo `usbip.exe detach`. Ele às vezes não volta (issue 61),
/// e fechar o servidor logo depois já desanexa.
const PRAZO_PARA_DESANEXAR: Duration = Duration::from_secs(3);
/// De quanto em quanto olhar se a ferramenta acabou.
const PASSO_DA_ESPERA: Duration = Duration::from_millis(20);

/// Roda uma ferramenta e devolve a saída. Falha com a mensagem dela.
fn rodar(programa: &PathBuf, argumentos: &[&str]) -> Result<String, String> {
    rodar_ate(programa, argumentos, PRAZO_DA_FERRAMENTA)
}

/// Como [`rodar`], com o prazo dado. A ferramenta que não volta no prazo é
/// encerrada: sem isso, quem espera por ela ficava preso para sempre, e com
/// ele o aplicativo inteiro na hora de sair (issue 61).
fn rodar_ate(programa: &PathBuf, argumentos: &[&str], prazo: Duration) -> Result<String, String> {
    let nome = programa
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let mut filho = Command::new(programa)
        .args(argumentos)
        .creation_flags(SEM_JANELA)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| com(t().erro_nao_abriu, &[&programa.display(), &e]))?;
    let limite = Instant::now() + prazo;
    let mut estourou = false;
    loop {
        match filho.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < limite => thread::sleep(PASSO_DA_ESPERA),
            Ok(None) | Err(_) => {
                estourou = true;
                let _ = filho.kill();
                break;
            }
        }
    }
    let saida = filho
        .wait_with_output()
        .map_err(|e| com(t().erro_nao_respondeu, &[&nome, &e]))?;
    if estourou {
        return Err(com(t().erro_nao_respondeu_a_tempo, &[&nome]));
    }
    let texto = String::from_utf8_lossy(&saida.stdout).into_owned();
    if saida.status.success() {
        Ok(texto)
    } else {
        let erro = String::from_utf8_lossy(&saida.stderr);
        Err(com(
            t().erro_falhou,
            &[&nome, &erro.trim().lines().last().unwrap_or(texto.trim())],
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
        .map_err(|e| com(t().erro_powershell, &[&e]))?;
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
    let programa = hidhide().ok_or(t().sem_hidhide)?;
    let ids = instancias_do_controle_real()?;
    if ids.is_empty() {
        return Err(t().erro_sem_dualsense.to_owned());
    }
    let eu = std::env::current_exe()
        .map_err(|e| com(t().erro_caminho_do_aplicativo, &[&e]))?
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

/// Um aparelho virtual que conta quando o sistema o solta depois de usar.
/// Conexão que só pede a lista não conta.
struct Vigiado<A> {
    aparelho: A,
    em_uso: bool,
    caiu: Arc<AtomicBool>,
}

impl<A> Vigiado<A> {
    fn novo(aparelho: A, caiu: Arc<AtomicBool>) -> Self {
        Self {
            aparelho,
            em_uso: false,
            caiu,
        }
    }
}

impl<A: AparelhoVirtual> AparelhoVirtual for Vigiado<A> {
    fn aparelho(&self) -> Aparelho {
        self.aparelho.aparelho()
    }

    fn envio(&mut self, envio: &Envio) -> Option<Resposta> {
        self.em_uso = true;
        self.aparelho.envio(envio)
    }

    fn pendente(&mut self, envio: &Envio) -> Option<Resposta> {
        self.aparelho.pendente(envio)
    }

    fn desconectado(&mut self) {
        self.aparelho.desconectado();
        if std::mem::take(&mut self.em_uso) {
            self.caiu.store(true, Ordering::Relaxed);
        }
    }
}

/// Serve o aparelho em 127.0.0.1 até `parar`.
fn servir<A: AparelhoVirtual + Send + 'static>(
    aparelho: A,
    parar: Arc<AtomicBool>,
    caiu: Arc<AtomicBool>,
) -> Result<(), String> {
    let escuta = TcpListener::bind((Ipv4Addr::LOCALHOST, PORTA_PADRAO))
        .map_err(|e| com(t().erro_porta_ocupada, &[&PORTA_PADRAO, &e]))?;
    thread::Builder::new()
        .name("dsr usb/ip".to_owned())
        .spawn(move || {
            let mut aparelho = Vigiado::novo(aparelho, caiu);
            let continuar = || !parar.load(Ordering::Relaxed);
            let _ = servidor::servir(&escuta, &mut aparelho, continuar);
        })
        .map(|_| ())
        .map_err(|e| com(t().erro_servidor_usbip, &[&e]))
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
        let caiu = Arc::new(AtomicBool::new(false));
        let (painel, busid) = match tipo {
            ParaJogos::Nenhum => return Err(t().erro_nenhum_controle.to_owned()),
            ParaJogos::Xbox360 => {
                let (aparelho, painel) = Xbox360::novo();
                servir(aparelho, Arc::clone(&parar), Arc::clone(&caiu))?;
                (Painel::Xbox(painel), xbox360::BUSID)
            }
            ParaJogos::DualSense => {
                let (aparelho, painel) = DualSense::novo(espelho);
                servir(aparelho, Arc::clone(&parar), Arc::clone(&caiu))?;
                (Painel::DualSense(painel), dualsense::BUSID)
            }
        };
        let porta = Arc::new(Mutex::new(None));
        let escondidos = Arc::new(Mutex::new(Escondidos::default()));
        let (envia, resultado) = mpsc::channel();
        let (porta_da_linha, escondidos_da_linha) = (Arc::clone(&porta), Arc::clone(&escondidos));
        thread::Builder::new()
            .name("dsr anexar".to_owned())
            .spawn(move || {
                let feito =
                    anexar(busid, &porta_da_linha).and_then(|()| esconder(&escondidos_da_linha));
                let _ = envia.send(feito);
            })
            .map_err(|e| com(t().erro_anexacao, &[&e]))?;
        Ok(Self {
            tipo,
            painel,
            parar,
            porta,
            escondidos,
            resultado,
            situacao: Situacao::Ligando,
            caiu,
        })
    }

    /// O Windows soltou o controle virtual sem o aplicativo pedir. Com o
    /// `--once` ele não volta sozinho: é preciso ligar outro.
    pub fn caiu(&self) -> bool {
        self.caiu.load(Ordering::Relaxed)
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
    let programa = usbip().ok_or(t().sem_usbip)?;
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
            let _ = rodar_ate(
                &programa,
                &["detach", "-p", &porta.to_string()],
                PRAZO_PARA_DESANEXAR,
            );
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

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_cai_o_aparelho_que_o_sistema_chegou_a_usar() {
        let caiu = Arc::new(AtomicBool::new(false));
        let (aparelho, _painel) = Xbox360::novo();
        let mut vigiado = Vigiado::novo(aparelho, Arc::clone(&caiu));
        // Uma conexão que só pediu a lista.
        vigiado.desconectado();
        assert!(!caiu.load(Ordering::Relaxed));
        // Uma que usou o aparelho e acabou.
        vigiado.em_uso = true;
        vigiado.desconectado();
        assert!(caiu.load(Ordering::Relaxed));
    }
}
