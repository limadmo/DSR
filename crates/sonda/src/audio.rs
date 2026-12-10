//! Subcomando `audio`: usa o dispositivo de áudio do DualSense, que só existe
//! com o controle ligado por USB.
//!
//! Por USB o controle é uma placa de som comum: quatro canais de saída e um
//! microfone. A sonda toca um tom num canal por vez, para descobrir o que
//! cada canal move, e capta o microfone, para medir se o mudo funciona. Nada
//! aqui passa pelo núcleo: é áudio do sistema, não relatório HID.
//!
//! Conferido num DualSense real em 09/12/2026: com o controle ligado por
//! Bluetooth e por cabo ao mesmo tempo, o microfone abriu mas não entregou
//! nenhuma amostra; só no cabo (desligado e religado com o cabo posto),
//! entregou.

use std::f64::consts::TAU;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Device, ErrorKind, FromSample, InputCallbackInfo, OutputCallbackInfo, Sample, SampleFormat,
    SizedSample, StreamConfig,
};

use crate::falha::Falha;

/// Trechos do nome pelo qual o Windows mostra o áudio do controle.
const NOMES_DO_CONTROLE: [&str; 2] = ["DualSense", "Wireless Controller"];
/// Pico do tom, numa escala em que 1 é o máximo.
const AMPLITUDE: f64 = 0.6;
/// Tempo de subida e de descida do tom, para ele não começar com um estalo.
const RAMPA: Duration = Duration::from_millis(10);
/// Sobra depois do tom, para o sistema esvaziar o que ficou na fila.
const SOBRA: Duration = Duration::from_millis(300);
/// Quanto esperar o sistema abrir o fluxo de áudio.
const ESPERA_PARA_ABRIR: Duration = Duration::from_secs(5);

/// O que o subcomando `audio` vai fazer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pedido {
    /// Mostra as saídas e as entradas de áudio do controle.
    Listar,
    /// Toca um tom num canal só da saída do controle.
    Tom {
        /// Canal, contado a partir de 1.
        canal: u16,
        /// Por quanto tempo.
        milissegundos: u64,
        /// Frequência do tom.
        hertz: u64,
    },
    /// Capta o microfone do controle e mede o nível.
    Ouvir {
        /// Por quanto tempo.
        milissegundos: u64,
    },
}

/// Erros que o fluxo de áudio avisou enquanto rodava.
///
/// Falta ou sobra de dados na fila (o sistema chama de "xrun") é contada à
/// parte: costuma acontecer uma vez, quando o fluxo começa, e não invalida a
/// medida. Qualquer outro erro fica guardado, o primeiro.
#[derive(Clone, Default)]
struct Avisos {
    falhas_na_fila: Arc<AtomicU64>,
    erro: Arc<Mutex<Option<String>>>,
}

impl Avisos {
    fn registrar(&self, erro: &cpal::Error) {
        if erro.kind() == ErrorKind::Xrun {
            self.falhas_na_fila.fetch_add(1, Ordering::Relaxed);
        } else {
            self.erro
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get_or_insert(erro.to_string());
        }
    }

    /// Mostra as falhas na fila e devolve o erro guardado, se houve.
    fn concluir(&self, fluxo: &str) -> Result<(), Falha> {
        let falhas = self.falhas_na_fila.load(Ordering::Relaxed);
        if falhas > 0 {
            println!("aviso: {falhas} falha(s) na fila de áudio do {fluxo}");
        }
        match self
            .erro
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            Some(e) => Err(Falha::comunicacao(format!("erro no {fluxo}: {e}"))),
            None => Ok(()),
        }
    }
}

fn falha_de_audio(o_que: &str, erro: &cpal::Error) -> Falha {
    Falha::comunicacao(format!("{o_que}: {erro}"))
}

fn nome(dispositivo: &Device) -> String {
    dispositivo
        .description()
        .map_or_else(|e| format!("(nome não lido: {e})"), |d| d.name().to_owned())
}

fn eh_do_controle(dispositivo: &Device) -> bool {
    let nome = nome(dispositivo);
    NOMES_DO_CONTROLE.iter().any(|trecho| nome.contains(trecho))
}

