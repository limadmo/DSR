//! Aplicativo do PS5-REVENGE: mostra o DualSense, ajusta luz, gatilhos e
//! áudio, e faz o touchpad virar mouse.
//!
//! Camadas: [`servico`] fala com o controle numa thread própria, por meio de
//! `ds-hid` e `ds-nucleo`; [`interface`] desenha a janela com o egui e só
//! troca mensagens com o serviço; [`ponteiro`] entrega o mouse ao sistema.
//! O código é um só para Windows, Linux e macOS; o que cada sistema faz do seu
//! jeito fica em [`sistema`] (issue 50).
//!
//! O aplicativo mora na bandeja do sistema ([`bandeja`]) e roda uma cópia só
//! por vez ([`instancia`]): abri-lo de novo traz a janela da cópia que já está
//! rodando, e `--sair` encerra essa cópia.

// Na versão final, sem a janela preta do terminal no Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bandeja;
mod controle3d;
mod controle_virtual;
mod demonstracao;
mod desenho;
mod dualsense;
mod icones;
mod inicio;
mod instancia;
mod interface;
mod luz;
mod ponteiro;
mod preferencias;
mod sensores;
mod servico;
mod sistema;
mod som_do_pc;
mod tema;
mod video;

use std::net::TcpListener;

use bandeja::Pedido;

fn main() -> eframe::Result {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    let pedido = if argumentos.iter().any(|a| a == "--sair") {
        Pedido::Sair
    } else {
        Pedido::Abrir
    };
    // Já há uma cópia rodando: ela atende o pedido e esta termina. Sem cópia
    // rodando, não há o que encerrar.
    if instancia::avisar_a_aberta(pedido) || pedido == Pedido::Sair {
        return Ok(());
    }
    // A porta ocupada pode ser de outra cópia que abriu neste mesmo instante.
    let mut escuta = instancia::escutar();
    if escuta.is_none() && instancia::avisar_a_aberta(pedido) {
        return Ok(());
    }

    // A janela tenta primeiro só com a API de vídeo do sistema; se a placa
    // não atender por ela, abre de novo com o padrão do eframe.
    let mut resultado = Ok(());
    for tentativa in video::tentativas() {
        resultado = abrir(&argumentos, &mut escuta, &tentativa);
        if !video::vale_outra(&tentativa, &resultado) {
            break;
        }
    }
    resultado
}

/// Abre a janela e roda o aplicativo até ele encerrar.
fn abrir(
    argumentos: &[String],
    escuta: &mut Option<TcpListener>,
    tentativa: &video::Tentativa,
) -> eframe::Result {
    let opcoes = eframe::NativeOptions {
        viewport: interface::janela(argumentos),
        centered: true,
        wgpu_options: tentativa.configuracao.clone(),
        ..Default::default()
    };
    eframe::run_native(
        "PS5-REVENGE",
        opcoes,
        Box::new(move |cc| {
            tentativa.conferir(cc)?;
            // A porta da cópia única só passa adiante depois que a placa de
            // vídeo serviu: numa segunda tentativa ela ainda está aqui.
            Ok(Box::new(interface::Aplicativo::novo(
                cc,
                argumentos,
                escuta.take(),
            )?))
        }),
    )
}
