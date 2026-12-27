//! Som do PC e dos jogos no controle e medidor da voz do microfone, no
//! Windows: a captura da saída de som padrão (loopback) pelo cpal, que não
//! pede nenhuma instalação, a compressão e a descompressão pelo Opus, e a
//! Steam aberta lida no registro.
//!
//! A fila, o ritmo, o ganho e o resto da regra ficam em [`crate::som_do_pc`].

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Device, ErrorKind, FromSample, InputCallbackInfo, Sample, SampleFormat, SizedSample,
    StreamConfig,
};
use opus::{Application, Bitrate, Channels, Decoder, Encoder};

use ds_nucleo::haptica::Quadro as QuadroDeHaptica;
use ds_nucleo::microfone::{
    AMOSTRAS_POR_PACOTE, AMOSTRAS_POR_SEGUNDO as VOZ_POR_SEGUNDO, BYTES_DO_PACOTE,
};

use ds_nucleo::som::{
    AMOSTRAS_POR_QUADRO, AMOSTRAS_POR_SEGUNDO, BITS_POR_SEGUNDO, BYTES_DO_QUADRO, CANAIS,
};

use crate::idioma::{com, t};
use crate::som_do_pc::{
    CANAIS_DO_JOGO, Fila, LIMIAR_DE_SILENCIO, Parada, Pronto, QUADROS_ADIANTADOS,
    QUADROS_ATE_DORMIR, Ritmo, TAXA_DO_JOGO, amostras_do_jogo, ganho, haptica_do_jogo, misturar,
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
    fila: Arc<Mutex<Fila<1>>>,
    /// Problema avisado pelo sistema depois de aberta, que pede fechar.
    erro: Arc<Mutex<Option<Parada>>>,
    /// Identificação da saída captada.
    id: String,
}

impl Captura {
    fn abrir() -> Result<Self, String> {
        let (dispositivo, id) = saida_padrao().ok_or(t().erro_sem_saida)?;
        let suportada = dispositivo
            .default_output_config()
            .map_err(|e| com(t().erro_formato, &[&e]))?;
        let fila = Arc::new(Mutex::new(Fila::nova(suportada.sample_rate())));
        let erro = Arc::new(Mutex::new(None));
        let config = suportada.config();
        let fluxo = match suportada.sample_format() {
            SampleFormat::F32 => abrir_em::<f32>(&dispositivo, config, &fila, &erro),
            SampleFormat::I16 => abrir_em::<i16>(&dispositivo, config, &fila, &erro),
            SampleFormat::I32 => abrir_em::<i32>(&dispositivo, config, &fila, &erro),
            outro => Err(com(t().erro_amostras, &[&outro])),
        }?;
        fluxo
            .play()
            .map_err(|e| com(t().erro_captura_nao_comecou, &[&e]))?;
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
    fila: &Arc<Mutex<Fila<1>>>,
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
                    [soma / canais.min(2) as f32]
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
                    _ => Parada::Falha(com(t().erro_captura_parou, &[&e])),
                };
                travar(&erro).get_or_insert(parada);
            },
            Some(ESPERA_PARA_ABRIR),
        )
        .map_err(|e| com(t().erro_captura_nao_abriu, &[&e]))
}

