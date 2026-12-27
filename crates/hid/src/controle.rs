//! Achar, abrir e conversar com o controle pelo `hidapi`.
//!
//! A lógica que não depende do aparelho (qual entrada HID usar, em que ordem,
//! o que fazer com cada relatório) fica em funções pequenas, testadas sem
//! controle ligado.
//!
//! O `hidapi` espera sem limite pelo relatório de configuração: se o
//! controle desligar no meio da leitura, quem chamou ficaria parado para
//! sempre. Por isso essa leitura roda numa thread à parte, com prazo
//! ([`ESPERA_DA_CONFIGURACAO`]). Se o prazo vencer, a thread continua presa
//! segurando o aparelho, e o [`Controle`] passa a responder
//! [`Erro::Desconectado`] em tudo, sem travar quem chamou.

use std::ffi::CString;
use std::fmt;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

use ds_nucleo::calibracao::{self, Calibracao};
use ds_nucleo::entrada::{self, Entrada, ErroEntrada};
use ds_nucleo::haptica::Quadro;
use ds_nucleo::microfone::{self, BYTES_DO_PACOTE};
use ds_nucleo::saida::{self, Saida};
use ds_nucleo::som::{self, Destino};
use ds_nucleo::versao::{self, Versao};
use ds_nucleo::{
    ID_FABRICANTE, ID_PRODUTO_DUALSENSE, ID_PRODUTO_DUALSENSE_EDGE, NUMERO_DE_SERIE_DO_VIRTUAL,
    Transporte,
};
use hidapi::{BusType, DeviceInfo, HidApi, HidDevice};

/// Página de uso "Generic Desktop".
const PAGINA_GENERICA: u16 = 0x01;
/// Uso "Game Pad" na página genérica.
const USO_GAMEPAD: u16 = 0x05;
/// Prazo para o controle responder a um relatório de configuração. A
/// resposta normal leva milissegundos.
const ESPERA_DA_CONFIGURACAO: Duration = Duration::from_secs(3);
/// Intervalo mínimo entre duas tentativas de tirar o controle do modo
/// reduzido durante a leitura.
const INTERVALO_DA_RECALIBRACAO: Duration = Duration::from_secs(1);
/// Buffer de leitura de entrada: folga sobre o maior relatório do DualSense
/// (78 bytes no Bluetooth).
const TAMANHO_DO_BUFFER_DE_ENTRADA: usize = 256;
/// Maior relatório de estado guardado: o do Bluetooth.
const TAMANHO_DO_ULTIMO_ESTADO: usize = 78;
/// Tamanhos de buffer tentados para a calibração: o do relatório e, se o
/// sistema recusar, o do maior relatório de configuração do controle.
const TAMANHOS_DA_CALIBRACAO: [usize; 2] = [calibracao::TAMANHO, versao::TAMANHO];

/// O que chegou numa leitura.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Leitura {
    /// Estado do controle.
    Estado(Entrada),
    /// Um pacote Opus do microfone, por Bluetooth ([`ds_nucleo::microfone`]).
    /// Só chega com o microfone ligado no fluxo de som.
    Voz([u8; BYTES_DO_PACOTE]),
}

/// Problema na conversa com o controle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Erro {
    /// O sistema não deixou iniciar o HID.
    Iniciar(String),
    /// Não foi possível abrir o controle.
    Abrir(String),
    /// O controle sumiu (cabo tirado, Bluetooth caiu) ou a leitura/escrita falhou.
    Desconectado(String),
    /// O controle respondeu algo que o núcleo não aceitou.
    Protocolo(String),
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Iniciar(m) => write!(f, "não foi possível iniciar o HID: {m}"),
            Self::Abrir(m) => write!(f, "não foi possível abrir o controle: {m}"),
            Self::Desconectado(m) => write!(f, "o controle não respondeu: {m}"),
            Self::Protocolo(m) => write!(f, "resposta do controle não aceita: {m}"),
        }
    }
}

impl std::error::Error for Erro {}

/// Nome do produto pelo identificador.
fn nome_do_produto(id_do_produto: u16) -> &'static str {
    if id_do_produto == ID_PRODUTO_DUALSENSE_EDGE {
        "DualSense Edge"
    } else {
        "DualSense"
    }
}

/// Um DualSense encontrado, ainda não aberto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encontrado {
    /// Por onde o controle está ligado.
    pub transporte: Transporte,
    /// Identificador de produto: DualSense ou DualSense Edge.
    pub id_do_produto: u16,
    /// Número de série que o sistema informa, se informa.
    pub numero_de_serie: Option<String>,
    /// Caminho do sistema para abrir a entrada HID.
    caminho: CString,
}