fn saida_do_controle() -> Result<Device, Falha> {
    cpal::default_host()
        .output_devices()
        .map_err(|e| falha_de_audio("não foi possível listar as saídas de áudio", &e))?
        .find(eh_do_controle)
        .ok_or_else(|| {
            Falha::dispositivo(
                "nenhuma saída de áudio do DualSense: ela só existe com o controle ligado por USB",
            )
        })
}

fn entrada_do_controle() -> Result<Device, Falha> {
    cpal::default_host()
        .input_devices()
        .map_err(|e| falha_de_audio("não foi possível listar as entradas de áudio", &e))?
        .find(eh_do_controle)
        .ok_or_else(|| {
            Falha::dispositivo(
                "nenhum microfone do DualSense: ele só existe com o controle ligado por USB",
            )
        })
}

/// Subcomando `audio`.
pub(crate) fn executar(pedido: Pedido) -> Result<(), Falha> {
    match pedido {
        Pedido::Listar => listar(),
        Pedido::Tom {
            canal,
            milissegundos,
            hertz,
        } => tocar(canal, milissegundos, hertz),
        Pedido::Ouvir { milissegundos } => ouvir(milissegundos),
    }
}

fn listar() -> Result<(), Falha> {
    let host = cpal::default_host();
    let saidas = host
        .output_devices()
        .map_err(|e| falha_de_audio("não foi possível listar as saídas de áudio", &e))?;
    let mut achou = false;
    for dispositivo in saidas.filter(eh_do_controle) {
        achou = true;
        match dispositivo.default_output_config() {
            Ok(c) => println!(
                "saída: {} | {} canais, {} Hz, amostras {}",
                nome(&dispositivo),
                c.channels(),
                c.sample_rate(),
                c.sample_format()
            ),
            Err(e) => println!("saída: {} | configuração não lida: {e}", nome(&dispositivo)),
        }
    }
    let entradas = host
        .input_devices()
        .map_err(|e| falha_de_audio("não foi possível listar as entradas de áudio", &e))?;
    for dispositivo in entradas.filter(eh_do_controle) {
        achou = true;
        match dispositivo.default_input_config() {
            Ok(c) => println!(
                "entrada: {} | {} canais, {} Hz, amostras {}",
                nome(&dispositivo),
                c.channels(),
                c.sample_rate(),
                c.sample_format()
            ),
            Err(e) => println!(
                "entrada: {} | configuração não lida: {e}",
                nome(&dispositivo)
            ),
        }
    }
    if achou {
        Ok(())
    } else {
        Err(Falha::dispositivo(
            "nenhum dispositivo de áudio do DualSense: ele só existe com o controle ligado por USB",
        ))
    }
}

/// Valor do tom na amostra `n`, de -[`AMPLITUDE`] a +[`AMPLITUDE`], com rampa
/// na subida e na descida. Fora do tom, zero.
fn amostra_do_tom(n: u64, total: u64, rampa: u64, hertz: u64, taxa: f64) -> f64 {
    if n >= total {
        return 0.0;
    }
    let ate_a_borda = n.min(total - 1 - n);
    let ganho = if rampa == 0 || ate_a_borda >= rampa {
        1.0
    } else {
        ate_a_borda as f64 / rampa as f64
    };
    ganho * AMPLITUDE * (TAU * hertz as f64 * n as f64 / taxa).sin()
}

fn tocar(canal: u16, milissegundos: u64, hertz: u64) -> Result<(), Falha> {
    let dispositivo = saida_do_controle()?;
    let suportada = dispositivo
        .default_output_config()
        .map_err(|e| falha_de_audio("a configuração da saída não foi lida", &e))?;
    println!(
        "saída: {} | {} canais, {} Hz, amostras {}",
        nome(&dispositivo),
        suportada.channels(),
        suportada.sample_rate(),
        suportada.sample_format()
    );
    if canal == 0 || canal > suportada.channels() {
        return Err(Falha::uso(format!(
            "canal {canal} não existe: a saída do controle tem {} canais",
            suportada.channels()
        )));
    }
    if hertz * 2 > u64::from(suportada.sample_rate()) {
        return Err(Falha::uso(format!(
            "{hertz} Hz passa da metade das {} amostras por segundo",
            suportada.sample_rate()
        )));
    }
    println!(
        "tom de {hertz} Hz no canal {canal}, por {milissegundos} ms, pico {AMPLITUDE} de 1; os outros canais ficam em silêncio"
    );
    let config = suportada.config();
    match suportada.sample_format() {
        SampleFormat::F32 => tocar_em::<f32>(&dispositivo, config, canal, milissegundos, hertz),
        SampleFormat::I16 => tocar_em::<i16>(&dispositivo, config, canal, milissegundos, hertz),
        SampleFormat::I32 => tocar_em::<i32>(&dispositivo, config, canal, milissegundos, hertz),
        outro => Err(Falha::dispositivo(format!(
            "a sonda não trata amostras {outro} na saída"
        ))),
    }
}

