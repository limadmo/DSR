//! Subcomando `haptica`: manda um tom aos atuadores de háptica por Bluetooth.
//!
//! O relatório é montado pelo núcleo (`ds_nucleo::haptica`). A sonda só gera
//! o tom, mantém o ritmo de envio e mostra o que aconteceu.

use std::f64::consts::TAU;
use std::thread;
use std::time::{Duration, Instant};

use ds_nucleo::Transporte;
use ds_nucleo::haptica::{
    AMOSTRAS_POR_QUADRO, AMOSTRAS_POR_SEGUNDO, Amostra, Fluxo, NANOSSEGUNDOS_POR_QUADRO, Quadro,
    TAMANHO,
};
use ds_nucleo::saida::Saida;

use crate::dispositivo;
use crate::falha::Falha;
use crate::formato;

/// Pico do tom, de 0 a 127.
const AMPLITUDE: f64 = 100.0;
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

/// Um quadro de seno contínuo: `primeira` é o índice da primeira amostra.
fn quadro_de_tom(lado: Lado, hertz: u64, primeira: u64) -> Quadro {
    let mut amostras = [Amostra::SILENCIO; AMOSTRAS_POR_QUADRO];
    for (i, amostra) in amostras.iter_mut().enumerate() {
        let indice = primeira + i as u64;
        let fase = TAU * hertz as f64 * indice as f64 / f64::from(AMOSTRAS_POR_SEGUNDO);
        let valor = (AMPLITUDE * fase.sin()).round() as i8;
        if lado != Lado::Direito {
            amostra.esquerda = valor;
        }
        if lado != Lado::Esquerdo {
            amostra.direita = valor;
        }
    }
    Quadro::novo(amostras)
}

/// Subcomando `haptica`.
pub(crate) fn executar(
    indice: Option<usize>,
    lado: Lado,
    milissegundos: u64,
    hertz: u64,
) -> Result<(), Falha> {
    let mut controle = dispositivo::abrir(indice)?;
    if controle.transporte != Transporte::Bluetooth {
        return Err(Falha::dispositivo(
            "haptica só vale por Bluetooth; por USB a háptica é áudio comum (canais 3 e 4). Escolha a entrada Bluetooth com --indice",
        ));
    }
    controle.preparar_para_envio();
    // Um estado sem os bits de vibração devolve os atuadores à háptica por áudio.
    controle.enviar(&Saida::nova(), "estado neutro")?;

    let por_quadro = AMOSTRAS_POR_QUADRO as u64;
    let periodo = Duration::from_nanos(NANOSSEGUNDOS_POR_QUADRO);
    let quadros_de_tom =
        (milissegundos * u64::from(AMOSTRAS_POR_SEGUNDO)).div_ceil(por_quadro * 1000);
    let total = quadros_de_tom + QUADROS_DE_SILENCIO;
    println!(
        "háptica: {lado:?}, {hertz} Hz, {quadros_de_tom} quadros de {por_quadro} amostras ({milissegundos} ms), um a cada {:.3} ms",
        periodo.as_secs_f64() * 1000.0
    );

    let mut fluxo = Fluxo::novo();
    let inicio = Instant::now();
    let mut maior_atraso = Duration::ZERO;
    let mut falhas = 0u64;
    let mut primeiro_erro = None;
    for n in 0..total {
        let quadro = if n < quadros_de_tom {
            quadro_de_tom(lado, hertz, n * por_quadro)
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
        let alvo = inicio + periodo * (n + 1) as u32;
        let agora = Instant::now();
        if agora < alvo {
            thread::sleep(alvo - agora);
        } else {
            maior_atraso = maior_atraso.max(agora - alvo);
        }
    }
    let duracao = inicio.elapsed();
    println!(
        "háptica: {total} relatórios em {:.0} ms ({:.1} por segundo; o esperado é 93,8); maior atraso {:.1} ms; {falhas} escritas falharam",
        duracao.as_secs_f64() * 1000.0,
        total as f64 / duracao.as_secs_f64(),
        maior_atraso.as_secs_f64() * 1000.0
    );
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
        let esquerdo = quadro_de_tom(Lado::Esquerdo, 150, 0);
        assert!(esquerdo.amostras().iter().all(|a| a.direita == 0));
        assert!(esquerdo.amostras().iter().any(|a| a.esquerda != 0));
        let direito = quadro_de_tom(Lado::Direito, 150, 0);
        assert!(direito.amostras().iter().all(|a| a.esquerda == 0));
        assert!(direito.amostras().iter().any(|a| a.direita != 0));
        let ambos = quadro_de_tom(Lado::Ambos, 150, 0);
        assert!(ambos.amostras().iter().all(|a| a.esquerda == a.direita));
    }

    #[test]
    fn o_tom_e_continuo_entre_quadros_e_respeita_a_amplitude() {
        // A 150 Hz o período são 20 amostras: a amostra 5 é o pico positivo.
        let primeiro = quadro_de_tom(Lado::Ambos, 150, 0);
        assert_eq!(primeiro.amostras()[0].esquerda, 0);
        assert_eq!(primeiro.amostras()[5].esquerda, 100);
        assert_eq!(primeiro.amostras()[15].esquerda, -100);
        // O segundo quadro começa na amostra 32, que equivale à 12 do período.
        let segundo = quadro_de_tom(Lado::Ambos, 150, AMOSTRAS_POR_QUADRO as u64);
        let equivalente = quadro_de_tom(Lado::Ambos, 150, 12);
        assert_eq!(segundo, equivalente);
    }
}
