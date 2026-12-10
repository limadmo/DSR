//! Calibração dos sensores de movimento.
//!
//! O controle traz de fábrica a calibração do giroscópio e do acelerômetro
//! num relatório de configuração (feature) de [`TAMANHO`] bytes. Este módulo
//! lê esse relatório e converte as leituras brutas que [`crate::entrada`]
//! entrega para unidades fixas: [`GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO`]
//! e [`ACELEROMETRO_UNIDADES_POR_G`].
//!
//! Cada eixo calibrado vale `numerador * (bruto - vies) / denominador`. A conta
//! é feita em 64 bits, trunca em direção a zero e satura em `i32`. No
//! giroscópio o viés lido do relatório não é subtraído da leitura: ele só
//! entra no denominador, como faz o driver do Linux.
//!
//! Controles clonados ou com calibração vazia dão denominador zero. Nesse
//! caso o eixo usa uma escala de reserva, que leva a faixa inteira do `i16`
//! a ±2048 °/s no giroscópio e a ±4 g no acelerômetro.

use crate::Transporte;
use crate::crc::{SEMENTE_CONFIGURACAO, crc32_com_semente};

/// Identificador do relatório de calibração.
pub const ID_DO_RELATORIO: u8 = 0x05;
/// Tamanho do relatório de calibração, com o byte de identificador. No
/// Bluetooth, os quatro últimos bytes são o CRC32.
pub const TAMANHO: usize = 41;

/// Resolução do giroscópio calibrado: unidades por grau por segundo.
pub const GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO: i32 = 1024;
/// Resolução do acelerômetro calibrado: unidades por g.
pub const ACELEROMETRO_UNIDADES_POR_G: i32 = 8192;

/// Denominador de reserva: o maior `i16`.
const DENOMINADOR_DE_RESERVA: i32 = i16::MAX as i32;

/// Eixo do giroscópio sem calibração válida: ±2048 °/s na faixa do `i16`.
const RESERVA_DO_GIROSCOPIO: Eixo = Eixo {
    vies: 0,
    numerador: 2048 * GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO,
    denominador: DENOMINADOR_DE_RESERVA,
};

/// Eixo do acelerômetro sem calibração válida: ±4 g na faixa do `i16`.
const RESERVA_DO_ACELEROMETRO: Eixo = Eixo {
    vies: 0,
    numerador: 4 * ACELEROMETRO_UNIDADES_POR_G,
    denominador: DENOMINADOR_DE_RESERVA,
};

/// Motivo de o relatório de calibração não ter sido lido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroCalibracao {
    /// Menos de [`TAMANHO`] bytes ou identificador diferente de
    /// [`ID_DO_RELATORIO`].
    RelatorioDesconhecido,
    /// O CRC do relatório por Bluetooth não confere.
    CrcInvalido,
}

/// Calibração do giroscópio e do acelerômetro de um controle.
///
/// Leia uma vez, com [`Calibracao::interpretar`], e aplique a cada relatório
/// de entrada com [`Calibracao::giroscopio`] e [`Calibracao::acelerometro`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Calibracao {
    /// Arfagem, guinada e rolagem, na ordem de [`crate::entrada::Entrada::giroscopio`].
    eixos_do_giroscopio: [Eixo; 3],
    /// Eixos x, y e z, na ordem de [`crate::entrada::Entrada::acelerometro`].
    eixos_do_acelerometro: [Eixo; 3],
}

impl Calibracao {
    /// Calibração de reserva, para quando o controle não manda a dele: a faixa
    /// nominal dos sensores, ±2048 °/s e ±4 g, sem viés.
    pub const RESERVA: Self = Self {
        eixos_do_giroscopio: [RESERVA_DO_GIROSCOPIO; 3],
        eixos_do_acelerometro: [RESERVA_DO_ACELEROMETRO; 3],
    };