fn tocar_em<T>(
    dispositivo: &Device,
    config: StreamConfig,
    canal: u16,
    milissegundos: u64,
    hertz: u64,
) -> Result<(), Falha>
where
    T: SizedSample + FromSample<f32>,
{
    let canais = usize::from(config.channels);
    let do_canal = usize::from(canal - 1);
    let taxa = f64::from(config.sample_rate);
    let por_milissegundo = u64::from(config.sample_rate);
    let total = por_milissegundo * milissegundos / 1000;
    let rampa = por_milissegundo * RAMPA.as_millis() as u64 / 1000;

    // Quantas amostras do tom já foram entregues ao sistema, e o primeiro erro.
    let entregues = Arc::new(Mutex::new(0u64));
    let avisos = Avisos::default();
    let entregues_no_fluxo = Arc::clone(&entregues);
    let avisos_no_fluxo = avisos.clone();

    let mut n = 0u64;
    let fluxo = dispositivo
        .build_output_stream(
            config,
            move |dados: &mut [T], _: &OutputCallbackInfo| {
                for quadro in dados.chunks_mut(canais) {
                    let valor = amostra_do_tom(n, total, rampa, hertz, taxa);
                    n += 1;
                    for (i, amostra) in quadro.iter_mut().enumerate() {
                        let neste = if i == do_canal { valor as f32 } else { 0.0 };
                        *amostra = T::from_sample(neste);
                    }
                }
                *entregues_no_fluxo
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = n.min(total);
            },
            move |e| avisos_no_fluxo.registrar(&e),
            Some(ESPERA_PARA_ABRIR),
        )
        .map_err(|e| falha_de_audio("o fluxo de saída não abriu", &e))?;
    fluxo
        .play()
        .map_err(|e| falha_de_audio("o fluxo de saída não começou", &e))?;
    thread::sleep(Duration::from_millis(milissegundos) + SOBRA);
    drop(fluxo);

    let entregues = *entregues.lock().unwrap_or_else(PoisonError::into_inner);
    println!("áudio: {entregues} de {total} amostras do tom entregues ao sistema");
    avisos.concluir("fluxo de saída")?;
    if entregues < total {
        return Err(Falha::comunicacao(
            "o sistema não pediu o tom inteiro: o som pode ter saído cortado",
        ));
    }
    println!("Pronto. Confira o que o controle fez durante o tom.");
    Ok(())
}

/// O que a captação juntou.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Nivel {
    amostras: u64,
    soma_dos_quadrados: f64,
    pico: f64,
}

impl Nivel {
    fn somar(&mut self, valor: f64) {
        self.amostras += 1;
        self.soma_dos_quadrados += valor * valor;
        self.pico = self.pico.max(valor.abs());
    }

    /// Valor eficaz: a raiz da média dos quadrados.
    fn eficaz(&self) -> f64 {
        if self.amostras == 0 {
            0.0
        } else {
            (self.soma_dos_quadrados / self.amostras as f64).sqrt()
        }
    }
}

/// Nível em decibéis, com 0 dB no máximo que a amostra comporta.
fn em_decibeis(valor: f64) -> String {
    if valor <= 0.0 {
        "silêncio total".to_owned()
    } else {
        format!("{:.1} dB", 20.0 * valor.log10())
    }
}