impl Encontrado {
    /// "DualSense" ou "DualSense Edge".
    #[must_use]
    pub fn nome(&self) -> &'static str {
        nome_do_produto(self.id_do_produto)
    }
}

/// O que interessa de uma entrada HID do sistema, sem depender do `hidapi`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Descricao {
    id_do_fabricante: u16,
    id_do_produto: u16,
    pagina_de_uso: u16,
    uso: u16,
    /// `None` quando o barramento não é USB nem Bluetooth, ou é desconhecido.
    transporte: Option<Transporte>,
    numero_de_serie: Option<String>,
    caminho: CString,
}

impl Descricao {
    fn de(info: &DeviceInfo) -> Self {
        Self {
            id_do_fabricante: info.vendor_id(),
            id_do_produto: info.product_id(),
            pagina_de_uso: info.usage_page(),
            uso: info.usage(),
            transporte: transporte_do_barramento(info.bus_type()),
            numero_de_serie: info
                .serial_number()
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            caminho: info.path().to_owned(),
        }
    }
}

fn transporte_do_barramento(barramento: BusType) -> Option<Transporte> {
    match barramento {
        BusType::Usb => Some(Transporte::Usb),
        BusType::Bluetooth => Some(Transporte::Bluetooth),
        BusType::Unknown | BusType::I2c | BusType::Spi => None,
    }
}

fn eh_dualsense(d: &Descricao) -> bool {
    d.id_do_fabricante == ID_FABRICANTE
        && matches!(
            d.id_do_produto,
            ID_PRODUTO_DUALSENSE | ID_PRODUTO_DUALSENSE_EDGE
        )
}

/// É o DualSense de cabo virtual que o próprio DSR mostra aos jogos.
///
/// Ele continua no sistema quando o controle real cai do Bluetooth. Sem
/// deixá-lo de fora, a procura abria o virtual no lugar do real: a tela seguia
/// dizendo que havia controle, e o real, ao voltar, não era mais procurado.
fn eh_o_virtual(d: &Descricao) -> bool {
    d.numero_de_serie.as_deref() == Some(NUMERO_DE_SERIE_DO_VIRTUAL)
}

/// A entrada é a coleção de gamepad, ou o sistema não informa o uso (página
/// e uso zerados), caso em que ela é aceita.
fn uso_aceito(d: &Descricao) -> bool {
    (d.pagina_de_uso == PAGINA_GENERICA && d.uso == USO_GAMEPAD)
        || (d.pagina_de_uso == 0 && d.uso == 0)
}

/// Escolhe, entre as entradas HID do sistema, as que são um DualSense
/// utilizável, uma por caminho, com o USB antes do Bluetooth. Dentro de cada
/// transporte, fica a ordem do sistema.
///
/// Ficam de fora o controle virtual do próprio DSR ([`eh_o_virtual`]) e as
/// entradas com barramento desconhecido: sem ele não se sabe o formato dos
/// relatórios antes de ler um.
fn selecionar(descricoes: Vec<Descricao>) -> Vec<Encontrado> {
    let mut encontrados: Vec<Encontrado> = Vec::new();
    for d in descricoes {
        if !eh_dualsense(&d) || !uso_aceito(&d) || eh_o_virtual(&d) {
            continue;
        }
        let Some(transporte) = d.transporte else {
            continue;
        };
        if encontrados.iter().any(|e| e.caminho == d.caminho) {
            continue;
        }
        encontrados.push(Encontrado {
            transporte,
            id_do_produto: d.id_do_produto,
            numero_de_serie: d.numero_de_serie,
            caminho: d.caminho,
        });
    }
    // Ordenação estável: só o transporte decide.
    encontrados.sort_by_key(|e| match e.transporte {
        Transporte::Usb => 0u8,
        Transporte::Bluetooth => 1,
    });
    encontrados
}

/// Buffer para pedir um relatório de configuração: `tamanho` bytes (no
/// mínimo um), com o identificador no byte 0, como o `hidapi` pede.
fn buffer_de_configuracao(id: u8, tamanho: usize) -> Vec<u8> {
    let mut buffer = vec![0u8; tamanho.max(1)];
    if let Some(primeiro) = buffer.first_mut() {
        *primeiro = id;
    }
    buffer
}

/// A sequência de agora na saída do Bluetooth, de 0 a 15, e avança a
/// guardada. O estado e o som saem por acessos diferentes e dividem a mesma
/// contagem.
fn tomar_sequencia(sequencia: &AtomicU8) -> u8 {
    // 256 é múltiplo de 16: a volta do contador não quebra a contagem.
    sequencia.fetch_add(1, Ordering::Relaxed) % 16
}

