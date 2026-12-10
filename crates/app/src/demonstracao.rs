//! Um DualSense imaginário, para a tela ter o que mostrar sem controle ligado.
//!
//! [`relatorio`] monta, para cada instante, o relatório de entrada USB que um
//! controle de verdade mandaria se alguém mexesse em tudo devagar: analógicos
//! em círculo e em oito, gatilhos subindo e descendo, um botão por vez, dedos
//! no touchpad e sensores balançando. O relatório passa pelo mesmo
//! [`ds_nucleo::entrada::interpretar`] que lê o controle real.

use std::f64::consts::{PI, TAU};

/// Tamanho do relatório de entrada USB do DualSense.
pub const TAMANHO: usize = 64;

/// Identificador do relatório de entrada USB.
const ID_USB: u8 = 0x01;

/// O relógio dá a volta a cada dia, para não perder precisão com tempos enormes.
const VOLTA_DO_RELOGIO: f64 = 86_400.0;

/// Centro dos analógicos.
const CENTRO: f64 = 128.0;
/// Raio do movimento dos analógicos.
const RAIO: f64 = 105.0;
/// Período do círculo do analógico esquerdo, em segundos.
const PERIODO_ESQUERDO: f64 = 3.0;
/// Período do oito do analógico direito, em segundos.
const PERIODO_DIREITO: f64 = 4.0;
/// Acima deste curso o gatilho conta como clicado.
const CLIQUE_DO_GATILHO: u8 = 230;

/// Tempo que cada botão fica apertado, em segundos.
const BOTAO_APERTADO: f64 = 0.35;
/// Intervalo entre um botão e o próximo, em segundos.
const BOTAO_SOLTO: f64 = 0.12;
/// Duração da vez de cada botão.
const VEZ_DO_BOTAO: f64 = BOTAO_APERTADO + BOTAO_SOLTO;

/// Direcional sem nada apertado.
const DIRECIONAL_NEUTRO: u8 = 8;

/// Um botão do ciclo: bit num dos três bytes de botões (bytes 7, 8 e 9 do
/// corpo) ou um valor do direcional.
#[derive(Debug, Clone, Copy)]
enum Botao {
    /// Byte (0 a 2, a partir do byte 7 do corpo) e bit.
    Bit(usize, u8),
    /// Valor do nibble do direcional.
    Direcional(u8),
    /// Gatilho (0 esquerdo, 1 direito), puxado até o fundo e solto.
    Gatilho(usize),
}

/// Ordem em que os botões são apertados.
const CICLO: [Botao; 19] = [
    Botao::Bit(0, 7),     // triângulo
    Botao::Bit(0, 6),     // círculo
    Botao::Bit(0, 5),     // xis
    Botao::Bit(0, 4),     // quadrado
    Botao::Direcional(0), // cima
    Botao::Direcional(2), // direita
    Botao::Direcional(4), // baixo
    Botao::Direcional(6), // esquerda
    Botao::Bit(1, 0),     // L1
    Botao::Bit(1, 1),     // R1
    Botao::Gatilho(0),    // L2
    Botao::Gatilho(1),    // R2
    Botao::Bit(1, 6),     // L3
    Botao::Bit(1, 7),     // R3
    Botao::Bit(1, 4),     // Create
    Botao::Bit(1, 5),     // Options
    Botao::Bit(2, 0),     // PS
    Botao::Bit(2, 1),     // touchpad
    Botao::Bit(2, 2),     // mudo
];

/// Duração de um ciclo do touchpad: o dedo fica 3 s e levanta 1 s.
const CICLO_DO_TOUCHPAD: f64 = 4.0;
/// Tempo do dedo no touchpad em cada ciclo.
const DEDO_ABAIXADO: f64 = 3.0;
/// Trecho do ciclo em que o segundo dedo aparece.
const SEGUNDO_DEDO: (f64, f64) = (1.0, 2.5);

/// Relatórios por segundo, para o contador de sequência.
const RELATORIOS_POR_SEGUNDO: f64 = 250.0;
/// O relógio dos sensores conta terços de microssegundo.
const TIQUES_POR_SEGUNDO: f64 = 3_000_000.0;

/// Bateria descarregando (nibble alto 0), nível 7 (nibble baixo): o núcleo
/// lê 75 %, o mais perto de 72 % que o controle sabe dizer.
const STATUS_DA_BATERIA: u8 = 0x07;

