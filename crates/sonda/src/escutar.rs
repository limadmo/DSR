//! Subcomando `escutar`: liga o microfone do controle por Bluetooth, capta
//! por alguns segundos, mede o nível e grava um arquivo WAV.
//!
//! É um experimento: o jeito de ligar e o formato do pacote vieram da
//! leitura de projetos de terceiros (fatos, sem código copiado) e ainda não
//! estão no núcleo. Por Bluetooth a voz chega em Opus, dentro de relatórios
//! de entrada 0x31 marcados como áudio do microfone.
//!
//! O microfone liga pelo bit 0 da máscara do sub-pacote de controle
//! ([`ds_nucleo::som::Fluxo::com_microfone`]). Em 10/12/2026, mandado uma vez só num relatório 0x32 (`91 01 03`), o bit
//! ligou o microfone, chegou um pacote de voz e o controle desligou (issue
//! 31). Por isso este comando manda o bit dentro do fluxo de som 0x36 de
//! [`ds_nucleo::som`], em silêncio, um relatório a cada 10,667 ms, enquanto
//! capta.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use ds_nucleo::Transporte;
use ds_nucleo::crc::{SEMENTE_ENTRADA, crc32_com_semente};
use ds_nucleo::entrada::{self, ErroEntrada};
use ds_nucleo::haptica::Quadro;
use ds_nucleo::saida::Saida;
use ds_nucleo::som::{Destino, Fluxo, NANOSSEGUNDOS_POR_QUADRO};
use opus::{Channels, Decoder};

use crate::dispositivo::{self, Controle, TAMANHO_DO_BUFFER_DE_ENTRADA};
use crate::falha::Falha;
use crate::formato;
use crate::tocar;

/// Arquivo gravado na pasta de onde a sonda foi chamada.
const ARQUIVO: &str = "escuta.wav";
/// Quadros sem o bit do microfone mandados ao terminar.
const QUADROS_DE_DESLIGAR: u32 = 6;
/// Relatório de entrada completo do Bluetooth.
const ID_DA_ENTRADA: u8 = 0x31;
/// Tamanho do relatório de entrada do Bluetooth.
const TAMANHO_DA_ENTRADA: usize = 78;
/// Valor dos 4 bits baixos do byte 1 quando o relatório traz voz.
const MARCA_DE_VOZ: u8 = 0x02;
/// Onde o pacote Opus começa e termina no relatório.
const INICIO_DA_VOZ: usize = 3;
const FIM_DA_VOZ: usize = TAMANHO_DA_ENTRADA - 4;
/// Amostras por segundo pedidas ao decodificador.
const AMOSTRAS_POR_SEGUNDO: u32 = 48_000;
/// Maior pacote Opus em amostras: 120 ms a 48 kHz.
const MAIOR_PACOTE: usize = 5760;

/// O pacote Opus de um relatório de entrada com voz, se for um.
fn voz(relatorio: &[u8]) -> Option<&[u8]> {
    if relatorio.len() < TAMANHO_DA_ENTRADA
        || relatorio.first() != Some(&ID_DA_ENTRADA)
        || relatorio.get(1).map(|b| b & 0x0F) != Some(MARCA_DE_VOZ)
    {
        return None;
    }
    relatorio.get(INICIO_DA_VOZ..FIM_DA_VOZ)
}

/// Confere o CRC de um relatório de entrada do Bluetooth.
fn crc_confere(relatorio: &[u8]) -> bool {
    let Some((conteudo, crc)) = relatorio
        .get(..TAMANHO_DA_ENTRADA)
        .and_then(|r| r.split_last_chunk::<4>())
    else {
        return false;
    };
    crc32_com_semente(SEMENTE_ENTRADA, conteudo) == u32::from_le_bytes(*crc)
}

/// Um arquivo WAV de um canal, 16 bits.
fn wav(amostras: &[i16], por_segundo: u32) -> Vec<u8> {
    let dados = (amostras.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + amostras.len() * 2);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + dados).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
    bytes.extend_from_slice(&1u16.to_le_bytes()); // um canal
    bytes.extend_from_slice(&por_segundo.to_le_bytes());
    bytes.extend_from_slice(&(por_segundo * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&dados.to_le_bytes());
    for amostra in amostras {
        bytes.extend_from_slice(&amostra.to_le_bytes());
    }
    bytes
}

