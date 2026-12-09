//! Encontrar, escolher e abrir o controle pelo `hidapi`, e conversar com ele.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use ds_nucleo::calibracao;
use ds_nucleo::entrada::{self, ErroEntrada};
use ds_nucleo::saida::Saida;
use ds_nucleo::{ID_FABRICANTE, ID_PRODUTO_DUALSENSE, ID_PRODUTO_DUALSENSE_EDGE, Transporte};
use hidapi::{BusType, DeviceInfo, HidApi, HidDevice, MAX_REPORT_DESCRIPTOR_SIZE};

use crate::descritor::{self, Declarado, TipoDeRelatorio};
use crate::falha::{CODIGO_COMUNICACAO, Falha};
use crate::formato;

/// Página de uso "Generic Desktop".
const PAGINA_GENERICA: u16 = 0x01;
/// Uso "Game Pad" na página genérica.
const USO_GAMEPAD: u16 = 0x05;
/// Quanto esperar por um relatório de configuração antes de desistir.
const ESPERA_DA_CONFIGURACAO: Duration = Duration::from_secs(5);
/// Buffer de leitura de entrada: maior que qualquer relatório do DualSense.
pub(crate) const TAMANHO_DO_BUFFER_DE_ENTRADA: usize = 4096;

/// Controle aberto, com o transporte já decidido.
pub(crate) struct Controle {
    dispositivo: HidDevice,
    /// Por onde o controle está ligado.
    pub(crate) transporte: Transporte,
    /// Identificador de produto: DualSense ou DualSense Edge.
    pub(crate) id_do_produto: u16,
    /// Relatórios declarados no descritor. Vazio se o descritor não foi lido.
    pub(crate) declarados: Vec<Declarado>,
    /// Próxima sequência de saída no Bluetooth, de 0 a 15.
    sequencia_de_saida: u8,
}

fn iniciar_hidapi() -> Result<HidApi, Falha> {
    HidApi::new().map_err(|e| Falha::dispositivo(format!("não foi possível iniciar o hidapi: {e}")))
}

fn eh_dualsense(info: &DeviceInfo) -> bool {
    info.vendor_id() == ID_FABRICANTE
        && matches!(
            info.product_id(),
            ID_PRODUTO_DUALSENSE | ID_PRODUTO_DUALSENSE_EDGE
        )
}

fn eh_gamepad(info: &DeviceInfo) -> bool {
    info.usage_page() == PAGINA_GENERICA && info.usage() == USO_GAMEPAD
}

fn nome_do_barramento(barramento: BusType) -> &'static str {
    match barramento {
        BusType::Unknown => "desconhecido",
        BusType::Usb => "USB",
        BusType::Bluetooth => "Bluetooth",
        BusType::I2c => "I2C",
        BusType::Spi => "SPI",
    }
}

fn transporte_do_barramento(barramento: BusType) -> Option<Transporte> {
    match barramento {
        BusType::Usb => Some(Transporte::Usb),
        BusType::Bluetooth => Some(Transporte::Bluetooth),
        BusType::Unknown | BusType::I2c | BusType::Spi => None,
    }
}

fn nome_do_produto(id: u16) -> &'static str {
    match id {
        ID_PRODUTO_DUALSENSE => "DualSense",
        ID_PRODUTO_DUALSENSE_EDGE => "DualSense Edge",
        _ => "outro",
    }
}

fn candidatos(api: &HidApi) -> Vec<DeviceInfo> {
    api.device_list()
        .filter(|info| eh_dualsense(info))
        .cloned()
        .collect()
}

/// Qual entrada usar e por quê.
///
/// Um controle pode aparecer em mais de uma entrada (por exemplo, uma coleção
/// HID a mais, ou um controle virtual). A sonda prefere a coleção de gamepad
/// com barramento conhecido, porque é ela que entrega os relatórios de
/// entrada e cujo barramento diz o transporte.
fn escolher(candidatos: &[DeviceInfo]) -> Option<(usize, &'static str)> {
    if let Some(i) = candidatos
        .iter()
        .position(|c| eh_gamepad(c) && transporte_do_barramento(c.bus_type()).is_some())
    {
        return Some((
            i,
            "primeira entrada com uso de gamepad (página 0x01, uso 0x05) e barramento USB ou Bluetooth",
        ));
    }
    if let Some(i) = candidatos.iter().position(eh_gamepad) {
        return Some((
            i,
            "primeira entrada com uso de gamepad; o barramento é desconhecido e o transporte sai do primeiro relatório",
        ));
    }
    if candidatos.is_empty() {
        None
    } else {
        Some((
            0,
            "nenhuma entrada declara uso de gamepad; ficou a primeira da lista",
        ))
    }
}

