//! Subcomando `tocar`: manda um tom ao alto-falante ou ao fone do controle,
//! por Bluetooth.
//!
//! O relatório é montado pelo núcleo (`ds_nucleo::som`). A sonda gera o tom,
//! comprime cada quadro em Opus, mantém o ritmo de envio e mostra o que
//! aconteceu. O tom no alto-falante foi conferido num DualSense real em
//! 10/12/2026. Com `--ambiente`, no lugar do tom vai um som sintetizado mais
//! rico, para ouvir como o controle toca som de verdade.

use std::f64::consts::{PI, TAU};
use std::thread;
use std::time::{Duration, Instant};

use ds_nucleo::Transporte;
use ds_nucleo::haptica::Quadro;
use ds_nucleo::saida::{Saida, SaidaDeAudio};
use ds_nucleo::som::{
    AMOSTRAS_POR_QUADRO, AMOSTRAS_POR_SEGUNDO, BITS_POR_SEGUNDO, BYTES_DO_QUADRO, CANAIS, Destino,
    Fluxo, NANOSSEGUNDOS_POR_QUADRO, TAMANHO,
};
use opus::{Application, Bitrate, Channels, Encoder};

use crate::dispositivo;
use crate::falha::Falha;
use crate::formato;

/// Volume pedido ao controle quando `--volume` não vem: o maior da faixa que
/// as fontes dão para o alto-falante (61 a 100).
pub(crate) const VOLUME_PADRAO: u8 = 100;
/// Pré-ganho do alto-falante que as fontes mandam junto com o volume.
const PRE_GANHO: u8 = 2;
/// Pico do tom: um quarto do máximo de uma amostra de 16 bits.
const PICO: f64 = 8192.0;
/// Quadros de silêncio antes do tom, para o controle formar folga.
const QUADROS_DE_FOLGA: u64 = 3;
/// Quadros de silêncio mandados no fim, para o controle parar.
const QUADROS_DE_SILENCIO: u64 = 4;
/// Amostras que o controle toca por segundo: um quadro de 480 amostras a cada
/// 32/3000 s. O tom é gerado nesse ritmo, e por isso dispensa reamostragem.
const AMOSTRAS_TOCADAS_POR_SEGUNDO: f64 = 45_000.0;
/// Amostras de um quadro, somando os canais.
pub(crate) const VALORES_POR_QUADRO: usize = AMOSTRAS_POR_QUADRO * CANAIS;
/// Pico do som ambiente, quando as três partes somam o máximo.
const PICO_DO_AMBIENTE: f64 = 14_000.0;
/// Notas do acorde do som ambiente: frequência e o ritmo, em hertz, em que
/// cada uma sobe e desce de volume.
const NOTAS_DO_AMBIENTE: [(f64, f64); 4] = [
    (329.63, 0.11),
    (440.0, 0.17),
    (554.37, 0.23),
    (659.25, 0.13),
];
/// Segundos entre um pio e o seguinte.
const INTERVALO_DOS_PIOS: f64 = 1.7;
/// Segundos de um pio.
const DURACAO_DO_PIO: f64 = 0.12;
/// Segundos em que o som ambiente sobe no começo e desce no fim.
const BORDA_DO_AMBIENTE: f64 = 0.4;

/// O que o subcomando `tocar` vai fazer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pedido {
    /// Para onde o som vai.
    pub(crate) destino: Destino,
    /// Por quanto tempo.
    pub(crate) milissegundos: u64,
    /// Frequência do tom.
    pub(crate) hertz: u64,
    /// Volume pedido ao controle.
    pub(crate) volume: u8,
    /// Reserva de som pedida ao controle ([`ds_nucleo::som::RESERVA`]).
    pub(crate) reserva: u8,
    /// Toca o som ambiente no lugar do tom.
    pub(crate) ambiente: bool,
}