/// Pico e valor eficaz de um trecho, em fração do máximo.
fn nivel(amostras: &[i16]) -> (f64, f64) {
    if amostras.is_empty() {
        return (0.0, 0.0);
    }
    let maximo = f64::from(i16::MAX);
    let pico = amostras
        .iter()
        .map(|a| f64::from(a.unsigned_abs()))
        .fold(0.0, f64::max);
    let soma: f64 = amostras.iter().map(|a| f64::from(*a).powi(2)).sum();
    (
        pico / maximo,
        (soma / amostras.len() as f64).sqrt() / maximo,
    )
}

/// O que a captação juntou.
#[derive(Default)]
struct Captacao {
    amostras: Vec<i16>,
    pacotes: u64,
    com_crc_errado: u64,
    recusados_pelo_opus: u64,
    primeiro_erro_do_opus: Option<String>,
    de_estado: u64,
    outros: u64,
    tamanhos: Vec<usize>,
    /// Relatórios 0x36 do fluxo mandados.
    enviados: u64,
    escritas_falhas: u64,
    primeiro_erro_de_escrita: Option<String>,
    /// A leitura falhou no meio (o controle caiu): o que veio antes fica.
    queda: Option<String>,
}

/// Manda o fluxo de som em silêncio, com o microfone ligado na máscara, e lê
/// relatórios até `fim`, separando voz de estado.
fn captar(controle: &Controle, fim: Instant) -> Result<Captacao, Falha> {
    let mut decodificador = Decoder::new(AMOSTRAS_POR_SEGUNDO, Channels::Mono)
        .map_err(|e| Falha::conferencia(format!("o Opus não criou o decodificador: {e}")))?;
    let mut codificador = tocar::codificador()?;
    let silencio = [0i16; tocar::VALORES_POR_QUADRO];
    let haptica = Quadro::silencio();
    let mut fluxo = Fluxo::novo(Destino::AltoFalante).com_microfone(true);
    let mut captacao = Captacao::default();
    let mut buffer = vec![0u8; TAMANHO_DO_BUFFER_DE_ENTRADA];
    let mut saida = vec![0i16; MAIOR_PACOTE];
    let inicio = Instant::now();
    loop {
        let agora = Instant::now();
        if agora >= fim {
            return Ok(captacao);
        }
        // O alvo sai do início, para o atraso de um envio não se somar.
        let alvo = inicio + Duration::from_nanos(NANOSSEGUNDOS_POR_QUADRO * captacao.enviados);
        if agora >= alvo {
            let som = tocar::comprimir(&mut codificador, &silencio)?;
            let relatorio = fluxo.proximo(&haptica, &som);
            if captacao.enviados == 0 {
                println!("primeiro relatório do fluxo (0x36, máscara com o bit do microfone):");
                formato::imprimir_hex("    ", &relatorio, 16);
            }
            if let Err(e) = controle.escrever(&relatorio) {
                captacao.escritas_falhas += 1;
                captacao.primeiro_erro_de_escrita.get_or_insert(e);
            }
            captacao.enviados += 1;
            continue;
        }
        let espera = i32::try_from((alvo.min(fim) - agora).as_millis()).unwrap_or(i32::MAX);
        let lidos = match controle.ler_entrada(&mut buffer, espera.max(1)) {
            Ok(lidos) => lidos,
            Err(e) => {
                captacao.queda = Some(e);
                return Ok(captacao);
            }
        };
        let relatorio = buffer.get(..lidos).unwrap_or(&[]);
        if relatorio.is_empty() {
            continue;
        }
        let Some(pacote) = voz(relatorio) else {
            match entrada::interpretar(relatorio) {
                Ok(_) => captacao.de_estado += 1,
                Err(ErroEntrada::AudioDoMicrofone) => captacao.outros += 1,
                Err(_) => captacao.outros += 1,
            }
            continue;
        };
        if captacao.pacotes == 0 {
            println!("primeiro relatório com voz ({lidos} bytes):");
            formato::imprimir_hex("    ", relatorio, relatorio.len().min(TAMANHO_DA_ENTRADA));
        }
        captacao.pacotes += 1;
        if !crc_confere(relatorio) {
            captacao.com_crc_errado += 1;
        }
        match decodificador.decode(pacote, &mut saida, false) {
            Ok(n) => {
                if !captacao.tamanhos.contains(&n) {
                    captacao.tamanhos.push(n);
                }
                captacao
                    .amostras
                    .extend_from_slice(saida.get(..n).unwrap_or(&[]));
            }
            Err(e) => {
                captacao.recusados_pelo_opus += 1;
                captacao.primeiro_erro_do_opus.get_or_insert(e.to_string());
            }
        }
    }
}

