//! Subcomando `haptica`: manda um tom aos atuadores de háptica por Bluetooth.
//!
//! O relatório é montado pelo núcleo (`ds_nucleo::haptica`). A sonda só gera
//! o tom, mantém o ritmo de envio e mostra o que aconteceu. Enquanto o tom
//! toca, ela pode também ler os relatórios de entrada ou mandar outros
//! comandos, para conferir se a háptica convive com o resto.

use std::f64::consts::TAU;
use std::thread;
use std::time::{Duration, Instant};

use ds_nucleo::Transporte;
use ds_nucleo::entrada::{self, Botoes, Direcional, Entrada, ErroEntrada};
use ds_nucleo::gatilho::EfeitoGatilho;
use ds_nucleo::haptica::{
    AMOSTRAS_POR_QUADRO, AMOSTRAS_POR_SEGUNDO, Amostra, Fluxo, NANOSSEGUNDOS_POR_QUADRO, Quadro,
    TAMANHO,
};
use ds_nucleo::saida::{Cor, Saida};

use crate::dispositivo::{self, Controle, TAMANHO_DO_BUFFER_DE_ENTRADA};
use crate::falha::Falha;
use crate::formato;

/// Pico do tom quando `--amplitude` não vem.
pub(crate) const AMPLITUDE_PADRAO: u8 = 100;
/// Maior pico aceito: o maior valor de uma amostra de 8 bits com sinal.
pub(crate) const AMPLITUDE_MAXIMA: u8 = 127;
/// Quadros de silêncio mandados no fim, para o controle parar.
const QUADROS_DE_SILENCIO: u64 = 4;

/// Qual atuador recebe o tom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lado {
    /// Os dois.
    Ambos,
    /// Só o da empunhadura esquerda.
    Esquerdo,
    /// Só o da empunhadura direita.
    Direito,
}

impl Lado {
    /// Lê o nome usado na linha de comando.
    pub(crate) fn do_nome(nome: &str) -> Option<Self> {
        match nome {
            "ambos" => Some(Self::Ambos),
            "esquerdo" => Some(Self::Esquerdo),
            "direito" => Some(Self::Direito),
            _ => None,
        }
    }
}

/// O que mais a sonda faz enquanto o tom toca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Junto {
    /// Só o tom.
    Nada,
    /// Lê os relatórios de entrada entre um envio e outro.
    Leitura,
    /// Manda cor e efeito de gatilho no meio do tom.
    Comandos,
}

/// O que o subcomando `haptica` vai fazer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pedido {
    /// Qual atuador recebe o tom.
    pub(crate) lado: Lado,
    /// Por quanto tempo.
    pub(crate) milissegundos: u64,
    /// Frequência do tom.
    pub(crate) hertz: u64,
    /// Pico do tom, de 1 a [`AMPLITUDE_MAXIMA`].
    pub(crate) amplitude: u8,
    /// Manda o estado neutro antes do tom.
    pub(crate) neutro: bool,
    /// O que mais acontece enquanto o tom toca.
    pub(crate) junto: Junto,
}

/// Um quadro de seno contínuo: `primeira` é o índice da primeira amostra.
fn quadro_de_tom(lado: Lado, hertz: u64, amplitude: u8, primeira: u64) -> Quadro {
    let mut amostras = [Amostra::SILENCIO; AMOSTRAS_POR_QUADRO];
    for (i, amostra) in amostras.iter_mut().enumerate() {
        let indice = primeira + i as u64;
        let fase = TAU * hertz as f64 * indice as f64 / f64::from(AMOSTRAS_POR_SEGUNDO);
        let valor = (f64::from(amplitude) * fase.sin()).round() as i8;
        if lado != Lado::Direito {
            amostra.esquerda = valor;
        }
        if lado != Lado::Esquerdo {
            amostra.direita = valor;
        }
    }
    Quadro::novo(amostras)
}

/// Quantos relatórios se perderam entre dois valores seguidos do contador do
/// Bluetooth, que vai de 0 a 15. `None` quando o contador não andou.
fn perdidos_entre(antes: u8, agora: u8) -> Option<u64> {
    match agora.wrapping_sub(antes) & 0x0F {
        0 => None,
        passo => Some(u64::from(passo - 1)),
    }
}