    /// Lê o relatório de calibração, com o byte de identificador na frente.
    ///
    /// Só os [`TAMANHO`] primeiros bytes são usados; o resto do buffer é
    /// ignorado. No Bluetooth o CRC é conferido; no USB não há CRC.
    ///
    /// # Errors
    ///
    /// [`ErroCalibracao::RelatorioDesconhecido`] quando o buffer é curto ou o
    /// identificador não é o da calibração; [`ErroCalibracao::CrcInvalido`]
    /// quando o CRC do Bluetooth não confere.
    pub fn interpretar(dados: &[u8], transporte: Transporte) -> Result<Self, ErroCalibracao> {
        let r = match dados.first_chunk::<TAMANHO>() {
            Some(r) if r[0] == ID_DO_RELATORIO => r,
            _ => return Err(ErroCalibracao::RelatorioDesconhecido),
        };
        if transporte == Transporte::Bluetooth {
            let (conteudo, crc) = r
                .split_last_chunk::<4>()
                .ok_or(ErroCalibracao::RelatorioDesconhecido)?;
            if crc32_com_semente(SEMENTE_CONFIGURACAO, conteudo) != u32::from_le_bytes(*crc) {
                return Err(ErroCalibracao::CrcInvalido);
            }
        }

        // Soma de dois i16: no máximo 65536 em módulo.
        let velocidade_2x = i32::from(i16_em!(r, 19)).saturating_add(i32::from(i16_em!(r, 21)));
        Ok(Self {
            // Viés em 1, 3 e 5; (mais, menos) em 7/9, 11/13 e 15/17.
            eixos_do_giroscopio: [
                Eixo::do_giroscopio(velocidade_2x, i16_em!(r, 1), i16_em!(r, 7), i16_em!(r, 9)),
                Eixo::do_giroscopio(velocidade_2x, i16_em!(r, 3), i16_em!(r, 11), i16_em!(r, 13)),
                Eixo::do_giroscopio(velocidade_2x, i16_em!(r, 5), i16_em!(r, 15), i16_em!(r, 17)),
            ],
            // (mais, menos) em 23/25, 27/29 e 31/33.
            eixos_do_acelerometro: [
                Eixo::do_acelerometro(i16_em!(r, 23), i16_em!(r, 25)),
                Eixo::do_acelerometro(i16_em!(r, 27), i16_em!(r, 29)),
                Eixo::do_acelerometro(i16_em!(r, 31), i16_em!(r, 33)),
            ],
        })
    }

    /// Giroscópio calibrado, em 1/[`GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO`]
    /// de grau por segundo, na ordem arfagem, guinada, rolagem.
    #[must_use]
    pub fn giroscopio(&self, bruto: [i16; 3]) -> [i32; 3] {
        aplicar_aos_tres(self.eixos_do_giroscopio, bruto)
    }

    /// Acelerômetro calibrado, em 1/[`ACELEROMETRO_UNIDADES_POR_G`] de g, na
    /// ordem x, y, z.
    #[must_use]
    pub fn acelerometro(&self, bruto: [i16; 3]) -> [i32; 3] {
        aplicar_aos_tres(self.eixos_do_acelerometro, bruto)
    }
}

fn aplicar_aos_tres(eixos: [Eixo; 3], bruto: [i16; 3]) -> [i32; 3] {
    let [a, b, c] = eixos;
    let [x, y, z] = bruto;
    [a.aplicar(x), b.aplicar(y), c.aplicar(z)]
}

/// Calibração de um eixo: `numerador * (bruto - vies) / denominador`.
///
/// O denominador nunca é zero: os construtores trocam esse caso pela reserva.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Eixo {
    vies: i32,
    numerador: i32,
    denominador: i32,
}

impl Eixo {
    /// O viés lido só entra no denominador; o viés aplicado é sempre zero.
    fn do_giroscopio(velocidade_2x: i32, vies_lido: i16, mais: i16, menos: i16) -> Self {
        let vies_lido = i32::from(vies_lido);
        // Cada diferença tem no máximo 65535 em módulo; a soma cabe em i32.
        let denominador = i32::from(mais)
            .saturating_sub(vies_lido)
            .saturating_abs()
            .saturating_add(i32::from(menos).saturating_sub(vies_lido).saturating_abs());
        if denominador == 0 {
            return RESERVA_DO_GIROSCOPIO;
        }
        Self {
            vies: 0,
            // No máximo 65536 * 1024 = 2^26 em módulo.
            numerador: velocidade_2x.saturating_mul(GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO),
            denominador,
        }
    }

    /// `mais` e `menos` são as leituras a +1 g e a -1 g. O denominador é
    /// negativo quando o controle tem `menos > mais`.
    fn do_acelerometro(mais: i16, menos: i16) -> Self {
        // No máximo 65535 em módulo.
        let faixa_2g = i32::from(mais).saturating_sub(i32::from(menos));
        if faixa_2g == 0 {
            return RESERVA_DO_ACELEROMETRO;
        }
        Self {
            // A divisão trunca em direção a zero; o resultado sempre cabe em i16.
            vies: i32::from(mais).saturating_sub(faixa_2g / 2),
            numerador: 2 * ACELEROMETRO_UNIDADES_POR_G,
            denominador: faixa_2g,
        }
    }