/// Lê o nome do destino usado na linha de comando.
pub(crate) fn destino_do_nome(nome: &str) -> Option<Destino> {
    match nome {
        "alto-falante" => Some(Destino::AltoFalante),
        "ps5" => Some(Destino::FoneEAltoFalante),
        "fone" => Some(Destino::Fone),
        _ => None,
    }
}

/// Um quadro de seno contínuo, igual nos dois canais: `primeira` é o índice da
/// primeira amostra.
fn quadro_de_tom(hertz: u64, primeira: u64) -> [i16; VALORES_POR_QUADRO] {
    let mut valores = [0i16; VALORES_POR_QUADRO];
    let (pares, _) = valores.as_chunks_mut::<CANAIS>();
    for (i, par) in pares.iter_mut().enumerate() {
        let indice = primeira + i as u64;
        let fase = TAU * hertz as f64 * indice as f64 / AMOSTRAS_TOCADAS_POR_SEGUNDO;
        *par = [(PICO * fase.sin()).round() as i16; CANAIS];
    }
    valores
}

/// Som ambiente sintetizado: um acorde que respira, ruído filtrado em ondas,
/// como mar, e pios curtos. Igual nos dois canais.
struct Ambiente {
    indice: u64,
    total: u64,
    semente: u32,
    mar: f64,
}

impl Ambiente {
    /// Som de `total` amostras por canal.
    fn novo(total: u64) -> Self {
        Self {
            indice: 0,
            total,
            semente: 0x1234_5678,
            mar: 0.0,
        }
    }

    /// Ruído branco de -1 a 1, sempre a mesma sequência.
    fn ruido(&mut self) -> f64 {
        self.semente ^= self.semente << 13;
        self.semente ^= self.semente >> 17;
        self.semente ^= self.semente << 5;
        f64::from(self.semente) / f64::from(u32::MAX) * 2.0 - 1.0
    }

    /// A próxima amostra.
    fn amostra(&mut self) -> i16 {
        let t = self.indice as f64 / AMOSTRAS_TOCADAS_POR_SEGUNDO;

        let acorde = NOTAS_DO_AMBIENTE
            .iter()
            .map(|(hertz, ritmo)| (TAU * hertz * t).sin() * (0.5 + 0.5 * (TAU * ritmo * t).sin()))
            .sum::<f64>()
            / NOTAS_DO_AMBIENTE.len() as f64;

        // Ruído passado por um filtro que corta os agudos, em ondas de 5 s.
        self.mar += 0.3 * (self.ruido() - self.mar);
        let onda = 0.5 - 0.5 * (TAU * 0.2 * t).cos();
        let mar = (self.mar * 2.5 * onda).clamp(-1.0, 1.0);

        // Um pio é uma nota que sobe de 2200 a 3200 Hz.
        let no_pio = t % INTERVALO_DOS_PIOS;
        let pio = if no_pio < DURACAO_DO_PIO {
            let fase = TAU * (2200.0 * no_pio + 500.0 * no_pio * no_pio / DURACAO_DO_PIO);
            fase.sin() * (PI * no_pio / DURACAO_DO_PIO).sin()
        } else {
            0.0
        };

        let ate_a_borda = self.indice.min(self.total.saturating_sub(self.indice + 1));
        let ganho = (ate_a_borda as f64 / (BORDA_DO_AMBIENTE * AMOSTRAS_TOCADAS_POR_SEGUNDO))
            .clamp(0.0, 1.0);
        self.indice += 1;
        ((0.45 * acorde + 0.35 * mar + 0.20 * pio) * ganho * PICO_DO_AMBIENTE).round() as i16
    }

    /// O próximo quadro.
    fn quadro(&mut self) -> [i16; VALORES_POR_QUADRO] {
        let mut valores = [0i16; VALORES_POR_QUADRO];
        let (pares, _) = valores.as_chunks_mut::<CANAIS>();
        for par in pares {
            *par = [self.amostra(); CANAIS];
        }
        valores
    }
}