fn imprimir_info(info: &DeviceInfo) {
    let nao_informado = "(não informado)";
    println!("  caminho: {}", info.path().to_string_lossy());
    println!(
        "  fabricante 0x{:04X}, produto 0x{:04X} ({}), versão 0x{:04X}",
        info.vendor_id(),
        info.product_id(),
        nome_do_produto(info.product_id()),
        info.release_number()
    );
    println!(
        "  nome do produto: {}",
        info.product_string().unwrap_or(nao_informado)
    );
    println!(
        "  nome do fabricante: {}",
        info.manufacturer_string().unwrap_or(nao_informado)
    );
    println!(
        "  número de série: {}",
        info.serial_number().unwrap_or(nao_informado)
    );
    let transporte = transporte_do_barramento(info.bus_type())
        .map_or_else(|| "a deduzir".to_owned(), |t| format!("{t:?}"));
    println!(
        "  barramento: {} (transporte {transporte})",
        nome_do_barramento(info.bus_type())
    );
    println!(
        "  uso: página 0x{:04X}, uso 0x{:04X}{}",
        info.usage_page(),
        info.usage(),
        if eh_gamepad(info) { " (gamepad)" } else { "" }
    );
    println!("  número da interface: {}", info.interface_number());
}

fn ler_descritor(dispositivo: &HidDevice) -> Result<Vec<Declarado>, String> {
    let mut buffer = vec![0u8; MAX_REPORT_DESCRIPTOR_SIZE];
    let n = dispositivo
        .get_report_descriptor(&mut buffer)
        .map_err(|e| e.to_string())?;
    buffer.truncate(n);
    descritor::interpretar(&buffer)
}

/// Subcomando `listar`.
pub(crate) fn listar() -> Result<(), Falha> {
    let api = iniciar_hidapi()?;
    let total = api.device_list().count();
    let lista = candidatos(&api);
    println!(
        "{total} entradas HID no sistema; {} do DualSense (fabricante 0x{ID_FABRICANTE:04X}, produto 0x{ID_PRODUTO_DUALSENSE:04X} ou 0x{ID_PRODUTO_DUALSENSE_EDGE:04X}).",
        lista.len()
    );
    for (i, info) in lista.iter().enumerate() {
        println!();
        println!("[{i}]");
        imprimir_info(info);
        match info.open_device(&api) {
            Ok(dispositivo) => match ler_descritor(&dispositivo) {
                Ok(declarados) => {
                    println!("  tamanhos declarados no descritor (com o byte de identificador):");
                    descritor::imprimir("    ", &declarados);
                }
                Err(e) => println!("  descritor não lido: {e}"),
            },
            Err(e) => println!("  não abriu para ler o descritor: {e}"),
        }
    }
    println!();
    match escolher(&lista) {
        Some((i, motivo)) => println!("A sonda usa a entrada [{i}]: {motivo}."),
        None => {
            println!(
                "Nenhum DualSense encontrado. Pareado não basta: no Bluetooth o controle precisa estar ligado e conectado (luz acesa); aperte o botão PS para acordá-lo."
            );
            println!("Entradas HID que o sistema mostra agora:");
            for info in api.device_list() {
                println!(
                    "  0x{:04X}:0x{:04X} {} página 0x{:04X} uso 0x{:04X} {}",
                    info.vendor_id(),
                    info.product_id(),
                    nome_do_barramento(info.bus_type()),
                    info.usage_page(),
                    info.usage(),
                    info.product_string().unwrap_or("")
                );
            }
        }
    }
    if lista.len() > 1 {
        println!("Para usar outra, passe --indice N.");
    }
    Ok(())
}

