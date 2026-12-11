//! Serve um controle virtual por USB/IP com entrada inventada, para testar
//! com um cliente USB/IP de verdade (o do Linux, por exemplo no WSL) sem
//! instalar driver no Windows (issue 33).
//!
//! ```text
//! servir_teste xbox      [endereço]   # Xbox 360, busid 1-2
//! servir_teste dualsense [endereço]   # DualSense de cabo, busid 1-1
//! ```
//!
//! O endereço padrão é `127.0.0.1:3240`. A Cruz aperta e solta a cada
//! segundo, o analógico esquerdo gira e o R2 sobe e desce. O que o
//! computador manda de volta (vibração, luz, saídas, som) sai na tela. No
//! DualSense, com o microfone aberto, vai um tom de 440 Hz.

use std::f32::consts::TAU;
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use ds_nucleo::entrada;
use ds_usbip::servidor;
use ds_virtual::{dualsense, xbox360};

/// Relatório de entrada do USB (0x01, 64 bytes) no instante `t`, em
/// segundos.
fn relatorio_usb(t: f32) -> [u8; 64] {
    let mut r = [0u8; 64];
    r[0] = 0x01;
    let angulo = t * TAU / 4.0;
    r[1] = (128.0 + 120.0 * angulo.cos()) as u8;
    r[2] = (128.0 + 120.0 * angulo.sin()) as u8;
    r[3] = 0x80;
    r[4] = 0x80;
    r[6] = ((t * TAU / 2.0).sin().abs() * 255.0) as u8;
    // Direcional solto (8); Cruz no bit 5 nos segundos pares.
    let cruz = if (t as u32).is_multiple_of(2) {
        0x20
    } else {
        0
    };
    r[8] = 0x08 | cruz;
    // Nenhum dedo no touchpad.
    r[33] = 0x80;
    r[37] = 0x80;
    r
}

/// O mesmo estado como o 0x31 do Bluetooth (78 bytes; o CRC não importa
/// ao controle virtual).
fn relatorio_bluetooth(usb: &[u8; 64], sequencia: u8) -> [u8; 78] {
    let mut r = [0u8; 78];
    r[0] = 0x31;
    r[1] = sequencia << 4;
    r[2..65].copy_from_slice(&usb[1..]);
    r
}

fn main() -> std::io::Result<()> {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    let tipo = argumentos.first().map_or("xbox", String::as_str);
    let endereco = argumentos.get(1).map_or("127.0.0.1:3240", String::as_str);
    let escuta = TcpListener::bind(endereco)?;
    let inicio = Instant::now();
    match tipo {
        "xbox" => {
            let (mut aparelho, painel) = xbox360::Xbox360::novo();
            println!("Xbox 360 em {endereco}, busid {}", xbox360::BUSID);
            thread::spawn(move || {
                let mut antes = ((0, 0), None);
                loop {
                    let usb = relatorio_usb(inicio.elapsed().as_secs_f32());
                    if let Ok(e) = entrada::interpretar(&usb) {
                        painel.publicar(&e);
                    }
                    let agora = (painel.vibracao(), painel.lugar());
                    if agora != antes {
                        println!(
                            "vibração grande {} pequena {}, lugar {:?}",
                            agora.0.0, agora.0.1, agora.1
                        );
                        antes = agora;
                    }
                    thread::sleep(Duration::from_millis(4));
                }
            });
            servidor::servir(&escuta, &mut aparelho, || true)
        }
        "dualsense" => {
            let (mut aparelho, painel) = dualsense::DualSense::novo(dualsense::Espelho::neutro());
            println!("DualSense em {endereco}, busid {}", dualsense::BUSID);
            thread::spawn(move || {
                let mut sequencia = 0u8;
                let mut som = Vec::new();
                let mut quadros = 0usize;
                let mut pico = 0i16;
                let mut fase = 0f32;
                let mut ultimo_relato = Instant::now();
                let mut estado_antes = (false, false, (false, 0));
                loop {
                    let usb = relatorio_usb(inicio.elapsed().as_secs_f32());
                    painel.publicar_bluetooth(&relatorio_bluetooth(&usb, sequencia));
                    sequencia = (sequencia + 1) & 0x0F;
                    for s in painel.tirar_saidas() {
                        println!("saída do computador: {:02x?}", &s[..12]);
                    }
                    som.clear();
                    painel.tirar_som(&mut som);
                    quadros += som.len();
                    for q in &som {
                        pico = q.iter().map(|a| a.saturating_abs()).fold(pico, i16::max);
                    }
                    if painel.microfone_aberto() {
                        // 4 ms de tom de 440 Hz, nos dois canais.
                        let tom: Vec<[i16; 2]> = (0..192)
                            .map(|_| {
                                fase = (fase + 440.0 / 48_000.0).fract();
                                let a = ((fase * TAU).sin() * 8000.0) as i16;
                                [a, a]
                            })
                            .collect();
                        painel.por_microfone(&tom);
                    }
                    let estado = (
                        painel.som_aberto(),
                        painel.microfone_aberto(),
                        painel.volume_do_som(),
                    );
                    if estado != estado_antes {
                        println!(
                            "som aberto {}, microfone aberto {}, mudo {}, volume {}",
                            estado.0, estado.1, estado.2.0, estado.2.1
                        );
                        estado_antes = estado;
                    }
                    if ultimo_relato.elapsed() >= Duration::from_secs(1) {
                        if quadros > 0 {
                            println!("som: {quadros} quadros no último segundo, pico {pico}");
                        }
                        quadros = 0;
                        pico = 0;
                        ultimo_relato = Instant::now();
                    }
                    thread::sleep(Duration::from_millis(4));
                }
            });
            servidor::servir(&escuta, &mut aparelho, || true)
        }
        outro => {
            eprintln!("tipo desconhecido: {outro} (use xbox ou dualsense)");
            std::process::exit(2);
        }
    }
}
