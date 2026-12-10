//! Sonda do DualSense: programa de desenvolvimento que fala com um controle
//! real por HID e confere se o núcleo (`ds-nucleo`) entende o que ele manda.
//!
//! Não é distribuída. Por ora só roda no Windows. Rode `ds-sonda ajuda` para
//! ver os comandos.

mod argumentos;
mod audio;
mod curso;
mod descritor;
mod dispositivo;
mod envio;
mod escutar;
mod falha;
mod formato;
mod haptica;
mod leitura;
mod tocar;
mod versao;

use std::process::ExitCode;

use argumentos::Comando;
use falha::{CODIGO_USO, Falha};

fn main() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    match executar(&argumentos) {
        Ok(()) => ExitCode::SUCCESS,
        Err(falha) => {
            eprintln!("erro: {}", falha.mensagem);
            if falha.codigo == CODIGO_USO {
                eprintln!();
                eprint!("{}", argumentos::AJUDA);
            }
            ExitCode::from(falha.codigo)
        }
    }
}

fn executar(argumentos: &[String]) -> Result<(), Falha> {
    let opcoes = argumentos::interpretar(argumentos)?;
    let indice = opcoes.indice;
    match opcoes.comando {
        Comando::Ajuda => {
            print!("{}", argumentos::AJUDA);
            Ok(())
        }
        Comando::Listar => dispositivo::listar(),
        Comando::Audio(pedido) => audio::executar(pedido),
        Comando::Ler { segundos } => leitura::executar(indice, segundos),
        Comando::Luz { cor, liberar } => envio::luz(indice, cor, liberar),
        Comando::Mudo { aceso } => envio::mudo(indice, aceso),
        Comando::Microfone { mudo } => envio::microfone(indice, mudo),
        Comando::Som { saida } => envio::som(indice, saida),
        Comando::Volume { do_fone, volume } => envio::volume(indice, do_fone, volume),
        Comando::Versao => versao::executar(indice),
        Comando::Vibrar {
            milissegundos,
            modo,
        } => envio::vibrar(indice, milissegundos, modo),
        Comando::Gatilho { nome, efeito } => envio::gatilho(indice, nome, efeito),
        Comando::Leds { leds } => envio::leds(indice, leds),
        Comando::Haptica(pedido) => haptica::executar(indice, pedido),
        Comando::Tocar(pedido) => tocar::executar(indice, pedido),
        Comando::Escutar { milissegundos } => escutar::executar(indice, milissegundos),
    }
}
