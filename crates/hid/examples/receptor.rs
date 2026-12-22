//! Diagnóstico de leitura USB do receptor (#40). Sem saídas HID ou cliques no SO.
use ds_nucleo::{
    ID_FABRICANTE, ID_PRODUTO_DUALSENSE, ID_PRODUTO_DUALSENSE_EDGE, entrada,
    toque::{Evento, Mouse},
};
use hidapi::{BusType, HidApi};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Teste {
    mouse: Mouse,
    validos: u64,
    invalidos: u64,
    movimentos: u64,
    cliques: u64,
    solturas: u64,
    rolagens: u64,
    ps: bool,
}
impl Teste {
    fn ler(&mut self, dados: &[u8], tempo: u64) {
        let Ok(e) = entrada::interpretar(dados) else {
            self.invalidos += 1;
            return;
        };
        if dados.len() != entrada::TAMANHO_USB {
            self.invalidos += 1;
            return;
        }
        self.validos += 1;
        self.ps |= e.botoes.ps();
        for evento in self
            .mouse
            .processar(e.toques, e.botoes.touchpad(), tempo)
            .iter()
        {
            match evento {
                Evento::Mover { .. } => self.movimentos += 1,
                Evento::Botao { apertado: true, .. } => self.cliques += 1,
                Evento::Botao {
                    apertado: false, ..
                } => self.solturas += 1,
                Evento::Rolar { .. } => self.rolagens += 1,
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut api = HidApi::new()?;
    api.reset_devices()?;
    api.add_devices(ID_FABRICANTE, 0)?;
    let mut usb = Vec::new();
    let mut bt = 0;
    for d in api.device_list().filter(|d| {
        d.vendor_id() == ID_FABRICANTE
            && matches!(
                d.product_id(),
                ID_PRODUTO_DUALSENSE | ID_PRODUTO_DUALSENSE_EDGE
            )
            && d.usage_page() == 1
            && d.usage() == 5
    }) {
        match d.bus_type() {
            BusType::Usb => usb.push(d),
            BusType::Bluetooth => bt += 1,
            _ => {}
        }
    }
    println!(
        "Gamepads DualSense visíveis: USB {} / Bluetooth {bt}",
        usb.len()
    );
    if bt > 0 {
        println!("Bluetooth direto visível. Confira se o mesmo controle aparece duas vezes.");
    }
    let [alvo] = usb.as_slice() else {
        return Err("Exige exatamente um gamepad USB compatível. Não conecte o controle por cabo para este teste.".into());
    };
    if !std::env::args().any(|s| s == "--ler") {
        println!(
            "USB compatível não identifica a origem. Use --ler somente com o receptor isolado."
        );
        return Ok(());
    }
    let dispositivo = alvo.open_device(&api)?;
    println!(
        "20 segundos: deslize, clique e solte o touchpad, role com dois dedos e pressione PS."
    );
    let mut t = Teste::default();
    let mut buf = [0; 128];
    let inicio = Instant::now();
    while inicio.elapsed() < Duration::from_secs(20) {
        let n = dispositivo.read_timeout(&mut buf, 100)?;
        if n > 0 {
            t.ler(&buf[..n], inicio.elapsed().as_micros() as u64);
        }
    }
    println!(
        "USB válidos {} / inválidos {} / movimentos {} / pressionamentos {} / solturas {} / rolagens {} / PS {}",
        t.validos, t.invalidos, t.movimentos, t.cliques, t.solturas, t.rolagens, t.ps
    );
    if t.validos == 0 || t.movimentos == 0 || t.cliques == 0 || t.cliques != t.solturas {
        return Err("Movimento e clique completo não comprovados".into());
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn clique_e_ps_sem_repeticao() {
        let mut t = Teste::default();
        let mut r = [0u8; 64];
        r[0] = 1;
        r[33] = 128;
        r[37] = 128;
        t.ler(&r, 0);
        r[10] = 3;
        t.ler(&r, 5000);
        t.ler(&r, 10000);
        r[10] = 0;
        t.ler(&r, 15000);
        assert!(t.ps);
        assert_eq!((t.cliques, t.solturas), (1, 1));
    }
    #[test]
    fn movimento_e_pacote_truncado() {
        let mut t = Teste::default();
        let mut r = [0u8; 64];
        r[0] = 1;
        r[37] = 128;
        t.ler(&r, 0);
        r[34] = 60;
        t.ler(&r, 10000);
        t.ler(&r[..10], 20000);
        assert!(t.movimentos > 0);
        assert_eq!((t.validos, t.invalidos), (2, 1));
    }
}