/// Encontra e abre o controle, e decide o transporte.
pub(crate) fn abrir(indice: Option<usize>) -> Result<Controle, Falha> {
    let api = iniciar_hidapi()?;
    let lista = candidatos(&api);
    if lista.is_empty() {
        return Err(Falha::dispositivo(
            "nenhum DualSense encontrado; no Bluetooth o controle precisa estar conectado, não só pareado (aperte o botão PS); rode `ds-sonda listar` para ver as entradas HID",
        ));
    }
    let (i, motivo) = match indice {
        Some(i) if i < lista.len() => (i, "escolhida com --indice"),
        Some(i) => {
            return Err(Falha::uso(format!(
                "--indice {i} não existe: há {} entradas (veja `ds-sonda listar`)",
                lista.len()
            )));
        }
        None => escolher(&lista)
            .ok_or_else(|| Falha::dispositivo("nenhuma entrada do DualSense para escolher"))?,
    };
    let Some(info) = lista.get(i) else {
        return Err(Falha::dispositivo(format!("entrada {i} sumiu da lista")));
    };
    println!("Entrada [{i}] de {}: {motivo}.", lista.len());
    imprimir_info(info);

    let dispositivo = info.open_device(&api).map_err(|e| {
        Falha::dispositivo(format!(
            "não foi possível abrir o controle: {e} (outro programa pode estar com ele aberto de forma exclusiva)"
        ))
    })?;

    let declarados = match ler_descritor(&dispositivo) {
        Ok(d) => d,
        Err(e) => {
            println!(
                "  aviso: descritor não lido ({e}); os tamanhos declarados ficam desconhecidos"
            );
            Vec::new()
        }
    };

    let transporte = match transporte_do_barramento(info.bus_type()) {
        Some(t) => t,
        None => {
            let t = deduzir_transporte(&dispositivo)?;
            println!("  transporte deduzido do primeiro relatório de entrada: {t:?}");
            t
        }
    };

    Ok(Controle {
        dispositivo,
        transporte,
        id_do_produto: info.product_id(),
        declarados,
        sequencia_de_saida: 0,
    })
}

/// Lê um relatório de entrada e pergunta ao núcleo de que transporte ele é.
fn deduzir_transporte(dispositivo: &HidDevice) -> Result<Transporte, Falha> {
    let mut buffer = vec![0u8; TAMANHO_DO_BUFFER_DE_ENTRADA];
    let limite = Instant::now() + Duration::from_secs(2);
    while Instant::now() < limite {
        let n = dispositivo
            .read_timeout(&mut buffer, 100)
            .map_err(|e| Falha::comunicacao(format!("a leitura de entrada falhou: {e}")))?;
        let Some(dados) = buffer.get(..n).filter(|d| !d.is_empty()) else {
            continue;
        };
        return match entrada::interpretar(dados) {
            Ok(e) => Ok(e.transporte),
            // O modo reduzido só existe no Bluetooth.
            Err(ErroEntrada::ModoReduzido) => Ok(Transporte::Bluetooth),
            Err(erro) => Err(Falha::dispositivo(format!(
                "barramento desconhecido e o primeiro relatório não diz o transporte ({erro:?}, {} bytes, começa com {})",
                dados.len(),
                formato::hex_corrido(dados.get(..8).unwrap_or(dados))
            ))),
        };
    }
    Err(Falha::comunicacao(
        "barramento desconhecido e nenhum relatório de entrada em 2 s para deduzir o transporte",
    ))
}

/// Roda `tarefa`; se ela não voltar em `espera`, encerra o processo com erro.
///
/// O `hidapi` espera sem limite pelo relatório de configuração. Se o controle
/// desligar no meio, a sonda ficaria parada para sempre.
fn com_vigia<T>(espera: Duration, descricao: &'static str, tarefa: impl FnOnce() -> T) -> T {
    let terminou = Arc::new(AtomicBool::new(false));
    let vigia = Arc::clone(&terminou);
    thread::spawn(move || {
        thread::sleep(espera);
        if !vigia.load(Ordering::SeqCst) {
            eprintln!(
                "erro: {descricao} não respondeu em {} s; o controle pode ter desligado",
                espera.as_secs()
            );
            std::process::exit(i32::from(CODIGO_COMUNICACAO));
        }
    });
    let resultado = tarefa();
    terminou.store(true, Ordering::SeqCst);
    resultado
}

impl Controle {
    /// Tamanho declarado de um relatório, em bytes com o identificador.
    pub(crate) fn declarado(&self, tipo: TipoDeRelatorio, id: u8) -> Option<usize> {
        descritor::tamanho_de(&self.declarados, tipo, id)
    }

    /// Maior relatório declarado do tipo: o tamanho de buffer do Windows.
    pub(crate) fn maior_declarado(&self, tipo: TipoDeRelatorio) -> Option<usize> {
        descritor::maior(&self.declarados, tipo)
    }

