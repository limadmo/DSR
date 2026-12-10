//! Som do PC no alto-falante do controle e medidor da voz do microfone, pelo
//! Bluetooth (issues 30, 31 e 15).
//!
//! Com a chave ligada, o aplicativo capta o que sai na saída de som padrão
//! do sistema e manda ao controle, comprimido em Opus, dentro do relatório
//! 0x36 ([`ds_nucleo::som`]). Não há driver: o controle não aparece como
//! saída de som no sistema, e o som continua saindo também na saída do PC.
//!
//! O caminho de cada quadro:
//!
//! 1. A captura recebe blocos do sistema, mistura os canais em um só e põe
//!    as amostras na [`Fila`].
//! 2. A cada 10,667 ms o [`Ritmo`] libera um quadro. O controle toca 480
//!    amostras nesse tempo, ou seja, 45 000 por segundo, e o sistema entrega
//!    48 000 (ou outra taxa): a fila reamostra por interpolação linear.
//! 3. O Opus comprime o quadro nos 200 bytes que o controle espera.
//!
//! Sem som por [`QUADROS_ATE_DORMIR`] quadros, o envio para, para não gastar
//! bateria nem ocupar o Bluetooth à toa, e volta sozinho quando o PC toca
//! algo.
//!
//! O mesmo fluxo mantém o microfone ligado ([`ds_nucleo::microfone`]): com o
//! medidor ligado, o envio não dorme no silêncio, e sem o som do PC cada
//! quadro é silêncio. A [`Escuta`] descomprime a voz que volta, só para medir.
//!
//! Por ora só no Windows, onde a captura da saída (loopback) não pede
//! nenhuma instalação. Nos outros sistemas a [`Transmissao`] não abre.

#![cfg_attr(not(windows), allow(dead_code))]

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use ds_nucleo::som::{AMOSTRAS_POR_QUADRO, NANOSSEGUNDOS_POR_QUADRO};

/// Maior volume que a interface oferece.
pub const VOLUME_MAXIMO: u8 = 100;

/// Tempo entre dois quadros.
const PERIODO: Duration = Duration::from_nanos(NANOSSEGUNDOS_POR_QUADRO);
/// Quadros de silêncio mandados de uma vez ao começar. Deixam o controle
/// adiantado em relação ao relógio, para o som não falhar quando um envio
/// atrasa alguns milissegundos.
const QUADROS_ADIANTADOS: u32 = 2;
/// Atraso a partir do qual o que ficou para trás é abandonado, em quadros.
const ATRASO_MAXIMO_EM_QUADROS: u32 = 8;
/// Quadros que ficam na fila como margem: a captura entrega em blocos.
const QUADROS_DE_MARGEM: f64 = 2.0;
/// Quadros a partir dos quais a fila é cortada de volta à margem.
const QUADROS_NO_MAXIMO: f64 = 8.0;
/// Abaixo deste valor (de 0 a 1) a amostra conta como silêncio: -66 dB.
const LIMIAR_DE_SILENCIO: f32 = 0.0005;
/// Quadros seguidos de silêncio até o envio parar: uns 2 segundos.
const QUADROS_ATE_DORMIR: u32 = 188;

/// Por que a transmissão parou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parada {
    /// A saída de som padrão do sistema mudou: é só abrir de novo.
    Reabrir,
    /// Não deu para captar ou comprimir.
    Falha(String),
}

/// Amostras de entrada por amostra tocada, para uma captura a `taxa`
/// amostras por segundo.
fn passo_da_taxa(taxa: u32) -> f64 {
    let tocadas_por_segundo = AMOSTRAS_POR_QUADRO as f64 * 1e9 / NANOSSEGUNDOS_POR_QUADRO as f64;
    f64::from(taxa) / tocadas_por_segundo
}

/// Amostras captadas à espera de envio, já num canal só, com a reamostragem
/// para o ritmo do controle.
#[derive(Debug)]
struct Fila {
    amostras: VecDeque<f32>,
    /// Amostras de entrada por amostra de saída.
    passo: f64,
    /// Onde cai a próxima amostra de saída, de 0 a 1, depois da primeira
    /// amostra da fila.
    fase: f64,
    /// Amostras que ficam como margem ao acordar e ao cortar.
    margem: usize,
    /// Acima disto, a fila é cortada de volta à margem.
    maximo: usize,
}