/// Codificador Opus com os ajustes que o controle espera: só CELT, 48 kHz, 2
/// canais, taxa constante.
pub(crate) fn codificador() -> Result<Encoder, Falha> {
    let erro = |e: opus::Error| Falha::conferencia(format!("o Opus recusou um ajuste: {e}"));
    let mut codificador = Encoder::new(
        AMOSTRAS_POR_SEGUNDO,
        Channels::Stereo,
        Application::LowDelay,
    )
    .map_err(erro)?;
    codificador
        .set_bitrate(Bitrate::Bits(BITS_POR_SEGUNDO))
        .map_err(erro)?;
    codificador.set_vbr(false).map_err(erro)?;
    Ok(codificador)
}

/// Comprime um quadro. Com a taxa constante, o resultado ocupa o quadro todo.
pub(crate) fn comprimir(
    codificador: &mut Encoder,
    valores: &[i16; VALORES_POR_QUADRO],
) -> Result<[u8; BYTES_DO_QUADRO], Falha> {
    let mut quadro = [0u8; BYTES_DO_QUADRO];
    let escritos = codificador
        .encode(valores, &mut quadro)
        .map_err(|e| Falha::conferencia(format!("o Opus não comprimiu o quadro: {e}")))?;
    if escritos == BYTES_DO_QUADRO {
        Ok(quadro)
    } else {
        Err(Falha::conferencia(format!(
            "o Opus devolveu {escritos} bytes; o controle espera {BYTES_DO_QUADRO}"
        )))
    }
}

/// O estado que liga o som no destino pedido.
fn estado_do_destino(destino: Destino, volume: u8) -> Saida {
    match destino {
        Destino::Fone => Saida::nova()
            .com_saida_de_audio(SaidaDeAudio::Fone)
            .com_volume_do_fone(volume),
        Destino::AltoFalante | Destino::FoneEAltoFalante => Saida::nova()
            .com_saida_de_audio(SaidaDeAudio::AltoFalante)
            .com_volume_do_alto_falante(volume)
            .com_pre_ganho_do_alto_falante(PRE_GANHO),
    }
}