fn ouvir(milissegundos: u64) -> Result<(), Falha> {
    let dispositivo = entrada_do_controle()?;
    let suportada = dispositivo
        .default_input_config()
        .map_err(|e| falha_de_audio("a configuração do microfone não foi lida", &e))?;
    println!(
        "entrada: {} | {} canais, {} Hz, amostras {}",
        nome(&dispositivo),
        suportada.channels(),
        suportada.sample_rate(),
        suportada.sample_format()
    );
    let config = suportada.config();
    match suportada.sample_format() {
        SampleFormat::F32 => ouvir_em::<f32>(&dispositivo, config, milissegundos),
        SampleFormat::I16 => ouvir_em::<i16>(&dispositivo, config, milissegundos),
        SampleFormat::I32 => ouvir_em::<i32>(&dispositivo, config, milissegundos),
        outro => Err(Falha::dispositivo(format!(
            "a sonda não trata amostras {outro} na entrada"
        ))),
    }
}

fn ouvir_em<T>(dispositivo: &Device, config: StreamConfig, milissegundos: u64) -> Result<(), Falha>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let nivel = Arc::new(Mutex::new(Nivel::default()));
    let avisos = Avisos::default();
    let nivel_no_fluxo = Arc::clone(&nivel);
    let avisos_no_fluxo = avisos.clone();

    let fluxo = dispositivo
        .build_input_stream(
            config,
            move |dados: &[T], _: &InputCallbackInfo| {
                let mut nivel = nivel_no_fluxo
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                for amostra in dados {
                    nivel.somar(f64::from(f32::from_sample(*amostra)));
                }
            },
            move |e| avisos_no_fluxo.registrar(&e),
            Some(ESPERA_PARA_ABRIR),
        )
        .map_err(|e| falha_de_audio("o fluxo do microfone não abriu", &e))?;
    fluxo
        .play()
        .map_err(|e| falha_de_audio("o fluxo do microfone não começou", &e))?;
    println!("captando o microfone do controle por {milissegundos} ms...");
    thread::sleep(Duration::from_millis(milissegundos));
    drop(fluxo);

    let nivel = *nivel.lock().unwrap_or_else(PoisonError::into_inner);
    println!(
        "microfone: {} amostras; pico {:.5} ({}); valor eficaz {:.5} ({})",
        nivel.amostras,
        nivel.pico,
        em_decibeis(nivel.pico),
        nivel.eficaz(),
        em_decibeis(nivel.eficaz())
    );
    avisos.concluir("fluxo do microfone")?;
    if nivel.amostras == 0 {
        return Err(Falha::comunicacao(
            "o sistema não entregou nenhuma amostra do microfone; se o controle também está \
             ligado por Bluetooth, desligue-o e ligue de novo com o cabo, para ficar só no USB",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_tom_sobe_em_rampa_fica_no_pico_e_acaba_em_zero() {
        // 48000 amostras por segundo, 1000 Hz: 48 amostras por ciclo.
        let (total, rampa, taxa) = (4800u64, 480u64, 48_000.0);
        let valor = |n| amostra_do_tom(n, total, rampa, 1000, taxa);
        assert_eq!(valor(0), 0.0);
        // No primeiro pico (amostra 12) a rampa está em 12 de 480.
        assert!((valor(12) - AMPLITUDE * 12.0 / 480.0).abs() < 1e-9);
        // No meio, pico cheio: a amostra 2412 é um quarto de ciclo depois de 2400.
        assert!((valor(2412) - AMPLITUDE).abs() < 1e-9);
        assert!((valor(2436) + AMPLITUDE).abs() < 1e-9);
        // Depois do fim, silêncio.
        assert_eq!(valor(total), 0.0);
        assert_eq!(valor(total + 1000), 0.0);
        // Nunca passa do pico.
        assert!((0..total).all(|n| valor(n).abs() <= AMPLITUDE + 1e-9));
    }

    #[test]
    fn o_nivel_mede_pico_e_valor_eficaz() {
        let mut nivel = Nivel::default();
        assert_eq!(nivel.eficaz(), 0.0);
        for valor in [0.5, -0.5, 0.5, -0.5] {
            nivel.somar(valor);
        }
        assert_eq!(nivel.amostras, 4);
        assert!((nivel.pico - 0.5).abs() < 1e-12);
        assert!((nivel.eficaz() - 0.5).abs() < 1e-12);
        assert_eq!(em_decibeis(0.0), "silêncio total");
        assert_eq!(em_decibeis(1.0), "0.0 dB");
        assert_eq!(em_decibeis(0.1), "-20.0 dB");
    }
}