/// Relatório de entrada USB (id 0x01, 64 bytes) de um DualSense imaginário
/// no instante `segundos`, pronto para [`ds_nucleo::entrada::interpretar`].
///
/// Tempo inválido ou negativo conta como zero; o tempo dá a volta a cada dia.
#[must_use]
pub fn relatorio(segundos: f64) -> [u8; TAMANHO] {
    let t = tempo(segundos);
    let mut r = [0u8; TAMANHO];
    r[0] = ID_USB;
    let c = &mut r[1..];

    // Analógico esquerdo em círculo.
    let a = TAU * t / PERIODO_ESQUERDO;
    c[0] = byte(CENTRO + RAIO * a.cos());
    c[1] = byte(CENTRO + RAIO * a.sin());
    // Analógico direito em oito deitado.
    let a = TAU * t / PERIODO_DIREITO;
    c[2] = byte(CENTRO + RAIO * a.sin());
    c[3] = byte(CENTRO + RAIO * 0.75 * (2.0 * a).sin());

    // Gatilhos: soltos, a não ser na vez de cada um.
    let [l2, r2] = gatilhos(t);
    c[4] = l2;
    c[5] = r2;

    c[6] = ((t * RELATORIOS_POR_SEGUNDO) as u64 % 256) as u8;

    // Botões: direcional neutro, a não ser que seja a vez dele.
    let mut botoes = [DIRECIONAL_NEUTRO, 0, 0];
    if l2 > CLIQUE_DO_GATILHO {
        botoes[1] |= 1 << 2;
    }
    if r2 > CLIQUE_DO_GATILHO {
        botoes[1] |= 1 << 3;
    }
    match botao_da_vez(t) {
        Some(Botao::Bit(i, bit)) => botoes[i] |= 1 << bit,
        Some(Botao::Direcional(valor)) => botoes[0] = (botoes[0] & 0xF0) | valor,
        Some(Botao::Gatilho(_)) | None => {}
    }
    c[7..10].copy_from_slice(&botoes);

    // Sensores: giroscópio balançando, acelerômetro com a gravidade em y.
    let giroscopio = [
        600.0 * (TAU * t / 3.7).sin(),
        450.0 * (TAU * t / 5.3).sin(),
        300.0 * (TAU * t / 2.9).cos(),
    ];
    let acelerometro = [
        1200.0 * (TAU * t / 6.1).sin(),
        8192.0 + 400.0 * (TAU * t / 4.3).cos(),
        900.0 * (TAU * t / 7.9).sin(),
    ];
    for (i, valor) in giroscopio.into_iter().chain(acelerometro).enumerate() {
        let inicio = 15 + 2 * i;
        c[inicio..inicio + 2].copy_from_slice(&i16_de(valor).to_le_bytes());
    }
    let tiques = (t * TIQUES_POR_SEGUNDO) as u64 as u32;
    c[27..31].copy_from_slice(&tiques.to_le_bytes());

    // Touchpad.
    let [primeiro, segundo] = toques(t);
    c[32..36].copy_from_slice(&primeiro);
    c[36..40].copy_from_slice(&segundo);

    c[52] = STATUS_DA_BATERIA;
    // Sem fone, sem microfone, sem mudo.
    c[53] = 0;
    r
}

/// Leva o tempo para a faixa de 0 a um dia.
fn tempo(segundos: f64) -> f64 {
    if segundos.is_finite() && segundos > 0.0 {
        segundos % VOLTA_DO_RELOGIO
    } else {
        0.0
    }
}

/// Arredonda para o byte mais próximo, sem passar das bordas.
fn byte(valor: f64) -> u8 {
    valor.round().clamp(0.0, 255.0) as u8
}

/// Arredonda para o `i16` mais próximo, sem passar das bordas.
fn i16_de(valor: f64) -> i16 {
    valor
        .round()
        .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
}

/// Botão apertado no instante `t`, se algum.
fn botao_da_vez(t: f64) -> Option<Botao> {
    let vez = (t / VEZ_DO_BOTAO) as u64;
    let dentro = t - vez as f64 * VEZ_DO_BOTAO;
    if dentro >= BOTAO_APERTADO {
        return None;
    }
    CICLO.get((vez % CICLO.len() as u64) as usize).copied()
}

/// Curso dos dois gatilhos no instante `t`: na vez de um deles, ele desce até
/// o fundo e volta, em meia senoide.
fn gatilhos(t: f64) -> [u8; 2] {
    let vez = (t / VEZ_DO_BOTAO) as u64;
    let dentro = t - vez as f64 * VEZ_DO_BOTAO;
    let mut curso = [0u8; 2];
    if let Some(Botao::Gatilho(lado)) = botao_da_vez(t)
        && let Some(destino) = curso.get_mut(lado)
    {
        *destino = byte(255.0 * (PI * dentro / BOTAO_APERTADO).sin());
    }
    curso
}