/// O compressor, com os ajustes que o controle aceita (issue 29).
fn codificador() -> Result<Encoder, String> {
    let erro = |e: opus::Error| com(t().erro_opus_ajuste, &[&e]);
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
    /// O som que o jogo manda ao DualSense de cabo virtual, enquanto o jogo
    /// mantém a placa de som dele aberta.
    jogo: Option<Fila<CANAIS_DO_JOGO>>,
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
            jogo: None,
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

    /// Põe na fila o som que o jogo mandou. O `ganho` é o volume da placa de
    /// som virtual.
    pub fn por_do_jogo(&mut self, amostras: &[[i16; CANAIS_DO_JOGO]], ganho: f32) {
        self.jogo
            .get_or_insert_with(|| Fila::nova(TAXA_DO_JOGO))
            .por(amostras_do_jogo(amostras, ganho));
    }

    /// O jogo fechou a placa de som virtual: esquece o que restou.
    pub fn sem_jogo(&mut self) {
        self.jogo = None;
    }

    /// Há quadros sendo mandados agora.
    pub fn tocando(&self) -> bool {
        self.tocando
    }

    /// O próximo quadro que já está na hora de mandar. O `volume` é o do som
    /// do PC; o do jogo já veio aplicado ([`Self::por_do_jogo`]). `None` quando ainda não é hora ou quando o envio dorme. Com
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
    ) -> Result<Option<Pronto>, Parada> {
        self.conferir(agora)?;
        if !self.tocando {
            // As duas filas acordam: a que está em silêncio fica vazia.
            let do_pc = self
                .captura
                .as_ref()
                .is_some_and(|captura| travar(&captura.fila).acordar());
            let do_jogo = self.jogo.as_mut().is_some_and(Fila::acordar);
            if !(do_pc || do_jogo || continuo) {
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
        let mut pc = [[0.0f32]; AMOSTRAS_POR_QUADRO];
        let mut jogo = [[0.0f32; CANAIS_DO_JOGO]; AMOSTRAS_POR_QUADRO];
        if self.adiantados > 0 {
            self.adiantados -= 1;
        } else {
            // Sem amostras bastantes, o quadro sai em silêncio.
            if let Some(captura) = &self.captura {
                travar(&captura.fila).tirar(&mut pc);
            }
            if let Some(fila) = &mut self.jogo {
                fila.tirar_com_margem(&mut jogo);
            }
            if pico(&pc).max(pico(&jogo)) > LIMIAR_DE_SILENCIO {
                self.quadros_em_silencio = 0;
            } else {
                self.quadros_em_silencio += 1;
            }
            if !continuo && self.quadros_em_silencio > QUADROS_ATE_DORMIR {
                self.tocando = false;
                return Ok(None);
            }
        }
        let som = misturar(&pc, ganho(volume), &jogo);
        self.pronto(&som, haptica_do_jogo(&jogo)).map(Some)
    }

    /// Um quadro de silêncio fora do ritmo, para quem precisa mandar os
    /// últimos quadros ao fechar.
    ///
    /// # Errors
    ///
    /// O Opus não comprimiu.
    pub fn silencio(&mut self) -> Result<Pronto, Parada> {
        self.pronto(&[0.0; AMOSTRAS_POR_QUADRO], QuadroDeHaptica::silencio())
    }

    /// Comprime o som e avança o contador.
    fn pronto(
        &mut self,
        som: &[f32; AMOSTRAS_POR_QUADRO],
        haptica: QuadroDeHaptica,
    ) -> Result<Pronto, Parada> {
        let som = self.comprimir(som)?;
        let contador = self.contador;
        self.contador = contador.wrapping_add(1);
        Ok(Pronto {
            contador,
            som,
            haptica,
        })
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
    ) -> Result<[u8; BYTES_DO_QUADRO], Parada> {
        let mut valores = [0i16; AMOSTRAS_POR_QUADRO * CANAIS];
        for (par, amostra) in valores.as_chunks_mut::<CANAIS>().0.iter_mut().zip(quadro) {
            let valor = (amostra.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
            par.fill(valor);
        }
        let mut som = [0u8; BYTES_DO_QUADRO];
        let escritos = self
            .codificador
            .encode(&valores, &mut som)
            .map_err(|e| Parada::Falha(com(t().erro_opus_quadro, &[&e])))?;
        if escritos == BYTES_DO_QUADRO {
            Ok(som)
        } else {
            Err(Parada::Falha(com(
                t().erro_opus_bytes,
                &[&escritos, &BYTES_DO_QUADRO],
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
                .map_err(|e| com(t().erro_opus_decodificador, &[&e]))?,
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
