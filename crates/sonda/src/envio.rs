//! Subcomandos de saída: `luz`, `vibrar`, `gatilho` e `leds`.
//!
//! Cada um abre o controle, no Bluetooth lê a calibração antes (para tirar o
//! controle do modo reduzido), monta o relatório com o núcleo e envia.

use std::thread;
use std::time::Duration;

use ds_nucleo::gatilho::EfeitoGatilho;
use ds_nucleo::saida::{Cor, ModoDeVibracao, Saida};

use crate::argumentos::FORCA_MEDIA_DOS_MOTORES;
use crate::dispositivo;
use crate::falha::Falha;

/// Subcomando `luz`.
///
/// Com `liberar` falso, a cor vai sem a liberação da barra de luz antes: é o
/// teste que diz se a liberação é obrigatória.
pub(crate) fn luz(indice: Option<usize>, cor: Cor, liberar: bool) -> Result<(), Falha> {
    let mut controle = dispositivo::abrir(indice)?;
    controle.preparar_para_envio();
    if liberar {
        // No Bluetooth o controle ignora a cor até a animação de início ser encerrada.
        controle.enviar(
            &Saida::nova().com_barra_de_luz_liberada(),
            "libera a barra de luz",
        )?;
    } else {
        println!("Sem a liberação da barra de luz: só a cor é enviada.");
    }
    controle.enviar(&Saida::nova().com_barra_de_luz(cor), "luz")?;
    println!(
        "Pronto. Confira no controle se a barra de luz ficou em R {} G {} B {}.",
        cor.vermelho, cor.verde, cor.azul
    );
    Ok(())
}

/// Subcomando `vibrar`.
pub(crate) fn vibrar(
    indice: Option<usize>,
    milissegundos: u64,
    modo: ModoDeVibracao,
) -> Result<(), Falha> {
    let mut controle = dispositivo::abrir(indice)?;
    controle.preparar_para_envio();
    let forca = FORCA_MEDIA_DOS_MOTORES;
    println!("Modo de vibração: {modo:?}; força {forca} nos dois motores por {milissegundos} ms.");
    controle.enviar(
        &Saida::nova().com_vibracao(forca, forca, modo),
        "liga motores",
    )?;
    thread::sleep(Duration::from_millis(milissegundos));
    controle
        .enviar(&Saida::nova().com_vibracao(0, 0, modo), "desliga motores")
        .map_err(|f| Falha {
            mensagem: format!(
                "{}; os motores podem ter ficado ligados: rode `ds-sonda vibrar 1` ou desligue o controle",
                f.mensagem
            ),
            ..f
        })?;
    println!("Pronto. Confira se o controle vibrou e parou.");
    Ok(())
}

/// Subcomando `gatilho`.
pub(crate) fn gatilho(
    indice: Option<usize>,
    nome: &str,
    efeito: EfeitoGatilho,
) -> Result<(), Falha> {
    let mut controle = dispositivo::abrir(indice)?;
    controle.preparar_para_envio();
    println!("Efeito {nome} nos dois gatilhos: {efeito:?}");
    controle.enviar(
        &Saida::nova()
            .com_gatilho_direito(efeito)
            .com_gatilho_esquerdo(efeito),
        "gatilhos",
    )?;
    println!("Pronto. Aperte L2 e R2 para sentir o efeito.");
    Ok(())
}

/// Subcomando `mudo`: acende ou apaga o LED do botão de mudo. Só a luz; o
/// microfone não é silenciado.
pub(crate) fn mudo(indice: Option<usize>, aceso: bool) -> Result<(), Falha> {
    let mut controle = dispositivo::abrir(indice)?;
    controle.preparar_para_envio();
    controle.enviar(&Saida::nova().com_led_do_mudo(aceso), "LED do mudo")?;
    println!(
        "Pronto. Confira se a luz do botão de mudo ficou {}.",
        if aceso { "acesa" } else { "apagada" }
    );
    Ok(())
}

/// Subcomando `leds`.
pub(crate) fn leds(indice: Option<usize>, leds: u8) -> Result<(), Falha> {
    let mut controle = dispositivo::abrir(indice)?;
    controle.preparar_para_envio();
    controle.enviar(&Saida::nova().com_leds_de_jogador(leds), "leds")?;
    let acesos: String = (0..5)
        .map(|bit| if leds & (1 << bit) != 0 { '●' } else { '○' })
        .collect();
    println!(
        "Pronto. Confira no controle, da esquerda para a direita: {acesos} (valor {leds} = 0b{leds:05b})."
    );
    Ok(())
}