/// O que fazer com um relatório de entrada já passado pelo núcleo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lido {
    /// Estado do controle.
    Estado(Entrada),
    /// Relatório reduzido: o controle precisa que a calibração seja lida.
    ModoReduzido,
    /// Áudio do microfone, no lugar do estado.
    Voz,
    /// Não serve (outro identificador, CRC errado): descarta em silêncio.
    Descartado,
}

fn classificar(resultado: Result<Entrada, ErroEntrada>) -> Lido {
    match resultado {
        Ok(estado) => Lido::Estado(estado),
        Err(ErroEntrada::ModoReduzido) => Lido::ModoReduzido,
        Err(ErroEntrada::AudioDoMicrofone) => Lido::Voz,
        Err(ErroEntrada::RelatorioDesconhecido | ErroEntrada::CrcInvalido) => Lido::Descartado,
    }
}

/// Já passou tempo bastante desde a última tentativa de recalibrar?
fn pode_recalibrar(ultima: Option<Instant>, agora: Instant) -> bool {
    ultima.is_none_or(|u| agora.saturating_duration_since(u) >= INTERVALO_DA_RECALIBRACAO)
}

/// Acesso ao HID do sistema. Uma instância por thread que fala com controles.
pub struct Hid {
    api: HidApi,
}

impl Hid {
    /// Inicia o HID do sistema.
    ///
    /// # Errors
    ///
    /// [`Erro::Iniciar`] quando o sistema recusa.
    pub fn novo() -> Result<Self, Erro> {
        HidApi::new()
            .map(|api| Self { api })
            .map_err(|e| Erro::Iniciar(e.to_string()))
    }

    /// Atualiza a lista do sistema e devolve os DualSense presentes, com o USB
    /// antes do Bluetooth.
    ///
    /// O mesmo controle aparece duas vezes, uma em cada transporte, quando o
    /// cabo está ligado com o Bluetooth ativo. Se a atualização falhar, a
    /// lista fica a que o sistema conseguiu montar (pode vir vazia).
    ///
    /// Só os aparelhos da Sony entram na lista. Pedir a lista inteira faz o
    /// sistema perguntar nome e número de série a cada teclado, mouse e fone
    /// do computador: medido no Windows com 21 entradas HID, 123 ms de espera
    /// por procura (uns 3 ms de CPU, o resto é cada aparelho respondendo),
    /// contra 0,3 ms pedindo só a Sony (issue 47). Quem procura uma vez por
    /// segundo não deve acordar todos os aparelhos do computador.
    pub fn procurar(&mut self) -> Vec<Encontrado> {
        // Falha aqui só quer dizer lista incompleta; quem chama tenta de novo.
        let _ = self.api.reset_devices();
        let _ = self.api.add_devices(ID_FABRICANTE, 0);
        selecionar(self.api.device_list().map(Descricao::de).collect())
    }

    /// Abre e prepara o controle.
    ///
    /// Lê a calibração nos dois transportes: no Bluetooth é ela que tira o
    /// controle do modo reduzido; no USB serve para ter os sensores
    /// calibrados. No Bluetooth, depois, manda a liberação da barra de luz,
    /// sem a qual o controle ignora a cor. Falha na calibração não impede
    /// abrir: [`Controle::calibracao`] fica `None`, e [`Controle::ler`] tenta
    /// de novo se o controle continuar no modo reduzido.
    ///
    /// # Errors
    ///
    /// [`Erro::Abrir`] quando o sistema não abre a entrada (outro programa
    /// pode estar com ela de forma exclusiva); [`Erro::Desconectado`] quando
    /// a liberação da barra de luz não pôde ser escrita.
    pub fn abrir(&self, encontrado: &Encontrado) -> Result<Controle, Erro> {
        let dispositivo = self
            .api
            .open_path(&encontrado.caminho)
            .map_err(|e| Erro::Abrir(e.to_string()))?;
        // O som tem um acesso só dele ([`CanalDeSom`]). Sem ele o controle
        // funciona; só o som não sai.
        let sequencia_de_saida = Arc::new(AtomicU8::new(0));
        let canal_de_som = (encontrado.transporte == Transporte::Bluetooth)
            .then(|| self.api.open_path(&encontrado.caminho).ok())
            .flatten()
            .map(|dispositivo| CanalDeSom {
                dispositivo: Arc::new(Mutex::new(dispositivo)),
                sequencia: Arc::clone(&sequencia_de_saida),
            });
        let mut controle = Controle {
            dispositivo: Arc::new(Mutex::new(dispositivo)),
            canal_de_som,
            transporte: encontrado.transporte,
            id_do_produto: encontrado.id_do_produto,
            calibracao: None,
            sequencia_de_saida,
            ultima_recalibracao: None,
            liberacao_pendente: false,
            ultimo_estado: [0; TAMANHO_DO_ULTIMO_ESTADO],
            tamanho_do_ultimo_estado: 0,
        };
        let leu = match controle.ler_calibracao() {
            Ok(calibracao) => {
                controle.calibracao = calibracao;
                true
            }
            Err(_) => false,
        };
        if controle.transporte == Transporte::Bluetooth {
            // Se o controle ainda está no modo reduzido, a liberação pode ser
            // ignorada: vai de novo quando ele sair (ver `ler`).
            controle.liberacao_pendente = !leu;
            controle.enviar(&Saida::nova().com_barra_de_luz_liberada())?;
        }
        Ok(controle)
    }
}

