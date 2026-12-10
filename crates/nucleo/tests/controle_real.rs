//! Relatórios capturados de um DualSense real, por Bluetooth, em 08/12/2026,
//! com o controle parado sobre a mesa. Ao contrário dos testes de cada
//! módulo, estes bytes não foram montados à mão: vieram do aparelho.

use ds_nucleo::Transporte;
use ds_nucleo::calibracao::{ACELEROMETRO_UNIDADES_POR_G, Calibracao};
use ds_nucleo::entrada::{self, Direcional, ErroEntrada, EstadoDaBateria};

/// Relatório de configuração 0x05, 41 bytes, com o CRC nos quatro últimos.
const CALIBRACAO: [u8; 41] = [
    0x05, 0xF9, 0xFF, 0x0F, 0x00, 0xFA, 0xFF, 0xA6, 0x22, 0x4D, 0xDD, 0xC9, 0x22, 0x58, 0xDD, 0xB0,
    0x22, 0x51, 0xDD, 0x1C, 0x02, 0x1C, 0x02, 0xFD, 0x1F, 0xF0, 0xDF, 0xEB, 0x1E, 0xE9, 0xDE, 0xED,
    0x1F, 0xDA, 0xDF, 0x09, 0x00, 0x8D, 0x2B, 0x5D, 0x80,
];

/// Primeiro relatório de entrada completo (0x31) depois da calibração.
const ENTRADA_COMPLETA: [u8; 78] = [
    0x31, 0x41, 0x80, 0x80, 0x80, 0x7F, 0x00, 0x00, 0x01, 0x08, 0x00, 0x00, 0x00, 0x87, 0xD8, 0xE5,
    0x5E, 0xFF, 0xFF, 0x0B, 0x00, 0xFC, 0xFF, 0x1D, 0x00, 0x98, 0x1E, 0x0F, 0x05, 0x1C, 0xAC, 0xDF,
    0x02, 0x14, 0x80, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x09, 0x09, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x66, 0xB7, 0xDF, 0x02, 0x08, 0x00, 0x00, 0xC6, 0xD2, 0xB5, 0x5E, 0xD8, 0x61, 0x5E,
    0x9D, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xF9, 0xCD, 0xC1, 0x3E,
];

/// Relatório reduzido (0x01) que o controle manda por Bluetooth antes de a
/// calibração ser lida. O Windows o entrega num buffer de 78 bytes.
const ENTRADA_REDUZIDA: [u8; 78] = [
    0x01, 0x80, 0x80, 0x80, 0x7F, 0x08, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0xF8, 0x95, 0x3B,
    0x81, 0xFF, 0xFF, 0x06, 0x00, 0xFD, 0xFF, 0x84, 0x00, 0xAD, 0x1E, 0xAA, 0x05, 0xE0, 0x58, 0x50,
    0xC5, 0x20, 0x81, 0xC4, 0x75, 0x43, 0x80, 0x00, 0x00, 0x00, 0x2D, 0x09, 0x09, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x4F, 0x5D, 0x50, 0xC5, 0x29, 0x10, 0x00, 0xE9, 0xB9, 0xFE, 0xF3, 0xB2, 0x75, 0x34,
    0x14, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x28, 0x0F, 0xE6, 0xD9,
];