/// O que a leitura feita durante o tom juntou.
struct Leitura {
    buffer: Vec<u8>,
    lidos: u64,
    recusados: u64,
    passos: u64,
    parados: u64,
    perdidos: u64,
    contador: Option<u8>,
    visivel: Option<(Botoes, Direcional)>,
    erro: Option<String>,
}

impl Leitura {
    fn nova() -> Self {
        Self {
            buffer: vec![0; TAMANHO_DO_BUFFER_DE_ENTRADA],
            lidos: 0,
            recusados: 0,
            passos: 0,
            parados: 0,
            perdidos: 0,
            contador: None,
            visivel: None,
            erro: None,
        }
    }

    /// Lê relatórios de entrada até `alvo`.
    fn ler_ate(&mut self, controle: &Controle, alvo: Instant, inicio: Instant) {
        loop {
            let agora = Instant::now();
            if agora >= alvo {
                return;
            }
            let espera_ms = i32::try_from((alvo - agora).as_millis()).unwrap_or(i32::MAX);
            match controle.ler_entrada(&mut self.buffer, espera_ms) {
                // Com menos de 1 ms de espera a leitura volta na hora.
                Ok(0) => std::hint::spin_loop(),
                Ok(n) => {
                    let resultado = entrada::interpretar(self.buffer.get(..n).unwrap_or(&[]));
                    self.registrar(resultado, inicio.elapsed());
                }
                Err(e) => {
                    self.erro.get_or_insert(e);
                    thread::sleep(alvo.saturating_duration_since(Instant::now()));
                    return;
                }
            }
        }
    }

    fn registrar(&mut self, resultado: Result<Entrada, ErroEntrada>, instante: Duration) {
        let Ok(e) = resultado else {
            self.recusados += 1;
            return;
        };
        self.lidos += 1;
        if let (Some(antes), Some(agora)) = (self.contador, e.contador_do_bluetooth) {
            self.passos += 1;
            match perdidos_entre(antes, agora) {
                None => self.parados += 1,
                Some(perdidos) => self.perdidos += perdidos,
            }
        }
        self.contador = e.contador_do_bluetooth;

        let visivel = (e.botoes, e.direcional);
        if self.visivel != Some(visivel) {
            // O primeiro estado não é mudança.
            if self.visivel.is_some() {
                println!(
                    "[{:7.3} s] botões: {} | direcional: {:?}",
                    instante.as_secs_f64(),
                    formato::botoes_pressionados(e.botoes),
                    e.direcional
                );
            }
            self.visivel = Some(visivel);
        }
    }

    fn resumir(&self, duracao: Duration) {
        println!(
            "leitura durante o tom: {} relatórios em {:.2} s ({:.1} por segundo); {} recusados pelo núcleo",
            self.lidos,
            duracao.as_secs_f64(),
            self.lidos as f64 / duracao.as_secs_f64(),
            self.recusados
        );
        println!(
            "contador do Bluetooth: {} passos; {} relatórios perdidos; {} vezes parado",
            self.passos, self.perdidos, self.parados
        );
        if let Some(e) = &self.erro {
            println!("a leitura parou com erro: {e}");
        }
    }
}

/// Comandos mandados no meio do tom: o quadro em que cada um sai, o estado e
/// o rótulo.
fn agenda_de_comandos(quadros_de_tom: u64) -> Result<Vec<(u64, Saida, &'static str)>, Falha> {
    let resistencia = EfeitoGatilho::resistencia(3, 5)
        .map_err(|e| Falha::conferencia(format!("o núcleo recusou a resistência: {e:?}")))?;
    let cor = |vermelho, verde, azul| {
        Saida::nova().com_barra_de_luz(Cor {
            vermelho,
            verde,
            azul,
        })
    };
    Ok(vec![
        (
            quadros_de_tom / 4,
            cor(0, 255, 0),
            "luz verde, no meio do tom",
        ),
        (
            quadros_de_tom / 2,
            Saida::nova()
                .com_gatilho_direito(resistencia)
                .com_gatilho_esquerdo(resistencia),
            "gatilhos duros, no meio do tom",
        ),
        (
            quadros_de_tom * 3 / 4,
            cor(0, 0, 255),
            "luz azul, no meio do tom",
        ),
    ])
}