    /// Lê um relatório de configuração com um buffer de `tamanho` bytes.
    ///
    /// Devolve quantos bytes o `hidapi` disse que voltaram e o buffer
    /// inteiro, do tamanho pedido.
    ///
    /// # Errors
    ///
    /// A mensagem de erro do sistema.
    pub(crate) fn ler_configuracao(
        &self,
        id: u8,
        tamanho: usize,
    ) -> Result<(usize, Vec<u8>), String> {
        let mut buffer = vec![0u8; tamanho.max(1)];
        if let Some(primeiro) = buffer.first_mut() {
            *primeiro = id;
        }
        let n = com_vigia(
            ESPERA_DA_CONFIGURACAO,
            "o relatório de configuração",
            || self.dispositivo.get_feature_report(&mut buffer),
        )
        .map_err(|e| e.to_string())?;
        Ok((n, buffer))
    }

    /// Lê um relatório de entrada, esperando no máximo `espera_ms`. Zero bytes
    /// quer dizer que nada chegou nesse tempo.
    ///
    /// # Errors
    ///
    /// A mensagem de erro do sistema.
    pub(crate) fn ler_entrada(&self, buffer: &mut [u8], espera_ms: i32) -> Result<usize, String> {
        self.dispositivo
            .read_timeout(buffer, espera_ms)
            .map_err(|e| e.to_string())
    }

    /// No Bluetooth, lê a calibração para tirar o controle do modo reduzido
    /// antes de mandar relatórios de saída. No USB não faz nada.
    pub(crate) fn preparar_para_envio(&self) {
        if self.transporte != Transporte::Bluetooth {
            return;
        }
        let mut tamanhos = vec![calibracao::TAMANHO];
        if let Some(maior) = self.maior_declarado(TipoDeRelatorio::Configuracao) {
            tamanhos.push(maior);
        }
        for tamanho in tamanhos {
            match self.ler_configuracao(calibracao::ID_DO_RELATORIO, tamanho) {
                Ok((n, _)) => {
                    println!(
                        "Calibração lida antes do envio (buffer de {tamanho} bytes, hidapi devolveu {n})."
                    );
                    return;
                }
                Err(e) => {
                    println!("Leitura da calibração com buffer de {tamanho} bytes falhou: {e}")
                }
            }
        }
        println!(
            "aviso: a calibração não foi lida; o controle pode estar no modo reduzido e ignorar o envio"
        );
    }

    /// Escreve um relatório de saída já montado, sem passar pelo núcleo.
    /// Serve aos experimentos com formatos que o núcleo ainda não conhece.
    ///
    /// # Errors
    ///
    /// A mensagem de erro do sistema.
    pub(crate) fn escrever(&self, relatorio: &[u8]) -> Result<usize, String> {
        self.dispositivo.write(relatorio).map_err(|e| e.to_string())
    }

    /// Monta o relatório para o transporte do controle, mostra e envia.
    ///
    /// # Errors
    ///
    /// [`Falha::comunicacao`] com o erro do sistema.
    pub(crate) fn enviar(&mut self, saida: &Saida, rotulo: &str) -> Result<(), Falha> {
        let relatorio: Vec<u8> = match self.transporte {
            Transporte::Usb => saida.para_usb().to_vec(),
            Transporte::Bluetooth => {
                let sequencia = self.sequencia_de_saida;
                self.sequencia_de_saida = (sequencia + 1) % 16;
                println!("{rotulo}: sequência de saída {sequencia}");
                saida.para_bluetooth(sequencia).to_vec()
            }
        };
        println!(
            "{rotulo}: relatório {:?} de {} bytes:",
            self.transporte,
            relatorio.len()
        );
        formato::imprimir_hex("    ", &relatorio, relatorio.len());
        let escritos = self
            .dispositivo
            .write(&relatorio)
            .map_err(|e| Falha::comunicacao(format!("{rotulo}: a escrita falhou: {e}")))?;
        let buffer = self
            .maior_declarado(TipoDeRelatorio::Saida)
            .map_or_else(|| "desconhecido".to_owned(), |t| format!("{t} bytes"));
        println!(
            "{rotulo}: hidapi informou {escritos} bytes escritos (relatório de {} bytes; o hidapi completa com zeros até o maior relatório de saída declarado: {buffer}).",
            relatorio.len()
        );
        Ok(())
    }
}