/// O caminho do som até o controle, pelo Bluetooth.
///
/// É um segundo acesso ao mesmo aparelho. O Bluetooth faz pausas, e uma
/// escrita às vezes fica presa por 50 a 100 ms: com o som num acesso à
/// parte, a leitura do controle não espera por ela.
#[derive(Clone)]
pub struct CanalDeSom {
    dispositivo: Arc<Mutex<HidDevice>>,
    sequencia: Arc<AtomicU8>,
}

impl CanalDeSom {
    /// Manda um quadro de som comprimido (relatório 0x36 de
    /// [`ds_nucleo::som`]), com um quadro de háptica, que pode ser de
    /// silêncio. Espera a escrita terminar.
    /// Com `microfone`, o relatório mantém o microfone ligado
    /// ([`ds_nucleo::microfone`]).
    ///
    /// A sequência é a dos outros relatórios de saída. O `contador` é de quem
    /// chama e avança de um em um a cada quadro.
    ///
    /// # Errors
    ///
    /// [`Erro::Desconectado`] quando a escrita falha.
    pub fn enviar(
        &self,
        contador: u8,
        haptica: &Quadro,
        destino: Destino,
        quadro: &[u8; som::BYTES_DO_QUADRO],
        microfone: bool,
    ) -> Result<(), Erro> {
        let dispositivo = self
            .dispositivo
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let relatorio = som::relatorio(
            tomar_sequencia(&self.sequencia),
            contador,
            haptica,
            destino,
            quadro,
            microfone,
            som::RESERVA,
        );
        dispositivo
            .write(&relatorio)
            .map(|_| ())
            .map_err(|e| Erro::Desconectado(format!("a escrita do som falhou: {e}")))
    }
}

/// Controle aberto e preparado.
pub struct Controle {
    /// O aparelho, dividido com a thread que lê relatórios de configuração.
    dispositivo: Arc<Mutex<HidDevice>>,
    /// O acesso do som, só no Bluetooth.
    canal_de_som: Option<CanalDeSom>,
    transporte: Transporte,
    id_do_produto: u16,
    calibracao: Option<Calibracao>,
    /// Contagem da saída no Bluetooth ([`tomar_sequencia`]).
    sequencia_de_saida: Arc<AtomicU8>,
    /// Quando foi a última tentativa de sair do modo reduzido em `ler`.
    ultima_recalibracao: Option<Instant>,
    /// A liberação da barra de luz foi enviada sem a calibração lida antes:
    /// manda de novo quando a leitura der certo.
    liberacao_pendente: bool,
    /// O último relatório de estado, como chegou (78 bytes no Bluetooth, 64
    /// no USB).
    ultimo_estado: [u8; TAMANHO_DO_ULTIMO_ESTADO],
    /// Quantos bytes de `ultimo_estado` valem.
    tamanho_do_ultimo_estado: usize,
}

impl Controle {
    /// Por onde o controle está ligado.
    #[must_use]
    pub fn transporte(&self) -> Transporte {
        self.transporte
    }

    /// Identificador de produto: DualSense ou DualSense Edge.
    #[must_use]
    pub fn id_do_produto(&self) -> u16 {
        self.id_do_produto
    }