impl Fila {
    fn nova(taxa: u32) -> Self {
        let passo = passo_da_taxa(taxa);
        let por_quadro = passo * AMOSTRAS_POR_QUADRO as f64;
        Self {
            amostras: VecDeque::new(),
            passo,
            fase: 0.0,
            margem: (por_quadro * QUADROS_DE_MARGEM) as usize,
            maximo: (por_quadro * QUADROS_NO_MAXIMO) as usize,
        }
    }

    /// Guarda as amostras novas. Se ninguém está tirando (envio dormindo ou
    /// atrasado), as mais velhas saem.
    fn por(&mut self, novas: impl Iterator<Item = f32>) {
        self.amostras.extend(novas);
        if self.amostras.len() > self.maximo {
            self.cortar();
        }
    }

    /// Deixa só as amostras mais novas, do tamanho da margem.
    fn cortar(&mut self) {
        let sobra = self.amostras.len().saturating_sub(self.margem);
        self.amostras.drain(..sobra);
        self.fase = 0.0;
    }

    /// Diz se há som na fila. Se houver, deixa só o trecho mais novo, para o
    /// envio começar sem atraso; se não, esvazia.
    fn acordar(&mut self) -> bool {
        let com_som = self.amostras.iter().any(|a| a.abs() > LIMIAR_DE_SILENCIO);
        if com_som {
            self.cortar();
        } else {
            self.amostras.clear();
            self.fase = 0.0;
        }
        com_som
    }

    /// Tira um quadro, reamostrado. `false` se faltam amostras: aí nada é
    /// tirado e o quadro fica como estava.
    fn tirar(&mut self, quadro: &mut [f32; AMOSTRAS_POR_QUADRO]) -> bool {
        let ultima = self.fase + (AMOSTRAS_POR_QUADRO - 1) as f64 * self.passo;
        if self.amostras.len() < ultima as usize + 2 {
            return false;
        }
        for (i, saida) in quadro.iter_mut().enumerate() {
            let posicao = self.fase + i as f64 * self.passo;
            let antes = posicao as usize;
            let entre = (posicao - antes as f64) as f32;
            let a = self.amostras.get(antes).copied().unwrap_or(0.0);
            let b = self.amostras.get(antes + 1).copied().unwrap_or(a);
            *saida = a + (b - a) * entre;
        }
        let fim = self.fase + AMOSTRAS_POR_QUADRO as f64 * self.passo;
        let consumidas = (fim as usize).min(self.amostras.len());
        self.fase = fim - fim.floor();
        self.amostras.drain(..consumidas);
        true
    }
}

/// Quando sai cada quadro.
#[derive(Debug, Clone, Copy)]
struct Ritmo {
    proximo: Instant,
}

impl Ritmo {
    /// Começa adiantado: os primeiros [`QUADROS_ADIANTADOS`] quadros e mais
    /// um já estão na hora.
    fn comecar(agora: Instant) -> Self {
        Self {
            proximo: agora
                .checked_sub(PERIODO * QUADROS_ADIANTADOS)
                .unwrap_or(agora),
        }
    }

    /// Diz se já é hora de mais um quadro e, se for, marca o seguinte. O
    /// alvo anda de período em período a partir do começo, para o atraso de
    /// um envio não se somar ao do outro. Depois de uma parada longa, o que
    /// ficou para trás é abandonado.
    fn na_hora(&mut self, agora: Instant) -> bool {
        if agora < self.proximo {
            return false;
        }
        if agora - self.proximo > PERIODO * ATRASO_MAXIMO_EM_QUADROS {
            self.proximo = agora;
        }
        self.proximo += PERIODO;
        true
    }
}

/// Maior valor absoluto do quadro.
fn pico(quadro: &[f32; AMOSTRAS_POR_QUADRO]) -> f32 {
    quadro.iter().fold(0.0, |maior, a| a.abs().max(maior))
}