/// Os dois pontos de toque, já nos 4 bytes do relatório.
fn toques(t: f64) -> [[u8; 4]; 2] {
    let ciclo = (t / CICLO_DO_TOUCHPAD) as u64;
    let dentro = t - ciclo as f64 * CICLO_DO_TOUCHPAD;
    // Cada toque novo ganha um número novo; o segundo dedo fica com o ímpar.
    let id = ((ciclo * 2) % 128) as u8;

    // Primeiro dedo: elipse larga em volta do centro.
    let a = TAU * t / DEDO_ABAIXADO;
    let primeiro = ponto(
        dentro < DEDO_ABAIXADO,
        id,
        960.0 + 780.0 * a.cos(),
        540.0 + 380.0 * a.sin(),
    );

    // Segundo dedo: círculo pequeno no canto de cima à direita.
    let b = TAU * t / 1.5;
    let segundo = ponto(
        (SEGUNDO_DEDO.0..SEGUNDO_DEDO.1).contains(&dentro),
        id + 1,
        1650.0 + 150.0 * b.cos(),
        200.0 + 120.0 * b.sin(),
    );
    [primeiro, segundo]
}

/// Codifica um ponto de toque como o controle manda.
fn ponto(ativo: bool, id: u8, x: f64, y: f64) -> [u8; 4] {
    let x = x.round().clamp(0.0, 1919.0) as u16;
    let y = y.round().clamp(0.0, 1079.0) as u16;
    let inativo = if ativo { 0 } else { 0x80 };
    [
        inativo | (id & 0x7F),
        (x & 0xFF) as u8,
        ((x >> 8) & 0x0F) as u8 | ((y & 0x0F) << 4) as u8,
        (y >> 4) as u8,
    ]
}

#[cfg(test)]
mod testes {
    use super::*;
    use ds_nucleo::Transporte;
    use ds_nucleo::entrada::{
        ALTURA_DO_TOUCHPAD, Direcional, Entrada, EstadoDaBateria, LARGURA_DO_TOUCHPAD, interpretar,
    };

    fn ler(t: f64) -> Entrada {
        interpretar(&relatorio(t)).expect("relatório válido")
    }

    /// Instante no meio da vez do botão `i` do ciclo.
    fn meio_da_vez(i: usize) -> f64 {
        i as f64 * VEZ_DO_BOTAO + BOTAO_APERTADO / 2.0
    }