/// O mesmo controle por USB, em 09/12/2026: calibração sem CRC (os quatro
/// últimos bytes vêm zerados).
const CALIBRACAO_USB: [u8; 41] = [
    0x05, 0xF9, 0xFF, 0x0F, 0x00, 0xFA, 0xFF, 0xA6, 0x22, 0x4D, 0xDD, 0xC9, 0x22, 0x58, 0xDD, 0xB0,
    0x22, 0x51, 0xDD, 0x1C, 0x02, 0x1C, 0x02, 0xFD, 0x1F, 0xF0, 0xDF, 0xEB, 0x1E, 0xE9, 0xDE, 0xED,
    0x1F, 0xDA, 0xDF, 0x09, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// Relatório de entrada por USB (0x01, 64 bytes), controle parado e no cabo.
const ENTRADA_USB: [u8; 64] = [
    0x01, 0x81, 0x7E, 0x81, 0x7F, 0x00, 0x00, 0xCE, 0x08, 0x00, 0x00, 0x00, 0xDF, 0xB3, 0xDC, 0x2B,
    0xFF, 0xFF, 0x0A, 0x00, 0xFD, 0xFF, 0xC6, 0x07, 0xD6, 0x1D, 0xD4, 0xFB, 0x1D, 0xA7, 0xDB, 0x22,
    0x16, 0x89, 0x57, 0x40, 0x1C, 0x87, 0x50, 0x07, 0x00, 0xA5, 0x09, 0x09, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xBF, 0xDB, 0x22, 0x28, 0x08, 0x00, 0x12, 0x89, 0x22, 0x8C, 0x1A, 0x7D, 0x9A, 0x9C,
];

#[test]
fn a_entrada_real_por_usb_e_lida_com_os_campos_do_controle_parado() {
    let e = entrada::interpretar(&ENTRADA_USB).expect("o relatório real por USB tem de ser aceito");
    assert_eq!(e.transporte, Transporte::Usb);
    assert_eq!((e.analogico_esquerdo.x, e.analogico_esquerdo.y), (129, 126));
    assert_eq!((e.analogico_direito.x, e.analogico_direito.y), (129, 127));
    assert_eq!(e.sequencia, 0xCE);
    assert_eq!(e.direcional, Direcional::Neutro);
    assert_eq!(e.giroscopio, [-1, 10, -3]);
    assert_eq!(e.acelerometro, [1990, 7638, -1068]);
    assert_eq!(e.marca_de_tempo_dos_sensores, 0x22DB_A71D);
    assert!(!e.toques[0].ativo && !e.toques[1].ativo);
    assert_eq!(e.bateria.percentual, 100);
    assert_eq!(e.bateria.estado, EstadoDaBateria::Cheia);
}

#[test]
fn a_calibracao_por_usb_e_igual_a_do_bluetooth_sem_o_crc() {
    assert_eq!(CALIBRACAO_USB[..37], CALIBRACAO[..37]);
    let usb = Calibracao::interpretar(&CALIBRACAO_USB, Transporte::Usb).expect("calibração USB");
    let bluetooth =
        Calibracao::interpretar(&CALIBRACAO, Transporte::Bluetooth).expect("calibração Bluetooth");
    let e = entrada::interpretar(&ENTRADA_USB).expect("entrada USB");
    assert_eq!(
        usb.acelerometro(e.acelerometro),
        bluetooth.acelerometro(e.acelerometro)
    );
    assert_eq!(
        usb.giroscopio(e.giroscopio),
        bluetooth.giroscopio(e.giroscopio)
    );
}

#[test]
fn a_aceleracao_calibrada_por_usb_vale_um_g() {
    let calibracao =
        Calibracao::interpretar(&CALIBRACAO_USB, Transporte::Usb).expect("calibração USB");
    let e = entrada::interpretar(&ENTRADA_USB).expect("entrada USB");
    let [x, y, z] = calibracao.acelerometro(e.acelerometro).map(i64::from);
    let quadrado = x * x + y * y + z * z;
    let g = i64::from(ACELEROMETRO_UNIDADES_POR_G);
    assert!(quadrado > (g * 95 / 100).pow(2), "módulo abaixo de 0,95 g");
    assert!(quadrado < (g * 105 / 100).pow(2), "módulo acima de 1,05 g");
}

#[test]
fn o_crc_da_entrada_real_confere_e_os_campos_batem_com_o_controle_parado() {
    let e = entrada::interpretar(&ENTRADA_COMPLETA).expect("o relatório real tem de ser aceito");
    assert_eq!(e.transporte, Transporte::Bluetooth);
    assert_eq!((e.analogico_esquerdo.x, e.analogico_esquerdo.y), (128, 128));
    assert_eq!((e.analogico_direito.x, e.analogico_direito.y), (128, 127));
    assert_eq!(e.gatilho_esquerdo, 0);
    assert_eq!(e.gatilho_direito, 0);
    assert_eq!(e.direcional, Direcional::Neutro);
    assert!(!e.botoes.xis() && !e.botoes.ps() && !e.botoes.touchpad());
    assert_eq!(e.giroscopio, [-1, 11, -4]);
    assert_eq!(e.acelerometro, [29, 7832, 1295]);
    assert_eq!(e.marca_de_tempo_dos_sensores, 0x02DF_AC1C);
    assert!(!e.toques[0].ativo && !e.toques[1].ativo);
    assert_eq!(e.bateria.percentual, 85);
    assert_eq!(e.bateria.estado, EstadoDaBateria::Descarregando);
    assert!(!e.fone_conectado && !e.microfone_conectado);
}

#[test]
fn um_bit_trocado_na_entrada_real_e_recusado() {
    let mut r = ENTRADA_COMPLETA;
    r[20] ^= 0x01;
    assert_eq!(entrada::interpretar(&r), Err(ErroEntrada::CrcInvalido));
}

#[test]
fn o_relatorio_reduzido_real_e_reconhecido() {
    assert_eq!(
        entrada::interpretar(&ENTRADA_REDUZIDA),
        Err(ErroEntrada::ModoReduzido)
    );
}

#[test]
fn o_crc_da_calibracao_real_confere() {
    assert!(Calibracao::interpretar(&CALIBRACAO, Transporte::Bluetooth).is_ok());
    let mut errada = CALIBRACAO;
    errada[7] ^= 0x01;
    assert!(Calibracao::interpretar(&errada, Transporte::Bluetooth).is_err());
}

/// A conferência que não depende do nosso próprio código: um controle parado
/// mede a gravidade, então o vetor de aceleração calibrado vale 1 g.
#[test]
fn a_aceleracao_calibrada_do_controle_parado_vale_um_g() {
    let calibracao =
        Calibracao::interpretar(&CALIBRACAO, Transporte::Bluetooth).expect("calibração real");
    let e = entrada::interpretar(&ENTRADA_COMPLETA).expect("entrada real");
    let [x, y, z] = calibracao.acelerometro(e.acelerometro).map(i64::from);
    let quadrado = x * x + y * y + z * z;
    let g = i64::from(ACELEROMETRO_UNIDADES_POR_G);
    // Entre 0,95 g e 1,05 g, comparando os quadrados para ficar em inteiros.
    assert!(quadrado > (g * 95 / 100).pow(2), "módulo abaixo de 0,95 g");
    assert!(quadrado < (g * 105 / 100).pow(2), "módulo acima de 1,05 g");
}

#[test]
fn o_giroscopio_calibrado_do_controle_parado_fica_perto_de_zero() {
    let calibracao =
        Calibracao::interpretar(&CALIBRACAO, Transporte::Bluetooth).expect("calibração real");
    let e = entrada::interpretar(&ENTRADA_COMPLETA).expect("entrada real");
    // Menos de 2 graus por segundo em cada eixo (1024 unidades por grau por segundo).
    for eixo in calibracao.giroscopio(e.giroscopio) {
        assert!(eixo.abs() < 2 * 1024, "giroscópio parado deu {eixo}");
    }
}

/// Valores que a sonda mostrou com esta mesma calibração, conferidos à mão.
#[test]
fn a_calibracao_real_da_os_valores_conferidos_a_mao() {
    let calibracao =
        Calibracao::interpretar(&CALIBRACAO, Transporte::Bluetooth).expect("calibração real");
    assert_eq!(calibracao.acelerometro([25, 7844, 1284]), [33, 8121, 1310]);
    assert_eq!(calibracao.giroscopio([-2, 9, -3]), [-124, 559, -186]);
}

#[test]
fn o_contador_do_bluetooth_vem_dos_4_bits_altos_do_segundo_byte() {
    // O segundo byte do relatório capturado por Bluetooth vale 0x41.
    let bluetooth = entrada::interpretar(&ENTRADA_COMPLETA).expect("entrada Bluetooth");
    assert_eq!(bluetooth.contador_do_bluetooth, Some(4));
    let usb = entrada::interpretar(&ENTRADA_USB).expect("entrada USB");
    assert_eq!(usb.contador_do_bluetooth, None);
}

/// Relatório de versão (0x20) do mesmo controle, por Bluetooth, em 09/12/2026.
const VERSAO: [u8; 64] = [
    0x20, 0x4A, 0x75, 0x6C, 0x20, 0x20, 0x34, 0x20, 0x32, 0x30, 0x32, 0x35, 0x31, 0x30, 0x3A, 0x33,
    0x38, 0x3A, 0x34, 0x30, 0x03, 0x00, 0x0B, 0x00, 0x11, 0x08, 0x00, 0x00, 0x2A, 0x00, 0x10, 0x01,
    0x00, 0x48, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x30, 0x06, 0x00, 0x00,
    0x01, 0x00, 0x03, 0x00, 0x10, 0x10, 0x03, 0x00, 0x06, 0x00, 0x00, 0x00, 0xF6, 0x62, 0xCA, 0x2E,
];

#[test]
fn a_versao_real_e_lida_e_indica_a_vibracao_v2() {
    use ds_nucleo::saida::ModoDeVibracao;
    use ds_nucleo::versao::{Versao, VersaoDeRecursos};

    let v = Versao::interpretar(&VERSAO, Transporte::Bluetooth).expect("o CRC real confere");
    assert_eq!(&v.data_do_firmware, b"Jul  4 2025");
    assert_eq!(&v.hora_do_firmware, b"10:38:40");
    assert_eq!(v.hardware, 0x0000_0811);
    assert_eq!(v.firmware, 0x0110_002A);
    assert_eq!(
        v.recursos,
        VersaoDeRecursos {
            maior: 0x06,
            menor: 0x30
        }
    );
    assert_eq!(
        v.vibracao_indicada(ds_nucleo::ID_PRODUTO_DUALSENSE),
        ModoDeVibracao::V2
    );

    let mut errada = VERSAO;
    errada[44] ^= 0x01;
    assert!(Versao::interpretar(&errada, Transporte::Bluetooth).is_err());
}