/// Ganho, de 0 a 1, para o volume escolhido.
fn ganho(volume: u8) -> f32 {
    f32::from(volume.min(VOLUME_MAXIMO)) / f32::from(VOLUME_MAXIMO)
}

pub use sistema::{Escuta, Transmissao, steam_aberta};

#[cfg(windows)]
mod sistema {
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::time::{Duration, Instant};

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{
        Device, ErrorKind, FromSample, InputCallbackInfo, Sample, SampleFormat, SizedSample,
        StreamConfig,
    };
    use opus::{Application, Bitrate, Channels, Decoder, Encoder};

    use ds_nucleo::microfone::{
        AMOSTRAS_POR_PACOTE, AMOSTRAS_POR_SEGUNDO as VOZ_POR_SEGUNDO, BYTES_DO_PACOTE,
    };

    use ds_nucleo::som::{
        AMOSTRAS_POR_QUADRO, AMOSTRAS_POR_SEGUNDO, BITS_POR_SEGUNDO, BYTES_DO_QUADRO, CANAIS,
    };

    use super::{
        Fila, LIMIAR_DE_SILENCIO, Parada, QUADROS_ADIANTADOS, QUADROS_ATE_DORMIR, Ritmo, ganho,
        pico,
    };

    /// Prazo para o sistema abrir a captura.
    const ESPERA_PARA_ABRIR: Duration = Duration::from_secs(3);
    /// De quanto em quanto tempo se confere se a saída padrão mudou.
    const INTERVALO_DA_CONFERENCIA: Duration = Duration::from_secs(2);

    fn travar<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Identificação da saída de som padrão de agora.
    fn saida_padrao() -> Option<(Device, String)> {
        let dispositivo = cpal::default_host().default_output_device()?;
        let id = dispositivo.id().ok()?.to_string();
        Some((dispositivo, id))
    }

    /// A captura da saída de som padrão, aberta.
    struct Captura {
        /// Enquanto existir, o sistema segue entregando amostras.
        _fluxo: cpal::Stream,
        fila: Arc<Mutex<Fila>>,
        /// Problema avisado pelo sistema depois de aberta, que pede fechar.
        erro: Arc<Mutex<Option<Parada>>>,
        /// Identificação da saída captada.
        id: String,
    }

    impl Captura {
        fn abrir() -> Result<Self, String> {
            let (dispositivo, id) =
                saida_padrao().ok_or("o sistema não tem saída de som padrão")?;
            let suportada = dispositivo
                .default_output_config()
                .map_err(|e| format!("o formato da saída de som não foi lido: {e}"))?;
            let fila = Arc::new(Mutex::new(Fila::nova(suportada.sample_rate())));
            let erro = Arc::new(Mutex::new(None));
            let config = suportada.config();
            let fluxo = match suportada.sample_format() {
                SampleFormat::F32 => abrir_em::<f32>(&dispositivo, config, &fila, &erro),
                SampleFormat::I16 => abrir_em::<i16>(&dispositivo, config, &fila, &erro),
                SampleFormat::I32 => abrir_em::<i32>(&dispositivo, config, &fila, &erro),
                outro => Err(format!("amostras {outro} na saída de som não são tratadas")),
            }?;
            fluxo
                .play()
                .map_err(|e| format!("a captura do som do PC não começou: {e}"))?;
            Ok(Self {
                _fluxo: fluxo,
                fila,
                erro,
                id,
            })
        }
    }