/// Subcomando `haptica`.
pub(crate) fn executar(indice: Option<usize>, pedido: Pedido) -> Result<(), Falha> {
    let Pedido {
        lado,
        milissegundos,
        hertz,
        amplitude,
        neutro,
        junto,
    } = pedido;
    let mut controle = dispositivo::abrir(indice)?;
    if controle.transporte != Transporte::Bluetooth {
        return Err(Falha::dispositivo(
            "haptica só vale por Bluetooth; por USB a háptica é áudio comum (canais 3 e 4). Escolha a entrada Bluetooth com --indice",
        ));
    }
    controle.preparar_para_envio();
    if neutro {
        // Um estado sem os bits de vibração devolve os atuadores à háptica por
        // áudio. Conferido no controle: sem ele, o tom é ignorado logo depois
        // da vibração comum.
        controle.enviar(&Saida::nova(), "estado neutro")?;
    } else {
        println!("Sem o estado neutro antes do tom.");
    }

    let por_quadro = AMOSTRAS_POR_QUADRO as u64;
    let periodo = Duration::from_nanos(NANOSSEGUNDOS_POR_QUADRO);
    let quadros_de_tom =
        (milissegundos * u64::from(AMOSTRAS_POR_SEGUNDO)).div_ceil(por_quadro * 1000);
    let total = quadros_de_tom + QUADROS_DE_SILENCIO;

    let agenda = if junto == Junto::Comandos {
        // Sem a liberação o controle ignora a cor depois de ligar.
        controle.enviar(
            &Saida::nova().com_barra_de_luz_liberada(),
            "libera a barra de luz",
        )?;
        agenda_de_comandos(quadros_de_tom)?
    } else {
        Vec::new()
    };
    let mut leitura = (junto == Junto::Leitura).then(Leitura::nova);

    println!(
        "háptica: {lado:?}, {hertz} Hz, pico {amplitude} de {AMPLITUDE_MAXIMA}, {quadros_de_tom} quadros de {por_quadro} amostras ({milissegundos} ms), um a cada {:.3} ms",
        periodo.as_secs_f64() * 1000.0
    );

    let mut fluxo = Fluxo::novo();
    let inicio = Instant::now();
    let mut maior_atraso = Duration::ZERO;
    let mut atrasados = 0u64;
    let mut falhas = 0u64;
    let mut primeiro_erro = None;
    for n in 0..total {
        let quadro = if n < quadros_de_tom {
            quadro_de_tom(lado, hertz, amplitude, n * por_quadro)
        } else {
            Quadro::silencio()
        };
        let relatorio = fluxo.proximo(&quadro);
        if n == 0 {
            println!("primeiro relatório ({TAMANHO} bytes):");
            formato::imprimir_hex("    ", &relatorio, relatorio.len());
        }
        if let Err(e) = controle.escrever(&relatorio) {
            falhas += 1;
            primeiro_erro.get_or_insert(e);
        }
        for (_, saida, rotulo) in agenda.iter().filter(|(quando, ..)| *quando == n) {
            println!("[{:7.3} s] {rotulo}", inicio.elapsed().as_secs_f64());
            controle.enviar(saida, rotulo)?;
        }

        // O alvo sai do início, não do envio anterior, para o atraso não acumular.
        let alvo = inicio + Duration::from_nanos(NANOSSEGUNDOS_POR_QUADRO * (n + 1));
        let agora = Instant::now();
        if agora >= alvo {
            atrasados += 1;
            maior_atraso = maior_atraso.max(agora - alvo);
        } else if let Some(leitura) = leitura.as_mut() {
            leitura.ler_ate(&controle, alvo, inicio);
        } else {
            thread::sleep(alvo - agora);
        }
    }
    let duracao = inicio.elapsed();

    if junto == Junto::Comandos {
        let livre = EfeitoGatilho::desligado();
        controle.enviar(
            &Saida::nova()
                .com_gatilho_direito(livre)
                .com_gatilho_esquerdo(livre),
            "gatilhos livres, depois do tom",
        )?;
    }

    println!(
        "háptica: {total} relatórios em {:.0} ms ({:.1} por segundo; o esperado é 93,8); {atrasados} saíram atrasados, o pior por {:.1} ms; {falhas} escritas falharam",
        duracao.as_secs_f64() * 1000.0,
        total as f64 / duracao.as_secs_f64(),
        maior_atraso.as_secs_f64() * 1000.0
    );
    if let Some(leitura) = &leitura {
        leitura.resumir(duracao);
    }
    if let Some(e) = primeiro_erro {
        return Err(Falha::comunicacao(format!(
            "háptica: {falhas} de {total} escritas falharam; a primeira: {e}"
        )));
    }
    println!("Pronto. Confira se o controle tremeu ({lado:?}) e parou.");
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_tom_vai_so_para_o_lado_pedido() {
        let esquerdo = quadro_de_tom(Lado::Esquerdo, 150, 100, 0);
        assert!(esquerdo.amostras().iter().all(|a| a.direita == 0));
        assert!(esquerdo.amostras().iter().any(|a| a.esquerda != 0));
        let direito = quadro_de_tom(Lado::Direito, 150, 100, 0);
        assert!(direito.amostras().iter().all(|a| a.esquerda == 0));
        assert!(direito.amostras().iter().any(|a| a.direita != 0));
        let ambos = quadro_de_tom(Lado::Ambos, 150, 100, 0);
        assert!(ambos.amostras().iter().all(|a| a.esquerda == a.direita));
    }

    #[test]
    fn o_tom_e_continuo_entre_quadros_e_respeita_a_amplitude() {
        // A 150 Hz o período são 20 amostras: a amostra 5 é o pico positivo.
        let primeiro = quadro_de_tom(Lado::Ambos, 150, 100, 0);
        assert_eq!(primeiro.amostras()[0].esquerda, 0);
        assert_eq!(primeiro.amostras()[5].esquerda, 100);
        assert_eq!(primeiro.amostras()[15].esquerda, -100);
        // O segundo quadro começa na amostra 32, que equivale à 12 do período.
        let segundo = quadro_de_tom(Lado::Ambos, 150, 100, AMOSTRAS_POR_QUADRO as u64);
        let equivalente = quadro_de_tom(Lado::Ambos, 150, 100, 12);
        assert_eq!(segundo, equivalente);
    }

    #[test]
    fn o_pico_segue_a_amplitude_pedida() {
        for amplitude in [15u8, 40, 80, AMPLITUDE_MAXIMA] {
            let quadro = quadro_de_tom(Lado::Ambos, 150, amplitude, 0);
            let pico = quadro.amostras().iter().map(|a| a.esquerda).max();
            assert_eq!(pico, i8::try_from(amplitude).ok());
            let vale = quadro.amostras().iter().map(|a| a.esquerda).min();
            assert_eq!(vale, i8::try_from(amplitude).ok().map(|a| -a));
        }
    }

    #[test]
    fn o_contador_de_4_bits_diz_quantos_relatorios_se_perderam() {
        assert_eq!(perdidos_entre(3, 4), Some(0));
        assert_eq!(perdidos_entre(15, 0), Some(0));
        assert_eq!(perdidos_entre(3, 6), Some(2));
        assert_eq!(perdidos_entre(14, 1), Some(2));
        assert_eq!(perdidos_entre(7, 7), None);
    }

    #[test]
    fn os_comandos_do_meio_saem_em_ordem_e_antes_do_fim_do_tom() {
        let agenda = agenda_de_comandos(400).unwrap();
        let quadros: Vec<u64> = agenda.iter().map(|(quando, ..)| *quando).collect();
        assert_eq!(quadros, [100, 200, 300]);
    }
}