/// Subcomando `tocar`.
pub(crate) fn executar(indice: Option<usize>, pedido: Pedido) -> Result<(), Falha> {
    let Pedido {
        destino,
        milissegundos,
        hertz,
        volume,
        reserva,
        ambiente,
    } = pedido;
    let mut controle = dispositivo::abrir(indice)?;
    if controle.transporte != Transporte::Bluetooth {
        return Err(Falha::dispositivo(
            "tocar só vale por Bluetooth; por USB o som é áudio comum (use `audio tom`). Escolha a entrada Bluetooth com --indice",
        ));
    }
    controle.preparar_para_envio();
    controle.enviar(
        &estado_do_destino(destino, volume),
        "caminho, volume e pré-ganho",
    )?;

    let por_quadro = AMOSTRAS_POR_QUADRO as u64;
    let periodo = Duration::from_nanos(NANOSSEGUNDOS_POR_QUADRO);
    let quadros_de_tom = (milissegundos * 1_000_000).div_ceil(NANOSSEGUNDOS_POR_QUADRO);
    let total = QUADROS_DE_FOLGA + quadros_de_tom + QUADROS_DE_SILENCIO;
    let o_que = if ambiente {
        "som ambiente".to_owned()
    } else {
        format!("tom de {hertz} Hz")
    };
    println!(
        "tocar: {destino:?} (sub-pacote 0x{:02X}), {o_que}, volume {volume}, reserva {reserva}, {quadros_de_tom} quadros de {por_quadro} amostras ({milissegundos} ms), um a cada {:.3} ms; Opus {}",
        destino.sub_pacote(),
        periodo.as_secs_f64() * 1000.0,
        opus::version()
    );

    let mut codificador = codificador()?;
    let mut som_ambiente = ambiente.then(|| Ambiente::novo(quadros_de_tom * por_quadro));
    let silencio = [0i16; VALORES_POR_QUADRO];
    let haptica = Quadro::silencio();
    let mut fluxo = Fluxo::novo(destino).com_reserva(reserva);
    let inicio = Instant::now();
    let mut maior_atraso = Duration::ZERO;
    let mut atrasados = 0u64;
    let mut falhas = 0u64;
    let mut primeiro_erro = None;
    for n in 0..total {
        let do_tom = n
            .checked_sub(QUADROS_DE_FOLGA)
            .filter(|k| *k < quadros_de_tom);
        let valores = do_tom.map_or(silencio, |k| match som_ambiente.as_mut() {
            Some(som_ambiente) => som_ambiente.quadro(),
            None => quadro_de_tom(hertz, k * por_quadro),
        });
        let som = comprimir(&mut codificador, &valores)?;
        let relatorio = fluxo.proximo(&haptica, &som);
        if do_tom == Some(0) {
            println!("primeiro relatório com som ({TAMANHO} bytes):");
            formato::imprimir_hex("    ", &relatorio, relatorio.len());
        }
        if let Err(e) = controle.escrever(&relatorio) {
            falhas += 1;
            primeiro_erro.get_or_insert(e);
        }

        // O alvo sai do início, não do envio anterior, para o atraso não acumular.
        let alvo = inicio + Duration::from_nanos(NANOSSEGUNDOS_POR_QUADRO * (n + 1));
        let agora = Instant::now();
        if agora >= alvo {
            atrasados += 1;
            maior_atraso = maior_atraso.max(agora - alvo);
        } else {
            thread::sleep(alvo - agora);
        }
    }
    let duracao = inicio.elapsed();

    println!(
        "tocar: {total} relatórios em {:.0} ms ({:.1} por segundo; o esperado é 93,8); {atrasados} saíram atrasados, o pior por {:.1} ms; {falhas} escritas falharam",
        duracao.as_secs_f64() * 1000.0,
        total as f64 / duracao.as_secs_f64(),
        maior_atraso.as_secs_f64() * 1000.0
    );
    if let Some(e) = primeiro_erro {
        return Err(Falha::comunicacao(format!(
            "tocar: {falhas} de {total} escritas falharam; a primeira: {e}"
        )));
    }
    println!("Pronto. Confira se saiu o {o_que} ({destino:?}) e se parou.");
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_tom_e_igual_nos_dois_canais_e_continuo_entre_quadros() {
        // A 450 Hz o período são 100 amostras: a 25 é o pico positivo.
        let primeiro = quadro_de_tom(450, 0);
        assert_eq!(primeiro[0], 0);
        assert_eq!(primeiro[25 * CANAIS], PICO as i16);
        assert_eq!(primeiro[75 * CANAIS], -(PICO as i16));
        let (pares, _) = primeiro.as_chunks::<CANAIS>();
        assert!(pares.iter().all(|par| par[0] == par[1]));
        // O segundo quadro começa na amostra 480, que equivale à 80 do período.
        let segundo = quadro_de_tom(450, AMOSTRAS_POR_QUADRO as u64);
        assert_eq!(segundo, quadro_de_tom(450, 80));
    }

    #[test]
    fn todo_quadro_comprimido_enche_os_200_bytes() {
        let mut codificador = codificador().unwrap();
        let silencio = comprimir(&mut codificador, &[0; VALORES_POR_QUADRO]).unwrap();
        // 0xF4: só CELT, banda cheia, 10 ms, 2 canais, um quadro por pacote.
        assert_eq!(silencio[0], 0xF4);
        for n in 0..20u64 {
            let quadro = quadro_de_tom(440, n * AMOSTRAS_POR_QUADRO as u64);
            let som = comprimir(&mut codificador, &quadro).unwrap();
            assert_eq!(som[0], 0xF4);
        }
    }

    #[test]
    fn o_comprimido_volta_a_ser_o_tom() {
        let mut codificador = codificador().unwrap();
        let mut decodificador = opus::Decoder::new(AMOSTRAS_POR_SEGUNDO, Channels::Stereo).unwrap();
        let mut pico = 0i16;
        for n in 0..20u64 {
            let quadro = quadro_de_tom(440, n * AMOSTRAS_POR_QUADRO as u64);
            let som = comprimir(&mut codificador, &quadro).unwrap();
            let mut volta = [0i16; VALORES_POR_QUADRO];
            let amostras = decodificador.decode(&som, &mut volta, false).unwrap();
            assert_eq!(amostras, AMOSTRAS_POR_QUADRO);
            // Os primeiros quadros ainda sobem; o pico é medido depois deles.
            if n >= 5 {
                pico = pico.max(volta.iter().copied().max().unwrap_or(0));
            }
        }
        // O pico volta perto do original, com folga para a compressão.
        assert!((6000..=10_500).contains(&pico), "pico {pico}");
    }

    #[test]
    fn o_som_ambiente_comeca_e_termina_em_silencio_e_nao_estoura() {
        let quadros = 400u64;
        let mut ambiente = Ambiente::novo(quadros * AMOSTRAS_POR_QUADRO as u64);
        let mut pico = 0i16;
        let mut ultimo = [0i16; VALORES_POR_QUADRO];
        for n in 0..quadros {
            ultimo = ambiente.quadro();
            if n == 0 {
                assert!(ultimo[0].abs() < 50, "começo {}", ultimo[0]);
            }
            let (pares, _) = ultimo.as_chunks::<CANAIS>();
            assert!(pares.iter().all(|par| par[0] == par[1]));
            pico = pico.max(ultimo.iter().map(|v| v.abs()).max().unwrap_or(0));
        }
        assert!(ultimo[VALORES_POR_QUADRO - 1].abs() < 50);
        // Soa de verdade e fica abaixo do pico previsto.
        assert!(
            (4000..=PICO_DO_AMBIENTE as i16).contains(&pico),
            "pico {pico}"
        );
    }

    #[test]
    fn o_som_ambiente_comprime_em_quadros_cheios() {
        let mut codificador = codificador().unwrap();
        let mut ambiente = Ambiente::novo(100 * AMOSTRAS_POR_QUADRO as u64);
        for _ in 0..100 {
            let som = comprimir(&mut codificador, &ambiente.quadro()).unwrap();
            assert_eq!(som[0], 0xF4);
        }
    }

    #[test]
    fn o_estado_liga_o_destino_pedido() {
        // Alto-falante: caminho 3, volume e pré-ganho.
        let alto_falante = estado_do_destino(Destino::AltoFalante, 100).para_bluetooth(0);
        assert_eq!(alto_falante[3], 0xA0);
        assert_eq!(alto_falante[4], 0x80);
        assert_eq!(alto_falante[3 + 5], 100);
        assert_eq!(alto_falante[3 + 7], 0x30);
        assert_eq!(alto_falante[3 + 37], 2);
        // Fone: caminho 0 e o volume do fone.
        let fone = estado_do_destino(Destino::Fone, 90).para_bluetooth(0);
        assert_eq!(fone[3], 0x90);
        assert_eq!(fone[3 + 4], 90);
        assert_eq!(fone[3 + 7], 0);
    }

    #[test]
    fn os_nomes_dos_destinos() {
        assert_eq!(destino_do_nome("alto-falante"), Some(Destino::AltoFalante));
        assert_eq!(destino_do_nome("ps5"), Some(Destino::FoneEAltoFalante));
        assert_eq!(destino_do_nome("fone"), Some(Destino::Fone));
        assert_eq!(destino_do_nome("caixa"), None);
    }
}
