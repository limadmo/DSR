//! Aplicativo do DSR: mostra o DualSense, ajusta luz, gatilhos e
//! áudio, e faz o touchpad virar mouse.
//!
//! O mesmo executável roda em dois processos (issue 51):
//!
//! - o residente ([`residente`]) é o que a pessoa abre e o que começa com o
//!   sistema. Fica sempre ligado: cuida do controle ([`servico`]), guarda os
//!   ajustes ([`guardados`]), mora na bandeja ([`bandeja`]) e garante uma
//!   cópia só por vez ([`instancia`]). Não desenha nada;
//! - a interface ([`interface`]) é a janela, com o egui. O residente a abre
//!   quando pedem, com o argumento [`residente::MODO_INTERFACE`], e ela
//!   termina quando a janela fecha.
//!
//! Dois processos curtos aparecem na troca de monitor pelo controle
//! ([`monitores`]): o aviso por cima do jogo, com o argumento
//! [`monitores::avisos::MODO_AVISO`], e o que devolve a imagem se o residente
//! cair no meio, com [`monitores::volta::MODO_VOLTA`].
//!
//! Os dois primeiros conversam pelo [`canal`]. Abrir o aplicativo de novo traz a janela
//! da cópia que já está rodando, e `--sair` encerra essa cópia.
//!
//! O código é um só para Windows, Linux e macOS; o que cada sistema faz do seu
//! jeito fica em [`sistema`] (issue 50).

// Na versão final, sem a janela preta do terminal no Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bandeja;
mod canal;
mod controle3d;
mod controle_virtual;
mod demonstracao;
mod desenho;
mod dualsense;
mod envio_de_som;
mod gatilhos;
mod guardados;
mod icones;
mod idioma;
mod inicio;
mod instancia;
mod interface;
mod luz;
mod monitores;
mod ponteiro;
mod preferencias;
mod relevo;
mod residente;
mod sensores;
mod servico;
mod sistema;
mod som_do_pc;
mod tema;
mod video;

use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use bandeja::Pedido;
use canal::Ola;
use idioma::{com, t};
use interface::{Aplicativo, Ligacao, NaJanela};

/// Quantas vezes procurar a cópia que tem a porta antes de desistir dela.
const TENTATIVAS_DE_AVISAR: u32 = 3;
/// Quanto o `--sair` espera a cópia que está rodando acabar: a janela fechar,
/// o serviço parar e, no pior caso, o prazo que ela mesma se dá.
const ESPERA_PELA_SAIDA: Duration = Duration::from_secs(20);

fn main() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    // Antes de qualquer texto: o idioma vale para o processo inteiro.
    idioma::escolher(&argumentos);
    if argumentos.iter().any(|a| a == monitores::volta::MODO_VOLTA) {
        devolver_os_monitores();
        return ExitCode::SUCCESS;
    }
    let resultado = if argumentos
        .iter()
        .any(|a| a == monitores::avisos::MODO_AVISO)
    {
        interface::aviso::abrir()
    } else if argumentos.iter().any(|a| a == residente::MODO_INTERFACE) {
        abrir_a_interface(&argumentos)
    } else {
        ficar_residente(&argumentos)
    };
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(erro) => {
            eprintln!("dsr: {erro}");
            ExitCode::FAILURE
        }
    }
}

/// O processo que espera o residente e, se ele cair no meio de uma troca de
/// monitor, põe a imagem de volta.
fn devolver_os_monitores() {
    if let (Ok(pasta), Some(mut maquina)) = (
        inicio::pasta_de_configuracao(),
        sistema::monitores::maquina(),
    ) {
        monitores::volta::esperar(&pasta, maquina.as_mut(), std::io::stdin());
    }
}