    /// Nomes dos botões apertados.
    fn apertados(e: &Entrada) -> Vec<&'static str> {
        let b = e.botoes;
        let todos = [
            ("triângulo", b.triangulo()),
            ("círculo", b.circulo()),
            ("xis", b.xis()),
            ("quadrado", b.quadrado()),
            ("cima", e.direcional == Direcional::Cima),
            ("direita", e.direcional == Direcional::Direita),
            ("baixo", e.direcional == Direcional::Baixo),
            ("esquerda", e.direcional == Direcional::Esquerda),
            ("L1", b.l1()),
            ("R1", b.r1()),
            ("L2", b.l2()),
            ("R2", b.r2()),
            ("L3", b.l3()),
            ("R3", b.r3()),
            ("Create", b.create()),
            ("Options", b.options()),
            ("PS", b.ps()),
            ("touchpad", b.touchpad()),
            ("mudo", b.mudo()),
        ];
        todos.iter().filter(|(_, a)| *a).map(|(n, _)| *n).collect()
    }

    #[test]
    fn todo_instante_vira_um_relatorio_usb_valido() {
        for passo in 0..=1200 {
            let t = f64::from(passo) * 0.05;
            let r = relatorio(t);
            assert_eq!(r.len(), TAMANHO);
            let e = interpretar(&r).unwrap_or_else(|erro| panic!("{erro:?} em {t}"));
            assert_eq!(e.transporte, Transporte::Usb);
            assert_eq!(e.contador_do_bluetooth, None);
            assert_eq!(e.bateria.percentual, 75);
            assert_eq!(e.bateria.estado, EstadoDaBateria::Descarregando);
            assert!(!e.fone_conectado && !e.microfone_conectado && !e.microfone_no_mudo);
            assert!(apertados(&e).len() <= 1, "{:?} em {t}", apertados(&e));
            assert_eq!(e.botoes.l2(), e.gatilho_esquerdo > CLIQUE_DO_GATILHO);
            assert_eq!(e.botoes.r2(), e.gatilho_direito > CLIQUE_DO_GATILHO);
            for toque in e.toques {
                assert!(toque.x < LARGURA_DO_TOUCHPAD && toque.y < ALTURA_DO_TOUCHPAD);
            }
            // Acelerômetro com a gravidade em y.
            assert!((7700..=8700).contains(&e.acelerometro[1]));
        }
    }

    #[test]
    fn um_botao_por_vez_na_ordem_do_ciclo() {
        let ordem = [
            "triângulo",
            "círculo",
            "xis",
            "quadrado",
            "cima",
            "direita",
            "baixo",
            "esquerda",
            "L1",
            "R1",
            "L2",
            "R2",
            "L3",
            "R3",
            "Create",
            "Options",
            "PS",
            "touchpad",
            "mudo",
        ];
        for volta in 0..2 {
            for (i, nome) in ordem.iter().enumerate() {
                let t = meio_da_vez(volta * CICLO.len() + i);
                let e = ler(t);
                assert_eq!(apertados(&e), [*nome], "em {t}");
                // No intervalo depois dele, nada apertado.
                let solto = ler(t + BOTAO_APERTADO / 2.0 + BOTAO_SOLTO / 2.0);
                assert!(apertados(&solto).is_empty(), "em {t}");
                assert_eq!(solto.direcional, Direcional::Neutro);
            }
        }
    }

    #[test]
    fn dedo_no_touchpad_levanta_e_volta_com_outro_numero() {
        let abaixado = ler(0.5);
        assert!(abaixado.toques[0].ativo);
        assert!(!abaixado.toques[1].ativo);
        let dois = ler(1.5);
        assert!(dois.toques[0].ativo && dois.toques[1].ativo);
        assert_ne!(dois.toques[0].id, dois.toques[1].id);
        // O segundo dedo fica em outra região.
        assert!(dois.toques[1].x > 1400 && dois.toques[1].y < 400);
        let levantado = ler(3.5);
        assert!(!levantado.toques[0].ativo && !levantado.toques[1].ativo);
        let de_novo = ler(4.5);
        assert!(de_novo.toques[0].ativo);
        assert_ne!(de_novo.toques[0].id, abaixado.toques[0].id);
        // O dedo anda.
        assert_ne!(
            (ler(0.2).toques[0].x, ler(0.2).toques[0].y),
            (ler(1.2).toques[0].x, ler(1.2).toques[0].y)
        );
    }

    #[test]
    fn analogicos_gatilhos_e_sequencia_mudam_com_o_tempo() {
        let a = ler(0.0);
        let b = ler(0.7);
        assert_ne!(a.analogico_esquerdo, b.analogico_esquerdo);
        assert_ne!(a.analogico_direito, b.analogico_direito);
        assert_ne!(a.sequencia, b.sequencia);
        assert_ne!(a.giroscopio, b.giroscopio);
        // Fora da vez deles, os gatilhos ficam soltos.
        assert_eq!((a.gatilho_esquerdo, a.gatilho_direito), (0, 0));
        // Na vez do L2 ele chega ao fundo e clica; o R2 fica solto.
        let l2 = ler(meio_da_vez(10));
        assert_eq!((l2.gatilho_esquerdo, l2.gatilho_direito), (255, 0));
        assert!(l2.botoes.l2() && !l2.botoes.r2());
        let r2 = ler(meio_da_vez(11));
        assert_eq!((r2.gatilho_esquerdo, r2.gatilho_direito), (0, 255));
        // Analógico esquerdo começa à direita do centro.
        assert_eq!((a.analogico_esquerdo.x, a.analogico_esquerdo.y), (233, 128));
        // Ao longo de um período, os analógicos e gatilhos cobrem a faixa.
        let (mut menor, mut maior) = (u8::MAX, 0);
        for passo in 0..300 {
            let x = ler(f64::from(passo) * 0.01).analogico_esquerdo.x;
            menor = menor.min(x);
            maior = maior.max(x);
        }
        assert!(menor <= 25 && maior >= 231, "{menor}..{maior}");
    }

    #[test]
    fn tempos_absurdos_nao_entram_em_panico() {
        for t in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -1.0,
            -1e300,
            f64::MAX,
            f64::MIN_POSITIVE,
            1e15,
        ] {
            let e = interpretar(&relatorio(t)).expect("relatório válido");
            assert_eq!(e.transporte, Transporte::Usb);
        }
        assert_eq!(relatorio(f64::NAN), relatorio(0.0));
        assert_eq!(relatorio(-3.0), relatorio(0.0));
    }
}