    /// Abre a captura com amostras do tipo `T`. Cada bloco é misturado num
    /// canal só (a média dos dois primeiros) antes de ir para a fila.
    fn abrir_em<T>(
        dispositivo: &Device,
        config: StreamConfig,
        fila: &Arc<Mutex<Fila>>,
        erro: &Arc<Mutex<Option<Parada>>>,
    ) -> Result<cpal::Stream, String>
    where
        T: SizedSample,
        f32: FromSample<T>,
    {
        let canais = usize::from(config.channels).max(1);
        let fila = Arc::clone(fila);
        let erro = Arc::clone(erro);
        dispositivo
            .build_input_stream(
                config,
                move |dados: &[T], _: &InputCallbackInfo| {
                    let mono = dados.chunks_exact(canais).map(|bloco| {
                        let soma: f32 = bloco.iter().take(2).map(|a| f32::from_sample(*a)).sum();
                        soma / canais.min(2) as f32
                    });
                    travar(&fila).por(mono);
                },
                move |e| {
                    let parada = match e.kind() {
                        // Avisos: a captura segue valendo.
                        ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {
                            return;
                        }
                        ErrorKind::StreamInvalidated => Parada::Reabrir,
                        _ => Parada::Falha(format!("a captura do som do PC parou: {e}")),
                    };
                    travar(&erro).get_or_insert(parada);
                },
                Some(ESPERA_PARA_ABRIR),
            )
            .map_err(|e| format!("a captura do som do PC não abriu: {e}"))
    }