/// O processo que a pessoa abre: entrega o pedido à cópia que já está
/// rodando ou, sem ela, vira o residente.
fn ficar_residente(argumentos: &[String]) -> Result<(), String> {
    let pedido = if argumentos.iter().any(|a| a == "--sair") {
        Pedido::Sair
    } else {
        Pedido::Abrir
    };
    // Encerrar é com a cópia que está rodando; sem ela, não há o que fazer.
    if pedido == Pedido::Sair {
        if !instancia::avisar_a_aberta(pedido) {
            return Ok(());
        }
        // O pedido foi entregue; só acabou quando a porta ficou livre. Quem
        // chama `--sair` (um instalador, um roteiro) sabe então se pode seguir.
        let limite = Instant::now() + ESPERA_PELA_SAIDA;
        while Instant::now() < limite {
            if instancia::escutar().is_some() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }
        return Err(t().erro_nao_encerrou.to_owned());
    }
    // Quem consegue a porta é a primeira cópia, e segue sem esperar por
    // ninguém: procurar antes uma cópia que não existe custava quase meio
    // segundo a cada abertura.
    let escuta = instancia::escutar();
    if escuta.is_none() {
        // A porta tem dono: é a cópia que está rodando, e ela atende o pedido.
        // Se acabou de abrir, pode ainda não estar atendendo: vale insistir.
        for _ in 0..TENTATIVAS_DE_AVISAR {
            if instancia::avisar_a_aberta(pedido) {
                return Ok(());
            }
        }
        // Ninguém atendeu: a porta é de outro programa. Esta cópia segue
        // sozinha, sem ter como ser achada pelas próximas.
    }
    residente::rodar(argumentos, escuta)
}

/// O processo da janela, aberto pelo residente.
fn abrir_a_interface(argumentos: &[String]) -> Result<(), String> {
    let mut ligacao = Some(Ligacao::com_o_residente()?);
    let mut aplicativo = None;
    loop {
        // A janela tenta primeiro só com a API de vídeo do sistema; se a placa
        // não atender por ela, abre de novo com o padrão do eframe.
        let mut resultado = Ok(());
        for tentativa in video::tentativas() {
            resultado = abrir(argumentos, &mut ligacao, &mut aplicativo, &tentativa);
            if !video::vale_outra(&tentativa, &resultado) {
                break;
            }
        }
        resultado.map_err(|e| com(t().erro_janela_nao_abriu, &[&e]))?;
        // A imagem mudou de monitor: a janela fechou só para se refazer.
        if aplicativo
            .as_ref()
            .and_then(Aplicativo::refazendo)
            .is_none()
        {
            return Ok(());
        }
    }
}

/// Abre a janela e a mantém até ela fechar. O aplicativo fica em `aplicativo`,
/// e o que já estiver lá passa para a janela nova.
fn abrir(
    argumentos: &[String],
    ligacao: &mut Option<(Ligacao, Ola)>,
    aplicativo: &mut Option<Aplicativo>,
    tentativa: &video::Tentativa,
) -> eframe::Result {
    let lugar = aplicativo.as_ref().and_then(Aplicativo::refazendo);
    let opcoes = eframe::NativeOptions {
        viewport: interface::janela(lugar.as_ref()),
        centered: !lugar.is_some_and(|lugar| lugar.sabido()),
        wgpu_options: tentativa.configuracao.clone(),
        ..Default::default()
    };
    eframe::run_native(
        "DSR",
        opcoes,
        Box::new(move |cc| {
            tentativa.conferir(cc)?;
            // A ligação só passa adiante depois que a placa de vídeo serviu:
            // numa segunda tentativa ela ainda está aqui.
            let novo = if let Some(antigo) = aplicativo.take() {
                antigo.em_outra_janela(cc, argumentos)
            } else {
                let (ligacao, ola) = ligacao.take().ok_or(t().erro_ligacao_usada)?;
                Aplicativo::novo(cc, argumentos, ligacao, ola)
            };
            Ok(Box::new(NaJanela(aplicativo.insert(novo))))
        }),
    )
}
