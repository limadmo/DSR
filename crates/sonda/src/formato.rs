//! Formatação para o terminal: bytes em hexadecimal e o estado do controle
//! por extenso.

use ds_nucleo::calibracao::{
    ACELEROMETRO_UNIDADES_POR_G, Calibracao, GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO,
};
use ds_nucleo::entrada::{Botoes, Entrada, Toque};

/// Bytes por linha no despejo em hexadecimal.
const BYTES_POR_LINHA: usize = 16;

/// Nome de um botão e a função do núcleo que diz se ele está pressionado.
pub(crate) type Botao = (&'static str, fn(Botoes) -> bool);

/// Nome e leitura de cada botão, na ordem dos bits do relatório.
pub(crate) const BOTOES: [Botao; 15] = [
    ("quadrado", Botoes::quadrado),
    ("xis", Botoes::xis),
    ("círculo", Botoes::circulo),
    ("triângulo", Botoes::triangulo),
    ("L1", Botoes::l1),
    ("R1", Botoes::r1),
    ("L2", Botoes::l2),
    ("R2", Botoes::r2),
    ("create", Botoes::create),
    ("options", Botoes::options),
    ("L3", Botoes::l3),
    ("R3", Botoes::r3),
    ("PS", Botoes::ps),
    ("touchpad", Botoes::touchpad),
    ("mudo", Botoes::mudo),
];

/// Imprime `dados` em hexadecimal, 16 bytes por linha, com o deslocamento em
/// decimal na frente.
///
/// Mostra pelo menos os `minimo` primeiros bytes. Depois deles, zeros no fim
/// viram uma linha só dizendo quantos são.
pub(crate) fn imprimir_hex(recuo: &str, dados: &[u8], minimo: usize) {
    let fim_util = dados.iter().rposition(|&b| b != 0).map_or(0, |p| p + 1);
    let mostrar = fim_util.max(minimo).min(dados.len());
    let (visiveis, resto) = dados.split_at(mostrar);
    for (linha, pedaco) in visiveis.chunks(BYTES_POR_LINHA).enumerate() {
        println!(
            "{recuo}{:03}: {}",
            linha * BYTES_POR_LINHA,
            hex_corrido(pedaco)
        );
    }
    if !resto.is_empty() {
        println!(
            "{recuo}     (mais {} bytes, todos zero, até o byte {})",
            resto.len(),
            dados.len() - 1
        );
    }
}

/// Bytes em hexadecimal separados por espaço.
pub(crate) fn hex_corrido(dados: &[u8]) -> String {
    dados
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lista dos botões pressionados, ou "nenhum".
pub(crate) fn botoes_pressionados(botoes: Botoes) -> String {
    let nomes: Vec<&str> = BOTOES
        .iter()
        .filter(|(_, pressionado)| pressionado(botoes))
        .map(|(nome, _)| *nome)
        .collect();
    if nomes.is_empty() {
        "nenhum".to_owned()
    } else {
        nomes.join(", ")
    }
}

/// Toques ativos com id e posição, ou "nenhum".
pub(crate) fn toques_ativos(toques: &[Toque; 2]) -> String {
    let ativos: Vec<String> = toques
        .iter()
        .enumerate()
        .filter(|(_, t)| t.ativo)
        .map(|(i, t)| format!("#{i} id {} em ({}, {})", t.id, t.x, t.y))
        .collect();
    if ativos.is_empty() {
        "nenhum".to_owned()
    } else {
        ativos.join("; ")
    }
}

/// "sim" ou "não".
pub(crate) fn sim_ou_nao(valor: bool) -> &'static str {
    if valor { "sim" } else { "não" }
}

/// Imprime todos os campos de uma [`Entrada`], com os sensores calibrados
/// quando há calibração.
pub(crate) fn imprimir_entrada(e: &Entrada, calibracao: Option<&Calibracao>) {
    println!("  transporte: {:?}", e.transporte);
    println!(
        "  analógico esquerdo: x = {}, y = {}",
        e.analogico_esquerdo.x, e.analogico_esquerdo.y
    );
    println!(
        "  analógico direito: x = {}, y = {}",
        e.analogico_direito.x, e.analogico_direito.y
    );
    println!("  gatilho esquerdo (L2): {}", e.gatilho_esquerdo);
    println!("  gatilho direito (R2): {}", e.gatilho_direito);
    println!("  sequência: {}", e.sequencia);
    println!("  direcional: {:?}", e.direcional);
    let botoes: Vec<String> = BOTOES
        .iter()
        .map(|(nome, pressionado)| format!("{nome} {}", sim_ou_nao(pressionado(e.botoes))))
        .collect();
    for grupo in botoes.chunks(5) {
        println!("  botões: {}", grupo.join(", "));
    }
    println!(
        "  giroscópio bruto (arfagem, guinada, rolagem): {:?}",
        e.giroscopio
    );
    if let Some(c) = calibracao {
        let g = c.giroscopio(e.giroscopio);
        let graus = g.map(|v| f64::from(v) / f64::from(GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO));
        println!(
            "  giroscópio calibrado: {g:?} = ({:.3}, {:.3}, {:.3}) °/s",
            graus[0], graus[1], graus[2]
        );
    }
    println!("  acelerômetro bruto (x, y, z): {:?}", e.acelerometro);
    if let Some(c) = calibracao {
        let a = c.acelerometro(e.acelerometro);
        let g = a.map(|v| f64::from(v) / f64::from(ACELEROMETRO_UNIDADES_POR_G));
        println!(
            "  acelerômetro calibrado: {a:?} = ({:.4}, {:.4}, {:.4}) g",
            g[0], g[1], g[2]
        );
    }
    println!(
        "  marca de tempo dos sensores: {}",
        e.marca_de_tempo_dos_sensores
    );
    for (i, t) in e.toques.iter().enumerate() {
        println!(
            "  toque {i}: ativo {}, id {}, x {}, y {}",
            sim_ou_nao(t.ativo),
            t.id,
            t.x,
            t.y
        );
    }
    println!(
        "  bateria: {}%, {:?}",
        e.bateria.percentual, e.bateria.estado
    );
    println!(
        "  fone conectado: {}; microfone conectado: {}; microfone no mudo: {}",
        sim_ou_nao(e.fone_conectado),
        sim_ou_nao(e.microfone_conectado),
        sim_ou_nao(e.microfone_no_mudo)
    );
}