/// Manda alguns quadros do fluxo sem o bit do microfone, no mesmo ritmo.
fn desligar(controle: &Controle) -> Result<(), String> {
    let mut codificador = tocar::codificador().map_err(|e| format!("{e:?}"))?;
    let silencio = [0i16; tocar::VALORES_POR_QUADRO];
    let haptica = Quadro::silencio();
    let mut fluxo = Fluxo::novo(Destino::AltoFalante);
    for _ in 0..QUADROS_DE_DESLIGAR {
        let som = tocar::comprimir(&mut codificador, &silencio).map_err(|e| format!("{e:?}"))?;
        controle.escrever(&fluxo.proximo(&haptica, &som))?;
        thread::sleep(Duration::from_nanos(NANOSSEGUNDOS_POR_QUADRO));
    }
    Ok(())
}

/// Subcomando `escutar`.
pub(crate) fn executar(indice: Option<usize>, milissegundos: u64) -> Result<(), Falha> {
    let mut controle = dispositivo::abrir(indice)?;
    if controle.transporte != Transporte::Bluetooth {
        return Err(Falha::dispositivo(
            "escutar só vale por Bluetooth; por USB o microfone é áudio comum (use `audio ouvir`). Escolha a entrada Bluetooth com --indice",
        ));
    }
    controle.preparar_para_envio();
    controle.enviar(
        &Saida::nova().com_microfone_no_mudo(false),
        "microfone fora do mudo",
    )?;

    println!(
        "Captando por {milissegundos} ms, com o fluxo de som em silêncio rodando junto. Fale perto do controle."
    );
    let inicio = Instant::now();
    let captacao = captar(&controle, inicio + Duration::from_millis(milissegundos));
    let duracao = inicio.elapsed().as_secs_f64();

    // Desliga mesmo que a captação tenha falhado: alguns quadros do mesmo
    // fluxo, já sem o bit do microfone.
    let desligar = desligar(&controle);
    let captacao = captacao?;
    match desligar {
        Ok(()) => println!("Microfone desligado (fluxo sem o bit do microfone)."),
        Err(e) => println!("aviso: não mandou os quadros de desligar: {e}"),
    }

    println!(
        "fluxo: {} relatórios 0x36 enviados ({:.1} por segundo); {} escritas falharam",
        captacao.enviados,
        captacao.enviados as f64 / duracao,
        captacao.escritas_falhas
    );
    if let Some(e) = &captacao.primeiro_erro_de_escrita {
        println!("primeira escrita que falhou: {e}");
    }
    if let Some(e) = &captacao.queda {
        println!(
            "A LEITURA FALHOU depois de {duracao:.2} s: {e}. O que chegou antes segue abaixo."
        );
    }

    println!(
        "escutar: {} pacotes de voz em {duracao:.2} s ({:.1} por segundo); {} com CRC errado; {} recusados pelo Opus",
        captacao.pacotes,
        captacao.pacotes as f64 / duracao,
        captacao.com_crc_errado,
        captacao.recusados_pelo_opus
    );
    println!(
        "relatórios de estado no mesmo tempo: {} ({:.1} por segundo); outros: {}",
        captacao.de_estado,
        captacao.de_estado as f64 / duracao,
        captacao.outros
    );
    if let Some(e) = &captacao.primeiro_erro_do_opus {
        println!("primeiro erro do Opus: {e}");
    }
    if captacao.amostras.is_empty() {
        return Err(Falha::conferencia(
            "escutar: nenhuma amostra de voz chegou; o microfone não ligou com o bit na máscara do fluxo",
        ));
    }

    println!(
        "amostras por pacote: {:?}; {} amostras ao todo ({:.1} por segundo de relógio)",
        captacao.tamanhos,
        captacao.amostras.len(),
        captacao.amostras.len() as f64 / duracao
    );
    let (pico, eficaz) = nivel(&captacao.amostras);
    println!(
        "nível geral: pico {:.1}%, eficaz {:.2}%",
        pico * 100.0,
        eficaz * 100.0
    );
    let por_trecho = (AMOSTRAS_POR_SEGUNDO / 2) as usize;
    for (i, trecho) in captacao.amostras.chunks(por_trecho).enumerate() {
        let (pico, eficaz) = nivel(trecho);
        let barra = "#".repeat((eficaz * 400.0).round().min(60.0) as usize);
        println!(
            "  {:4.1} s  pico {:5.1}%  eficaz {:5.2}%  {barra}",
            i as f64 * 0.5,
            pico * 100.0,
            eficaz * 100.0
        );
    }

    let caminho = Path::new(ARQUIVO);
    fs::write(caminho, wav(&captacao.amostras, AMOSTRAS_POR_SEGUNDO))
        .map_err(|e| Falha::comunicacao(format!("escutar: não gravou {ARQUIVO}: {e}")))?;
    let completo = fs::canonicalize(caminho).unwrap_or_else(|_| caminho.to_path_buf());
    println!("Pronto. Gravado em {}.", completo.display());
    match captacao.queda {
        Some(e) => Err(Falha::comunicacao(format!(
            "escutar: o controle caiu depois de {duracao:.2} s, com {} relatórios enviados e {} pacotes de voz: {e}",
            captacao.enviados, captacao.pacotes
        ))),
        None => Ok(()),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_o_relatorio_marcado_como_voz_e_voz() {
        let mut r = [0u8; TAMANHO_DA_ENTRADA];
        r[0] = 0x31;
        r[1] = 0x52; // contador 5, marca 2
        r[3] = 0xD4;
        let pacote = voz(&r).unwrap();
        assert_eq!(pacote.len(), 71);
        assert_eq!(pacote[0], 0xD4);
        r[1] = 0x51; // marca 1: estado
        assert!(voz(&r).is_none());
        r[1] = 0x52;
        r[0] = 0x01;
        assert!(voz(&r).is_none());
        assert!(voz(&r[..40]).is_none());
    }

    #[test]
    fn o_crc_da_entrada_e_conferido() {
        let mut r = [0u8; TAMANHO_DA_ENTRADA];
        r[0] = 0x31;
        r[1] = 0x02;
        let crc = crc32_com_semente(SEMENTE_ENTRADA, &r[..74]);
        r[74..].copy_from_slice(&crc.to_le_bytes());
        assert!(crc_confere(&r));
        r[10] ^= 1;
        assert!(!crc_confere(&r));
    }

    #[test]
    fn o_wav_tem_cabecalho_de_um_canal_e_as_amostras() {
        let bytes = wav(&[1, -2, 300], 48_000);
        assert_eq!(bytes.len(), 44 + 6);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(bytes[4..8], 42u32.to_le_bytes());
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(bytes[22..24], 1u16.to_le_bytes());
        assert_eq!(bytes[24..28], 48_000u32.to_le_bytes());
        assert_eq!(bytes[40..44], 6u32.to_le_bytes());
        assert_eq!(bytes[44..], [1, 0, 0xFE, 0xFF, 0x2C, 0x01]);
    }

    #[test]
    fn o_nivel_mede_pico_e_valor_eficaz() {
        assert_eq!(nivel(&[]), (0.0, 0.0));
        let (pico, eficaz) = nivel(&[i16::MAX, -i16::MAX, i16::MAX, -i16::MAX]);
        assert!((pico - 1.0).abs() < 1e-9);
        assert!((eficaz - 1.0).abs() < 1e-9);
        let (pico, eficaz) = nivel(&[0, 0, 0, 16_384]);
        assert!((pico - 0.5).abs() < 1e-3);
        assert!((eficaz - 0.25).abs() < 1e-3);
    }
}