    /// "DualSense" ou "DualSense Edge".
    #[must_use]
    pub fn nome(&self) -> &'static str {
        nome_do_produto(self.id_do_produto)
    }

    /// Calibração dos sensores, se foi lida e o núcleo aceitou.
    #[must_use]
    pub fn calibracao(&self) -> Option<&Calibracao> {
        self.calibracao.as_ref()
    }

    /// Espera até `espera_ms` por um relatório de entrada.
    ///
    /// `Ok(Some)` com o estado ou com um pacote de voz; `Ok(None)` se não
    /// chegou nada ou se o relatório não servia (modo reduzido, outro
    /// identificador, CRC errado). No modo reduzido, tenta de novo ler a
    /// calibração, no máximo uma vez por segundo, para tirar o controle dele.
    ///
    /// # Errors
    ///
    /// [`Erro::Desconectado`] quando a leitura falha.
    pub fn ler(&mut self, espera_ms: i32) -> Result<Option<Leitura>, Erro> {
        let mut buffer = [0u8; TAMANHO_DO_BUFFER_DE_ENTRADA];
        let n = {
            let dispositivo = travar(&self.dispositivo)?;
            dispositivo
                .read_timeout(&mut buffer, espera_ms)
                .map_err(|e| Erro::Desconectado(format!("a leitura falhou: {e}")))?
        };
        let Some(dados) = buffer.get(..n).filter(|d| !d.is_empty()) else {
            return Ok(None);
        };
        match classificar(entrada::interpretar(dados)) {
            Lido::Estado(estado) => {
                let n = dados.len().min(TAMANHO_DO_ULTIMO_ESTADO);
                self.ultimo_estado[..n].copy_from_slice(&dados[..n]);
                self.tamanho_do_ultimo_estado = n;
                Ok(Some(Leitura::Estado(estado)))
            }
            Lido::Voz => Ok(microfone::pacote(dados).map(|pacote| Leitura::Voz(*pacote))),
            Lido::Descartado => Ok(None),
            Lido::ModoReduzido => {
                self.sair_do_modo_reduzido();
                Ok(None)
            }
        }
    }

    /// Lê a calibração de novo, se já passou o intervalo, e manda a liberação
    /// da barra de luz se ela ficou pendente. Falha aqui não é erro de quem
    /// lê: a próxima tentativa vem no próximo relatório reduzido.
    fn sair_do_modo_reduzido(&mut self) {
        let agora = Instant::now();
        if !pode_recalibrar(self.ultima_recalibracao, agora) {
            return;
        }
        self.ultima_recalibracao = Some(agora);
        let Ok(calibracao) = self.ler_calibracao() else {
            return;
        };
        if calibracao.is_some() {
            self.calibracao = calibracao;
        }
        if self.liberacao_pendente
            && self
                .enviar(&Saida::nova().com_barra_de_luz_liberada())
                .is_ok()
        {
            self.liberacao_pendente = false;
        }
    }

    /// Monta o relatório para o transporte (sequência de 0 a 15 no
    /// Bluetooth) e escreve.
    ///
    /// # Errors
    ///
    /// [`Erro::Desconectado`] quando a escrita falha.
    pub fn enviar(&mut self, saida: &Saida) -> Result<(), Erro> {
        let dispositivo = travar(&self.dispositivo)?;
        let resultado = match self.transporte {
            Transporte::Usb => dispositivo.write(&saida.para_usb()),
            Transporte::Bluetooth => {
                let sequencia = tomar_sequencia(&self.sequencia_de_saida);
                dispositivo.write(&saida.para_bluetooth(sequencia))
            }
        };
        resultado
            .map(|_| ())
            .map_err(|e| Erro::Desconectado(format!("a escrita falhou: {e}")))
    }

    /// O acesso para mandar som, que pode ir para outra thread.
    ///
    /// # Errors
    ///
    /// [`Erro::Protocolo`] pelo cabo, onde o som é áudio comum do sistema;
    /// [`Erro::Abrir`] se o sistema não deixou abrir o segundo acesso.
    pub fn canal_de_som(&self) -> Result<CanalDeSom, Erro> {
        if self.transporte != Transporte::Bluetooth {
            return Err(Erro::Protocolo(
                "o som comprimido só vale pelo Bluetooth".to_owned(),
            ));
        }
        self.canal_de_som
            .clone()
            .ok_or_else(|| Erro::Abrir("o sistema recusou o acesso para o som".to_owned()))
    }

    /// O último relatório de estado lido, como chegou do controle. Vazio
    /// antes da primeira leitura.
    #[must_use]
    pub fn ultimo_estado(&self) -> &[u8] {
        &self.ultimo_estado[..self.tamanho_do_ultimo_estado]
    }

    /// Lê um relatório de recurso (configuração) do controle, com prazo.
    /// Devolve o buffer do tamanho pedido, com o identificador no primeiro
    /// byte. Pelo Bluetooth, os 4 últimos bytes do relatório são o CRC.
    ///
    /// # Errors
    ///
    /// [`Erro::Desconectado`] quando a leitura falha ou passa do prazo.
    pub fn ler_recurso(&self, id: u8, tamanho: usize) -> Result<Vec<u8>, Erro> {
        self.ler_configuracao(id, tamanho)
    }

    /// Manda ao controle um relatório de saída montado em outro lugar, pela
    /// parte comum aos dois transportes (ver [`ds_nucleo::saida`]). Serve para
    /// repassar o que um jogo mandou ao controle virtual.
    ///
    /// # Errors
    ///
    /// [`Erro::Desconectado`] quando a escrita falha.
    pub fn enviar_parte_comum(&mut self, comum: &[u8; saida::TAMANHO_COMUM]) -> Result<(), Erro> {
        let dispositivo = travar(&self.dispositivo)?;
        let resultado = match self.transporte {
            Transporte::Usb => dispositivo.write(&saida::usb_da_parte_comum(comum)),
            Transporte::Bluetooth => {
                let sequencia = tomar_sequencia(&self.sequencia_de_saida);
                dispositivo.write(&saida::bluetooth_da_parte_comum(comum, sequencia))
            }
        };
        resultado
            .map(|_| ())
            .map_err(|e| Erro::Desconectado(format!("a escrita falhou: {e}")))
    }

    /// Lê o relatório de versão (0x20).
    ///
    /// # Errors
    ///
    /// [`Erro::Desconectado`] quando a leitura falha ou passa do prazo;
    /// [`Erro::Protocolo`] quando o núcleo recusa o relatório.
    pub fn versao(&self) -> Result<Versao, Erro> {
        let dados = self.ler_configuracao(versao::ID_DO_RELATORIO, versao::TAMANHO)?;
        Versao::interpretar(&dados, self.transporte)
            .map_err(|e| Erro::Protocolo(format!("relatório de versão: {e:?}")))
    }

    /// Lê o relatório de calibração, tentando os tamanhos de buffer de
    /// [`TAMANHOS_DA_CALIBRACAO`].
    ///
    /// `Ok(None)` quando o controle respondeu (o que já o tira do modo
    /// reduzido) mas o núcleo recusou o conteúdo.
    fn ler_calibracao(&self) -> Result<Option<Calibracao>, Erro> {
        let mut ultimo_erro = None;
        for tamanho in TAMANHOS_DA_CALIBRACAO {
            match self.ler_configuracao(calibracao::ID_DO_RELATORIO, tamanho) {
                Ok(dados) => return Ok(Calibracao::interpretar(&dados, self.transporte).ok()),
                Err(e) => ultimo_erro = Some(e),
            }
        }
        Err(ultimo_erro.unwrap_or_else(|| Erro::Desconectado("calibração não lida".to_owned())))
    }

    /// Lê um relatório de configuração numa thread à parte, com prazo.
    /// Devolve o buffer inteiro, do tamanho pedido.
    fn ler_configuracao(&self, id: u8, tamanho: usize) -> Result<Vec<u8>, Erro> {
        // Confere antes se o aparelho está livre: se uma leitura anterior
        // ficou presa, não adianta abrir outra thread.
        drop(travar(&self.dispositivo)?);
        let dispositivo = Arc::clone(&self.dispositivo);
        let (envio, recebimento) = mpsc::channel();
        thread::Builder::new()
            .name(format!("ds-hid configuração 0x{id:02X}"))
            .spawn(move || {
                let mut buffer = buffer_de_configuracao(id, tamanho);
                let resultado = match dispositivo.lock() {
                    Ok(d) => d.get_feature_report(&mut buffer).map_err(|e| e.to_string()),
                    Err(_) => Err("o acesso ao controle ficou inválido".to_owned()),
                };
                // A trava já foi solta aqui: quem recebe pode usar o aparelho.
                // Se ninguém espera mais (prazo vencido), o envio falha e
                // tudo bem.
                let _ = envio.send(resultado.map(|_| buffer));
            })
            .map_err(|e| Erro::Desconectado(format!("thread de leitura não iniciou: {e}")))?;
        match recebimento.recv_timeout(ESPERA_DA_CONFIGURACAO) {
            Ok(Ok(buffer)) => Ok(buffer),
            Ok(Err(e)) => Err(Erro::Desconectado(format!(
                "relatório de configuração 0x{id:02X}: {e}"
            ))),
            Err(_) => Err(Erro::Desconectado(format!(
                "relatório de configuração 0x{id:02X} sem resposta em {} s",
                ESPERA_DA_CONFIGURACAO.as_secs()
            ))),
        }
    }
}