    /// O compressor, com os ajustes que o controle aceita (issue 29).
    fn codificador() -> Result<Encoder, String> {
        let erro = |e: opus::Error| format!("o Opus recusou um ajuste: {e}");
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

    /// O fluxo de som ao controle, do lado de cá: capta (se pedido), marca o
    /// ritmo e comprime. Quem manda os bytes ao controle é o serviço.
    ///
    /// Sem captura, cada quadro é silêncio: serve para manter o fluxo vivo
    /// enquanto o microfone está ligado ([`ds_nucleo::microfone`]).
    pub struct Transmissao {
        /// A saída de som padrão do Windows, se o som do PC foi pedido.
        captura: Option<Captura>,
        codificador: Encoder,
        ritmo: Ritmo,
        /// Contador do próximo quadro.
        contador: u8,
        /// Há quadros saindo; se não, o envio dorme até o PC tocar algo.
        tocando: bool,
        /// Quadros de silêncio que ainda saem antes do som, ao acordar.
        adiantados: u32,
        quadros_em_silencio: u32,
        proxima_conferencia: Instant,
    }

    impl Transmissao {
        /// Prepara o compressor e, com `captar`, abre a captura da saída de
        /// som padrão.
        ///
        /// # Errors
        ///
        /// O sistema não tem saída de som, não deixou captar, ou o Opus
        /// recusou os ajustes.
        pub fn abrir(agora: Instant, captar: bool) -> Result<Self, String> {
            Ok(Self {
                captura: if captar {
                    Some(Captura::abrir()?)
                } else {
                    None
                },
                codificador: codificador()?,
                ritmo: Ritmo::comecar(agora),
                contador: 0,
                tocando: false,
                adiantados: 0,
                quadros_em_silencio: 0,
                proxima_conferencia: agora + INTERVALO_DA_CONFERENCIA,
            })
        }

        /// Está captando o som do PC.
        pub fn captando(&self) -> bool {
            self.captura.is_some()
        }

        /// Há quadros sendo mandados agora.
        pub fn tocando(&self) -> bool {
            self.tocando
        }

        /// O próximo quadro que já está na hora de mandar, com o contador
        /// dele. `None` quando ainda não é hora ou quando o envio dorme. Com
        /// `continuo`, o envio nunca dorme: no silêncio, saem quadros de
        /// silêncio. Chame de novo até vir `None`.
        ///
        /// # Errors
        ///
        /// [`Parada`]: a transmissão não serve mais e deve ser aberta de
        /// novo.
        pub fn proximo_quadro(
            &mut self,
            agora: Instant,
            volume: u8,
            continuo: bool,
        ) -> Result<Option<(u8, [u8; BYTES_DO_QUADRO])>, Parada> {
            self.conferir(agora)?;
            if !self.tocando {
                let com_som = self
                    .captura
                    .as_ref()
                    .is_some_and(|captura| travar(&captura.fila).acordar());
                if !com_som && !continuo {
                    return Ok(None);
                }
                self.tocando = true;
                self.ritmo = Ritmo::comecar(agora);
                self.adiantados = QUADROS_ADIANTADOS;
                self.quadros_em_silencio = 0;
            }
            if !self.ritmo.na_hora(agora) {
                return Ok(None);
            }
            let mut quadro = [0.0f32; AMOSTRAS_POR_QUADRO];
            if self.adiantados > 0 {
                self.adiantados -= 1;
            } else {
                // Sem amostras bastantes, o quadro sai em silêncio.
                if let Some(captura) = &self.captura {
                    travar(&captura.fila).tirar(&mut quadro);
                }
                if pico(&quadro) > LIMIAR_DE_SILENCIO {
                    self.quadros_em_silencio = 0;
                } else {
                    self.quadros_em_silencio += 1;
                }
                if !continuo && self.quadros_em_silencio > QUADROS_ATE_DORMIR {
                    self.tocando = false;
                    return Ok(None);
                }
            }
            self.quadro(&quadro, ganho(volume)).map(Some)
        }

        /// Um quadro de silêncio fora do ritmo, para quem precisa mandar os
        /// últimos quadros ao fechar.
        ///
        /// # Errors
        ///
        /// O Opus não comprimiu.
        pub fn silencio(&mut self) -> Result<(u8, [u8; BYTES_DO_QUADRO]), Parada> {
            self.quadro(&[0.0; AMOSTRAS_POR_QUADRO], 0.0)
        }

        /// Comprime o quadro e avança o contador.
        fn quadro(
            &mut self,
            quadro: &[f32; AMOSTRAS_POR_QUADRO],
            ganho: f32,
        ) -> Result<(u8, [u8; BYTES_DO_QUADRO]), Parada> {
            let som = self.comprimir(quadro, ganho)?;
            let contador = self.contador;
            self.contador = contador.wrapping_add(1);
            Ok((contador, som))
        }

        /// Confere o que o sistema avisou e, de tempos em tempos, se a saída
        /// de som padrão ainda é a que está sendo captada.
        fn conferir(&mut self, agora: Instant) -> Result<(), Parada> {
            let Some(captura) = &self.captura else {
                return Ok(());
            };
            if let Some(parada) = travar(&captura.erro).take() {
                return Err(parada);
            }
            if agora >= self.proxima_conferencia {
                self.proxima_conferencia = agora + INTERVALO_DA_CONFERENCIA;
                if saida_padrao().is_none_or(|(_, id)| id != captura.id) {
                    return Err(Parada::Reabrir);
                }
            }
            Ok(())
        }

        /// Comprime o quadro, com o mesmo som nos dois canais. Com a taxa
        /// constante, o resultado ocupa os 200 bytes.
        fn comprimir(
            &mut self,
            quadro: &[f32; AMOSTRAS_POR_QUADRO],
            ganho: f32,
        ) -> Result<[u8; BYTES_DO_QUADRO], Parada> {
            let mut valores = [0i16; AMOSTRAS_POR_QUADRO * CANAIS];
            for (par, amostra) in valores.as_chunks_mut::<CANAIS>().0.iter_mut().zip(quadro) {
                let valor = ((amostra * ganho).clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
                par.fill(valor);
            }
            let mut som = [0u8; BYTES_DO_QUADRO];
            let escritos = self
                .codificador
                .encode(&valores, &mut som)
                .map_err(|e| Parada::Falha(format!("o Opus não comprimiu o quadro: {e}")))?;
            if escritos == BYTES_DO_QUADRO {
                Ok(som)
            } else {
                Err(Parada::Falha(format!(
                    "o Opus devolveu {escritos} bytes; o controle espera {BYTES_DO_QUADRO}"
                )))
            }
        }
    }

    /// Descomprime a voz do microfone do controle para medir o nível.
    pub struct Escuta {
        decodificador: Decoder,
        amostras: [i16; AMOSTRAS_POR_PACOTE],
    }

    impl Escuta {
        /// Prepara o decodificador.
        ///
        /// # Errors
        ///
        /// O Opus não criou o decodificador.
        pub fn nova() -> Result<Self, String> {
            Ok(Self {
                decodificador: Decoder::new(VOZ_POR_SEGUNDO, Channels::Mono)
                    .map_err(|e| format!("o Opus não criou o decodificador: {e}"))?,
                amostras: [0; AMOSTRAS_POR_PACOTE],
            })
        }

        /// O maior valor absoluto do pacote, de 0 a 1. `None` se o Opus
        /// recusou o pacote.
        pub fn pico(&mut self, pacote: &[u8; BYTES_DO_PACOTE]) -> Option<f32> {
            let n = self
                .decodificador
                .decode(pacote, &mut self.amostras, false)
                .ok()?;
            let maior = self
                .amostras
                .get(..n)?
                .iter()
                .map(|a| a.unsigned_abs())
                .max()
                .unwrap_or(0);
            Some(f32::from(maior) / f32::from(i16::MAX))
        }
    }

    /// A Steam está aberta: ela marca o processo no registro e zera ao sair.
    /// Com ela aberta, ligar o microfone derrubou o controle (issue 31).
    pub fn steam_aberta() -> bool {
        windows_registry::CURRENT_USER
            .open(r"Software\Valve\Steam\ActiveProcess")
            .and_then(|chave| chave.get_u32("pid"))
            .is_ok_and(|pid| pid != 0)
    }
}

#[cfg(not(windows))]
mod sistema {
    use std::time::Instant;

    use ds_nucleo::microfone::BYTES_DO_PACOTE;
    use ds_nucleo::som::BYTES_DO_QUADRO;

    use super::Parada;

    /// Fora do Windows o fluxo de som ainda não existe: nunca abre.
    pub struct Transmissao;

    impl Transmissao {
        /// Sempre falha, com o aviso de que ainda não há som neste sistema.
        ///
        /// # Errors
        ///
        /// Sempre.
        pub fn abrir(_agora: Instant, _captar: bool) -> Result<Self, String> {
            Err("por enquanto, o som pelo Bluetooth só existe no Windows".to_owned())
        }

        /// Nunca capta.
        pub fn captando(&self) -> bool {
            false
        }

        /// Nunca há som.
        pub fn tocando(&self) -> bool {
            false
        }

        /// Nunca há quadro.
        ///
        /// # Errors
        ///
        /// Nunca.
        pub fn proximo_quadro(
            &mut self,
            _agora: Instant,
            _volume: u8,
            _continuo: bool,
        ) -> Result<Option<(u8, [u8; BYTES_DO_QUADRO])>, Parada> {
            Ok(None)
        }

        /// Nunca há quadro.
        ///
        /// # Errors
        ///
        /// Sempre.
        pub fn silencio(&mut self) -> Result<(u8, [u8; BYTES_DO_QUADRO]), Parada> {
            Err(Parada::Falha("sem som neste sistema".to_owned()))
        }
    }

    /// Fora do Windows a voz não é descomprimida.
    pub struct Escuta;

    impl Escuta {
        /// Sempre falha.
        ///
        /// # Errors
        ///
        /// Sempre.
        pub fn nova() -> Result<Self, String> {
            Err("por enquanto, o medidor de voz só existe no Windows".to_owned())
        }

        /// Nunca há nível.
        pub fn pico(&mut self, _pacote: &[u8; BYTES_DO_PACOTE]) -> Option<f32> {
            None
        }
    }

    /// Fora do Windows não se sabe.
    pub fn steam_aberta() -> bool {
        false
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Fila a 48 kHz com `n` amostras de valor crescente: a amostra `i` vale
    /// `i`.
    fn fila_com_rampa(n: usize) -> Fila {
        let mut fila = Fila::nova(48_000);
        fila.maximo = usize::MAX;
        fila.por((0..n).map(|i| i as f32));
        fila
    }

    #[test]
    fn a_48_khz_cada_quadro_leva_512_amostras() {
        let passo = passo_da_taxa(48_000);
        assert!((passo * AMOSTRAS_POR_QUADRO as f64 - 512.0).abs() < 1e-3);
        // A 45 kHz o som já está no ritmo do controle.
        assert!((passo_da_taxa(45_000) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn tirar_reamostra_em_linha_reta_e_consome_o_que_usou() {
        let mut fila = fila_com_rampa(2000);
        let mut quadro = [0.0; AMOSTRAS_POR_QUADRO];
        assert!(fila.tirar(&mut quadro));
        // Numa rampa, a interpolação linear dá a posição exata.
        let passo = passo_da_taxa(48_000) as f32;
        for (i, valor) in quadro.iter().enumerate() {
            assert!((valor - i as f32 * passo).abs() < 0.01, "amostra {i}");
        }
        // Três quadros seguidos consomem 3 × 512 amostras, sem perder a fase.
        assert!(fila.tirar(&mut quadro));
        assert!(fila.tirar(&mut quadro));
        assert_eq!(fila.amostras.len(), 2000 - 1536);
        let primeira = quadro.first().copied().unwrap_or(f32::NAN);
        assert!((primeira - 1024.0).abs() < 0.01, "{primeira}");
    }

    #[test]
    fn sem_amostras_bastantes_nada_sai() {
        let mut fila = fila_com_rampa(500);
        let mut quadro = [7.0; AMOSTRAS_POR_QUADRO];
        assert!(!fila.tirar(&mut quadro));
        assert_eq!(fila.amostras.len(), 500);
        assert!(quadro.iter().all(|v| *v == 7.0));
    }

    #[test]
    fn acordar_so_com_som_e_guarda_o_trecho_mais_novo() {
        let mut fila = Fila::nova(48_000);
        fila.por(std::iter::repeat_n(0.0, 3000));
        assert!(!fila.acordar());
        assert!(fila.amostras.is_empty());

        fila.por(std::iter::repeat_n(0.0, 3000));
        fila.por(std::iter::once(0.5));
        assert!(fila.acordar());
        assert_eq!(fila.amostras.len(), fila.margem);
        assert_eq!(fila.amostras.back().copied(), Some(0.5));
    }

    #[test]
    fn a_fila_cheia_perde_as_amostras_mais_velhas() {
        let mut fila = Fila::nova(48_000);
        fila.por((0..10_000).map(|i| i as f32));
        assert_eq!(fila.amostras.len(), fila.margem);
        assert_eq!(fila.amostras.back().copied(), Some(9_999.0));
    }

    #[test]
    fn o_ritmo_comeca_adiantado_e_depois_segue_o_periodo() {
        let inicio = Instant::now() + Duration::from_secs(1);
        let mut ritmo = Ritmo::comecar(inicio);
        let de_uma_vez = (0..10).filter(|_| ritmo.na_hora(inicio)).count();
        assert_eq!(de_uma_vez as u32, QUADROS_ADIANTADOS + 1);
        // Em um segundo saem os quadros de um segundo: 93 ou 94.
        let mut quadros = 0;
        for milissegundo in 1..=1000 {
            let agora = inicio + Duration::from_millis(milissegundo);
            while ritmo.na_hora(agora) {
                quadros += 1;
            }
        }
        assert!((93..=94).contains(&quadros), "{quadros}");
    }

    #[test]
    fn depois_de_uma_parada_longa_o_ritmo_nao_despeja_quadros() {
        let inicio = Instant::now() + Duration::from_secs(1);
        let mut ritmo = Ritmo::comecar(inicio);
        while ritmo.na_hora(inicio) {}
        let depois = inicio + Duration::from_secs(3);
        let de_uma_vez = (0..1000).filter(|_| ritmo.na_hora(depois)).count();
        assert_eq!(de_uma_vez, 1);
    }

    #[test]
    fn ganho_e_pico() {
        assert_eq!(ganho(0), 0.0);
        assert_eq!(ganho(50), 0.5);
        assert_eq!(ganho(VOLUME_MAXIMO), 1.0);
        assert_eq!(ganho(255), 1.0);
        let mut quadro = [0.0; AMOSTRAS_POR_QUADRO];
        assert_eq!(pico(&quadro), 0.0);
        quadro[100] = -0.25;
        assert_eq!(pico(&quadro), 0.25);
    }
}