    fn aplicar(self, bruto: i16) -> i32 {
        let deslocado = i64::from(bruto).saturating_sub(i64::from(self.vies));
        // No máximo 2^26 * 2^16 em módulo; a saturação é só garantia extra.
        let produto = i64::from(self.numerador).saturating_mul(deslocado);
        // `checked_div` só falha com denominador zero, que os construtores evitam.
        let Some(quociente) = produto.checked_div(i64::from(self.denominador)) else {
            return 0;
        };
        i32::try_from(quociente).unwrap_or(if quociente < 0 { i32::MIN } else { i32::MAX })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Os 17 campos do relatório, gravados nos deslocamentos 1, 3, 5, …, 33.
    #[derive(Clone, Copy)]
    struct Campos {
        /// Viés do giroscópio: arfagem, guinada, rolagem.
        vies: [i16; 3],
        /// (mais, menos) do giroscópio: arfagem, guinada, rolagem.
        giroscopio: [(i16, i16); 3],
        /// (mais, menos) da velocidade de referência.
        velocidade: (i16, i16),
        /// (mais, menos) do acelerômetro: x, y, z.
        acelerometro: [(i16, i16); 3],
    }

    impl Campos {
        /// Giroscópio de ±1000 a 540 °/s; acelerômetro de ±8192 sem viés.
        const REDONDOS: Self = Self {
            vies: [0; 3],
            giroscopio: [(1000, -1000); 3],
            velocidade: (540, 540),
            acelerometro: [(8192, -8192); 3],
        };

        fn em_ordem(self) -> [i16; 17] {
            let [v0, v1, v2] = self.vies;
            let [(g0m, g0n), (g1m, g1n), (g2m, g2n)] = self.giroscopio;
            let (vm, vn) = self.velocidade;
            let [(a0m, a0n), (a1m, a1n), (a2m, a2n)] = self.acelerometro;
            [
                v0, v1, v2, g0m, g0n, g1m, g1n, g2m, g2n, vm, vn, a0m, a0n, a1m, a1n, a2m, a2n,
            ]
        }

        fn de_ordem(v: [i16; 17]) -> Self {
            Self {
                vies: [v[0], v[1], v[2]],
                giroscopio: [(v[3], v[4]), (v[5], v[6]), (v[7], v[8])],
                velocidade: (v[9], v[10]),
                acelerometro: [(v[11], v[12]), (v[13], v[14]), (v[15], v[16])],
            }
        }

        fn relatorio(self, transporte: Transporte) -> [u8; TAMANHO] {
            let mut r = [0u8; TAMANHO];
            r[0] = ID_DO_RELATORIO;
            for (i, valor) in self.em_ordem().into_iter().enumerate() {
                let d = 1 + 2 * i;
                r[d..d + 2].copy_from_slice(&valor.to_le_bytes());
            }
            if transporte == Transporte::Bluetooth {
                selar_crc(&mut r);
            }
            r
        }

        fn calibracao(self) -> Calibracao {
            Calibracao::interpretar(&self.relatorio(Transporte::Usb), Transporte::Usb).unwrap()
        }
    }

    fn selar_crc(r: &mut [u8; TAMANHO]) {
        let crc = crc32_com_semente(SEMENTE_CONFIGURACAO, &r[..TAMANHO - 4]);
        r[TAMANHO - 4..].copy_from_slice(&crc.to_le_bytes());
    }

    fn gravar(r: &mut [u8; TAMANHO], deslocamento: usize, valor: i16) {
        r[deslocamento..deslocamento + 2].copy_from_slice(&valor.to_le_bytes());
    }

    #[test]
    fn calibracao_redonda_do_giroscopio() {
        // (540 + 540) * 1024 / (1000 + 1000): bruto 1000 vira 540 °/s.
        let c = Campos::REDONDOS.calibracao();
        assert_eq!(c.giroscopio([1000; 3]), [552_960; 3]);
        assert_eq!(c.giroscopio([-1000; 3]), [-552_960; 3]);
        assert_eq!(c.giroscopio([0; 3]), [0; 3]);
        assert_eq!(552_960, 540 * GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO);
    }

    #[test]
    fn calibracao_redonda_do_acelerometro() {
        let c = Campos::REDONDOS.calibracao();
        assert_eq!(c.acelerometro([8192; 3]), [ACELEROMETRO_UNIDADES_POR_G; 3]);
        assert_eq!(
            c.acelerometro([-8192; 3]),
            [-ACELEROMETRO_UNIDADES_POR_G; 3]
        );
        assert_eq!(c.acelerometro([0; 3]), [0; 3]);
    }

    #[test]
    fn acelerometro_com_vies_desconta_o_centro() {
        // Faixa de 16384, viés 8292 - 8192 = 100.
        let c = Campos {
            acelerometro: [(8292, -8092); 3],
            ..Campos::REDONDOS
        }
        .calibracao();
        assert_eq!(c.acelerometro([100; 3]), [0; 3]);
        assert_eq!(c.acelerometro([8292; 3]), [8192; 3]);
        assert_eq!(c.acelerometro([-8092; 3]), [-8192; 3]);
    }

    #[test]
    fn vies_do_giroscopio_so_entra_no_denominador() {
        // Viés 2000 com ±1000: denominador |1000 - 2000| + |-1000 - 2000| = 4000.
        let c = Campos {
            vies: [2000; 3],
            ..Campos::REDONDOS
        }
        .calibracao();
        assert_eq!(c.giroscopio([1000; 3]), [276_480; 3]);
        // A leitura não é deslocada pelo viés: zero continua zero.
        assert_eq!(c.giroscopio([0; 3]), [0; 3]);

        // Viés dentro da faixa não muda o denominador (continua 2000).
        let dentro = Campos {
            vies: [100; 3],
            ..Campos::REDONDOS
        }
        .calibracao();
        assert_eq!(dentro.giroscopio([1000; 3]), [552_960; 3]);
        assert_eq!(dentro.giroscopio([0; 3]), [0; 3]);
    }

    #[test]
    fn denominador_zero_no_giroscopio_usa_a_reserva() {
        // A guinada tem mais = menos = viés: denominador zero.
        let c = Campos {
            vies: [0, 7, 0],
            giroscopio: [(1000, -1000), (7, 7), (1000, -1000)],
            ..Campos::REDONDOS
        }
        .calibracao();
        // Reserva: 2048 * 1024 / 32767, sem usar a velocidade de referência.
        assert_eq!(c.giroscopio([1000, 32767, 1000])[1], 2048 * 1024);
        assert_eq!(c.giroscopio([0, 1000, 0]), [0, 64_001, 0]);
        assert_eq!(
            c.giroscopio([1000, -32767, 1000]),
            [552_960, -2048 * 1024, 552_960]
        );

        let tudo_zero = Campos {
            vies: [0; 3],
            giroscopio: [(0, 0); 3],
            velocidade: (0, 0),
            ..Campos::REDONDOS
        }
        .calibracao();
        assert_eq!(tudo_zero.giroscopio([32767; 3]), [2048 * 1024; 3]);
    }

    #[test]
    fn denominador_zero_no_acelerometro_usa_a_reserva() {
        // y com mais = menos: faixa zero, viés zero, 4 * 8192 / 32767.
        let c = Campos {
            acelerometro: [(8192, -8192), (5000, 5000), (8192, -8192)],
            ..Campos::REDONDOS
        }
        .calibracao();
        assert_eq!(c.acelerometro([0, 32767, 0]), [0, 32768, 0]);
        // O viés de reserva é zero, não os 5000 lidos.
        assert_eq!(c.acelerometro([0; 3]), [0; 3]);
        // 32768 * -32768 / 32767 = -32769,00003…
        assert_eq!(
            c.acelerometro([8192, i16::MIN, -8192]),
            [8192, -32769, -8192]
        );
    }

    #[test]
    fn denominador_negativo_da_o_sinal_certo() {
        // Acelerômetro invertido: menos > mais. Faixa -16384, viés 100.
        let c = Campos {
            acelerometro: [(-8092, 8292); 3],
            ..Campos::REDONDOS
        }
        .calibracao();
        // A leitura no ponto "mais" é +1 g, mesmo sendo negativa.
        assert_eq!(c.acelerometro([-8092; 3]), [8192; 3]);
        assert_eq!(c.acelerometro([8292; 3]), [-8192; 3]);
        assert_eq!(c.acelerometro([100; 3]), [0; 3]);

        // Giroscópio com velocidade de referência negativa: numerador negativo.
        let g = Campos {
            velocidade: (-540, -540),
            ..Campos::REDONDOS
        }
        .calibracao();
        assert_eq!(g.giroscopio([1000; 3]), [-552_960; 3]);
        assert_eq!(g.giroscopio([-1000; 3]), [552_960; 3]);
    }

    #[test]
    fn divisao_trunca_em_direcao_a_zero() {
        // Faixa 3: viés 3 - 3/2 = 2. Bruto 0: 16384 * -2 / 3 = -10922,67.
        let positivo = Campos {
            acelerometro: [(3, 0); 3],
            ..Campos::REDONDOS
        }
        .calibracao();
        assert_eq!(positivo.acelerometro([0; 3]), [-10_922; 3]);

        // Faixa -3: -3/2 trunca para -1, viés 0 - (-1) = 1.
        // Bruto 0: 16384 * -1 / -3 = 5461,33. Bruto 3: 16384 * 2 / -3 = -10922,67.
        let negativo = Campos {
            acelerometro: [(0, 3); 3],
            ..Campos::REDONDOS
        }
        .calibracao();
        assert_eq!(negativo.acelerometro([0, 3, 0]), [5461, -10_922, 5461]);
    }

    #[test]
    fn cada_campo_sai_do_seu_deslocamento() {
        // Gravado à mão, sem o auxiliar dos testes, com um valor por eixo.
        let mut r = [0u8; TAMANHO];
        r[0] = ID_DO_RELATORIO;
        gravar(&mut r, 7, 1000); // arfagem: denominador 2000
        gravar(&mut r, 9, -1000);
        gravar(&mut r, 11, 2000); // guinada: denominador 4000
        gravar(&mut r, 13, -2000);
        gravar(&mut r, 15, 500); // rolagem: denominador 1000
        gravar(&mut r, 17, -500);
        gravar(&mut r, 19, 540);
        gravar(&mut r, 21, 540);
        gravar(&mut r, 23, 8192); // x: identidade
        gravar(&mut r, 25, -8192);
        gravar(&mut r, 27, 4096); // y: dobra
        gravar(&mut r, 29, -4096);
        gravar(&mut r, 31, 8292); // z: viés 100
        gravar(&mut r, 33, -8092);
        let c = Calibracao::interpretar(&r, Transporte::Usb).unwrap();
        assert_eq!(c.giroscopio([1000; 3]), [552_960, 276_480, 1_105_920]);
        assert_eq!(c.acelerometro([1000; 3]), [1000, 2000, 900]);

        // Viés do giroscópio em 1, 3 e 5, um eixo de cada vez. Viés 3000 fica
        // fora da faixa dos três eixos e leva o denominador a 6000 em todos.
        for (eixo, deslocamento) in [(0usize, 1usize), (1, 3), (2, 5)] {
            let mut com_vies = r;
            gravar(&mut com_vies, deslocamento, 3000);
            let c = Calibracao::interpretar(&com_vies, Transporte::Usb).unwrap();
            let mut esperado = [552_960, 276_480, 1_105_920];
            esperado[eixo] = 184_320;
            assert_eq!(c.giroscopio([1000; 3]), esperado, "viés em {deslocamento}");
        }
    }

    #[test]
    fn valores_extremos_nao_entram_em_panico() {
        const EXTREMOS: [i16; 9] = [
            i16::MIN,
            i16::MIN + 1,
            -8192,
            -1,
            0,
            1,
            8192,
            i16::MAX - 1,
            i16::MAX,
        ];
        let mut calibracoes = 0;
        for a in EXTREMOS {
            for b in EXTREMOS {
                // Campos pares com `a` e ímpares com `b`, e o contrário.
                let mut alternados = [a; 17];
                let mut tudo_a = [a; 17];
                for (i, campo) in alternados.iter_mut().enumerate() {
                    if i % 2 == 1 {
                        *campo = b;
                    }
                }
                tudo_a[9] = b; // muda só a velocidade de referência
                for campos in [alternados, tudo_a] {
                    for transporte in [Transporte::Usb, Transporte::Bluetooth] {
                        let r = Campos::de_ordem(campos).relatorio(transporte);
                        let c = Calibracao::interpretar(&r, transporte).unwrap();
                        for x in EXTREMOS {
                            let _ = c.giroscopio([x, x, x]);
                            let _ = c.acelerometro([x, x, x]);
                        }
                        calibracoes += 1;
                    }
                }
            }
        }
        assert_eq!(calibracoes, EXTREMOS.len() * EXTREMOS.len() * 4);
    }

    #[test]
    fn resultado_fora_do_i32_satura() {
        // Numerador (MIN + MIN) * 1024 = -2^26 e denominador 1 + 0 = 1.
        let c = Campos {
            vies: [i16::MIN; 3],
            giroscopio: [(i16::MIN + 1, i16::MIN); 3],
            velocidade: (i16::MIN, i16::MIN),
            acelerometro: [(i16::MAX, i16::MIN); 3],
        }
        .calibracao();
        assert_eq!(
            c.giroscopio([i16::MIN, i16::MAX, 0]),
            [i32::MAX, i32::MIN, 0]
        );
        assert_eq!(c.giroscopio([1; 3]), [-(1 << 26); 3]);
        // Faixa 65535, viés 32767 - 32767 = 0: cabe sem saturar.
        assert_eq!(c.acelerometro([i16::MIN, i16::MAX, 0]), [-8192, 8191, 0]);
    }

    #[test]
    fn usb_nao_confere_crc() {
        let mut r = Campos::REDONDOS.relatorio(Transporte::Usb);
        r[TAMANHO - 4..].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(
            Calibracao::interpretar(&r, Transporte::Usb),
            Ok(Campos::REDONDOS.calibracao())
        );
    }

    #[test]
    fn bluetooth_com_crc_certo_passa() {
        let r = Campos::REDONDOS.relatorio(Transporte::Bluetooth);
        assert_eq!(
            Calibracao::interpretar(&r, Transporte::Bluetooth),
            Ok(Campos::REDONDOS.calibracao())
        );
    }

    #[test]
    fn bluetooth_com_crc_errado_e_recusado() {
        let mut dado_alterado = Campos::REDONDOS.relatorio(Transporte::Bluetooth);
        dado_alterado[8] ^= 0x01;
        assert_eq!(
            Calibracao::interpretar(&dado_alterado, Transporte::Bluetooth),
            Err(ErroCalibracao::CrcInvalido)
        );

        let mut crc_alterado = Campos::REDONDOS.relatorio(Transporte::Bluetooth);
        crc_alterado[TAMANHO - 1] ^= 0x80;
        assert_eq!(
            Calibracao::interpretar(&crc_alterado, Transporte::Bluetooth),
            Err(ErroCalibracao::CrcInvalido)
        );

        // Relatório sem CRC, como chega pelo USB.
        let sem_crc = Campos::REDONDOS.relatorio(Transporte::Usb);
        assert_eq!(
            Calibracao::interpretar(&sem_crc, Transporte::Bluetooth),
            Err(ErroCalibracao::CrcInvalido)
        );
    }

    #[test]
    fn recusa_identificador_errado_e_buffer_curto() {
        let valido = Campos::REDONDOS.relatorio(Transporte::Bluetooth);
        let mut outro_id = valido;
        outro_id[0] = 0x06;
        selar_crc(&mut outro_id);
        for transporte in [Transporte::Usb, Transporte::Bluetooth] {
            assert_eq!(
                Calibracao::interpretar(&[], transporte),
                Err(ErroCalibracao::RelatorioDesconhecido)
            );
            assert_eq!(
                Calibracao::interpretar(&[ID_DO_RELATORIO], transporte),
                Err(ErroCalibracao::RelatorioDesconhecido)
            );
            assert_eq!(
                Calibracao::interpretar(&valido[..TAMANHO - 1], transporte),
                Err(ErroCalibracao::RelatorioDesconhecido)
            );
            assert_eq!(
                Calibracao::interpretar(&outro_id, transporte),
                Err(ErroCalibracao::RelatorioDesconhecido)
            );
        }
    }

    #[test]
    fn a_reserva_usa_a_faixa_nominal() {
        let c = Calibracao::RESERVA;
        assert_eq!(c.acelerometro([0, 8192, -8192]), [0, 8192, -8192]);
        let [giro, _, _] = c.giroscopio([i16::MAX, 0, 0]);
        assert_eq!(giro, 2048 * GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO);
    }

    #[test]
    fn aceita_buffer_maior_e_ignora_o_que_sobra() {
        for transporte in [Transporte::Usb, Transporte::Bluetooth] {
            let mut maior = [0xAAu8; 64];
            maior[..TAMANHO].copy_from_slice(&Campos::REDONDOS.relatorio(transporte));
            assert_eq!(
                Calibracao::interpretar(&maior, transporte),
                Ok(Campos::REDONDOS.calibracao())
            );
        }
    }
}