/// Pega o aparelho sem esperar. Ocupado quer dizer que uma leitura de
/// configuração ficou presa: o controle é tratado como desconectado.
fn travar(dispositivo: &Mutex<HidDevice>) -> Result<std::sync::MutexGuard<'_, HidDevice>, Erro> {
    match dispositivo.try_lock() {
        Ok(d) => Ok(d),
        Err(TryLockError::WouldBlock) => Err(Erro::Desconectado(
            "uma leitura de configuração ficou sem resposta".to_owned(),
        )),
        Err(TryLockError::Poisoned(_)) => Err(Erro::Desconectado(
            "o acesso ao controle ficou inválido".to_owned(),
        )),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn descricao(
        produto: u16,
        transporte: Option<Transporte>,
        uso: (u16, u16),
        caminho: &str,
    ) -> Descricao {
        Descricao {
            id_do_fabricante: ID_FABRICANTE,
            id_do_produto: produto,
            pagina_de_uso: uso.0,
            uso: uso.1,
            transporte,
            numero_de_serie: None,
            caminho: CString::new(caminho).unwrap(),
        }
    }

    const GAMEPAD: (u16, u16) = (PAGINA_GENERICA, USO_GAMEPAD);

    fn caminhos(lista: &[Encontrado]) -> Vec<&str> {
        lista.iter().map(|e| e.caminho.to_str().unwrap()).collect()
    }

    #[test]
    fn usb_vem_antes_do_bluetooth_mantendo_a_ordem_do_sistema() {
        let lista = selecionar(vec![
            descricao(
                ID_PRODUTO_DUALSENSE,
                Some(Transporte::Bluetooth),
                GAMEPAD,
                "bt1",
            ),
            descricao(ID_PRODUTO_DUALSENSE, Some(Transporte::Usb), GAMEPAD, "usb1"),
            descricao(
                ID_PRODUTO_DUALSENSE_EDGE,
                Some(Transporte::Bluetooth),
                GAMEPAD,
                "bt2",
            ),
            descricao(
                ID_PRODUTO_DUALSENSE_EDGE,
                Some(Transporte::Usb),
                GAMEPAD,
                "usb2",
            ),
        ]);
        assert_eq!(caminhos(&lista), ["usb1", "usb2", "bt1", "bt2"]);
        assert_eq!(lista[0].transporte, Transporte::Usb);
        assert_eq!(lista[2].transporte, Transporte::Bluetooth);
    }

    #[test]
    fn descarta_outros_aparelhos_usos_e_barramento_desconhecido() {
        let mut outro_fabricante =
            descricao(ID_PRODUTO_DUALSENSE, Some(Transporte::Usb), GAMEPAD, "a");
        outro_fabricante.id_do_fabricante = 0x045E;
        let lista = selecionar(vec![
            outro_fabricante,
            descricao(0x05C4, Some(Transporte::Usb), GAMEPAD, "ds4"),
            descricao(
                ID_PRODUTO_DUALSENSE,
                Some(Transporte::Usb),
                (0xFF00, 0x01),
                "fabricante",
            ),
            descricao(ID_PRODUTO_DUALSENSE, None, GAMEPAD, "desconhecido"),
            descricao(
                ID_PRODUTO_DUALSENSE,
                Some(Transporte::Usb),
                (0, 0),
                "sem uso",
            ),
        ]);
        assert_eq!(caminhos(&lista), ["sem uso"]);
    }

    /// O que o Windows lista em cada momento, com o controle virtual ligado:
    /// o real liga, desliga e volta, três vezes.
    #[test]
    fn ligar_desligar_e_religar_nunca_escolhe_o_controle_virtual() {
        let bluetooth = Some(Transporte::Bluetooth);
        let real = || descricao(ID_PRODUTO_DUALSENSE, bluetooth, GAMEPAD, "real");
        let o_virtual = || Descricao {
            numero_de_serie: Some(NUMERO_DE_SERIE_DO_VIRTUAL.to_owned()),
            ..descricao(
                ID_PRODUTO_DUALSENSE,
                Some(Transporte::Usb),
                GAMEPAD,
                "virtual",
            )
        };
        // O DSR aberto com o controle desligado, e o controle ligado depois.
        assert!(selecionar(Vec::new()).is_empty());
        assert_eq!(caminhos(&selecionar(vec![real()])), ["real"]);
        for _ in 0..3 {
            // Ligado: o virtual, que é USB, não passa na frente do real.
            assert_eq!(caminhos(&selecionar(vec![o_virtual(), real()])), ["real"]);
            // Desligado: só o virtual sobra, e isso é não ter controle.
            assert!(selecionar(vec![o_virtual()]).is_empty());
        }
    }

    #[test]
    fn o_dualsense_de_verdade_no_cabo_continua_valendo() {
        for serie in [None, Some("0123456789AB".to_owned())] {
            let no_cabo = Descricao {
                numero_de_serie: serie,
                ..descricao(ID_PRODUTO_DUALSENSE, Some(Transporte::Usb), GAMEPAD, "cabo")
            };
            assert_eq!(caminhos(&selecionar(vec![no_cabo])), ["cabo"]);
        }
    }

    #[test]
    fn um_por_caminho() {
        let lista = selecionar(vec![
            descricao(ID_PRODUTO_DUALSENSE, Some(Transporte::Usb), GAMEPAD, "x"),
            descricao(ID_PRODUTO_DUALSENSE, Some(Transporte::Usb), (0, 0), "x"),
        ]);
        assert_eq!(lista.len(), 1);
    }

    #[test]
    fn lista_vazia() {
        assert!(selecionar(Vec::new()).is_empty());
    }

    #[test]
    fn nome_do_produto_pelo_identificador() {
        let mut e = selecionar(vec![descricao(
            ID_PRODUTO_DUALSENSE,
            Some(Transporte::Usb),
            GAMEPAD,
            "x",
        )])
        .remove(0);
        assert_eq!(e.nome(), "DualSense");
        e.id_do_produto = ID_PRODUTO_DUALSENSE_EDGE;
        assert_eq!(e.nome(), "DualSense Edge");
    }

    #[test]
    fn buffer_de_configuracao_leva_o_identificador_no_primeiro_byte() {
        let b = buffer_de_configuracao(calibracao::ID_DO_RELATORIO, calibracao::TAMANHO);
        assert_eq!(b.len(), 41);
        assert_eq!(b[0], 0x05);
        assert!(b[1..].iter().all(|&x| x == 0));
        assert_eq!(buffer_de_configuracao(0x20, 0), [0x20]);
    }

    #[test]
    fn a_sequencia_vai_de_0_a_15_e_segue_na_volta_do_contador() {
        let sequencia = AtomicU8::new(250);
        let tomadas: Vec<u8> = (0..12).map(|_| tomar_sequencia(&sequencia)).collect();
        assert_eq!(tomadas, [10, 11, 12, 13, 14, 15, 0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn erros_de_entrada_viram_descarte_modo_reduzido_ou_voz() {
        assert_eq!(
            classificar(Err(ErroEntrada::ModoReduzido)),
            Lido::ModoReduzido
        );
        assert_eq!(classificar(Err(ErroEntrada::AudioDoMicrofone)), Lido::Voz);
        for erro in [ErroEntrada::RelatorioDesconhecido, ErroEntrada::CrcInvalido] {
            assert_eq!(classificar(Err(erro)), Lido::Descartado);
        }
    }

    #[test]
    fn relatorio_reduzido_do_bluetooth_pede_calibracao() {
        // Relatório 0x01 curto, como o controle manda recém-conectado.
        let curto = [0x01u8, 0x80, 0x80, 0x80, 0x80, 0x08, 0x00, 0x00, 0x00, 0x00];
        assert_eq!(
            classificar(entrada::interpretar(&curto)),
            Lido::ModoReduzido
        );
    }

    #[test]
    fn relatorio_completo_por_usb_vira_estado() {
        let mut usb = [0u8; entrada::TAMANHO_USB];
        usb[0] = 0x01;
        match classificar(entrada::interpretar(&usb)) {
            Lido::Estado(e) => assert_eq!(e.transporte, Transporte::Usb),
            outro => panic!("esperava estado, veio {outro:?}"),
        }
    }

    #[test]
    fn recalibracao_no_maximo_uma_vez_por_segundo() {
        let agora = Instant::now();
        assert!(pode_recalibrar(None, agora));
        assert!(!pode_recalibrar(Some(agora), agora));
        assert!(!pode_recalibrar(
            Some(agora),
            agora + Duration::from_millis(999)
        ));
        assert!(pode_recalibrar(Some(agora), agora + Duration::from_secs(1)));
        // Relógio que volta não trava nem libera antes da hora.
        assert!(!pode_recalibrar(
            Some(agora + Duration::from_secs(5)),
            agora
        ));
    }

    #[test]
    fn controle_pode_mudar_de_thread() {
        fn exige_send<T: Send>() {}
        exige_send::<Controle>();
        exige_send::<Encontrado>();
        exige_send::<Erro>();
    }

    #[test]
    fn mensagens_de_erro() {
        assert_eq!(
            Erro::Desconectado("cabo".to_owned()).to_string(),
            "o controle não respondeu: cabo"
        );
        assert_eq!(
            Erro::Abrir("ocupado".to_owned()).to_string(),
            "não foi possível abrir o controle: ocupado"
        );
    }
}
