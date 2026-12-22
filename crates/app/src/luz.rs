//! Efeitos da barra de luz: cor fixa, respiração, arco-íris e cor que segue a
//! bateria.
//!
//! O efeito não guarda estado: a cor de cada instante sai do relógio, então
//! quem chama só precisa pedir [`Luz::cor_em`] de tempos em tempos e enviar o
//! resultado ao controle.

use std::f64::consts::TAU;

use ds_nucleo::saida::Cor;

/// Efeito da barra de luz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EfeitoDeLuz {
    /// A cor escolhida, parada.
    Fixa,
    /// A cor escolhida, acendendo e apagando devagar.
    Respirar,
    /// Todas as cores, em volta completa pelo círculo de matizes.
    ArcoIris,
    /// De vermelho (bateria fraca) a verde (bateria cheia).
    Bateria,
}

impl EfeitoDeLuz {
    /// Todos os efeitos, na ordem em que aparecem na tela.
    pub const TODOS: [Self; 4] = [Self::Fixa, Self::Respirar, Self::ArcoIris, Self::Bateria];

    /// Nome para mostrar na tela.
    #[must_use]
    pub fn nome(self) -> &'static str {
        let t = crate::idioma::t();
        match self {
            Self::Fixa => t.luz_fixa,
            Self::Respirar => t.luz_respirar,
            Self::ArcoIris => t.luz_arco_iris,
            Self::Bateria => t.luz_bateria,
        }
    }

    /// O efeito muda com o tempo e precisa ser reenviado ao controle.
    #[must_use]
    pub const fn animado(self) -> bool {
        matches!(self, Self::Respirar | Self::ArcoIris)
    }
}

/// Velocidade mais lenta.
const VELOCIDADE_MINIMA: u8 = 1;
/// Velocidade mais rápida.
const VELOCIDADE_MAXIMA: u8 = 10;

/// Período da respiração na velocidade mínima e na máxima, em segundos.
const PERIODO_DE_RESPIRAR: (f64, f64) = (4.0, 0.8);
/// Período de uma volta do arco-íris na velocidade mínima e na máxima, em segundos.
const PERIODO_DO_ARCO_IRIS: (f64, f64) = (10.0, 1.5);
/// Fração da cor que sobra no ponto mais apagado da respiração.
const PISO_DE_RESPIRAR: f64 = 0.12;

/// Até esta carga, a luz da bateria fica toda vermelha.
const BATERIA_VERMELHA: f64 = 10.0;
/// A partir desta carga, a luz da bateria fica toda verde.
const BATERIA_VERDE: f64 = 90.0;
/// Matiz do verde, em graus.
const MATIZ_VERDE: f64 = 120.0;

/// Configuração da barra de luz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Luz {
    /// Cor base. O arco-íris e a bateria não usam.
    pub cor: Cor,
    /// Efeito.
    pub efeito: EfeitoDeLuz,
    /// Velocidade dos efeitos animados, de 1 (lenta) a 10 (rápida).
    pub velocidade: u8,
    /// Brilho, de 0 a 100 %.
    pub brilho: u8,
}

impl Luz {
    /// Azul, fixo, velocidade média e brilho total.
    pub const PADRAO: Self = Self {
        cor: Cor {
            vermelho: 0,
            verde: 90,
            azul: 255,
        },
        efeito: EfeitoDeLuz::Fixa,
        velocidade: 5,
        brilho: 100,
    };

    /// Cor a enviar no instante `segundos` (relógio qualquer, monotônico),
    /// com a bateria em `bateria` % (0..=100).
    ///
    /// Valores fora da faixa vão para a borda; tempo inválido ou negativo
    /// conta como zero.
    #[must_use]
    pub fn cor_em(&self, segundos: f64, bateria: u8) -> Cor {
        let t = if segundos.is_finite() && segundos > 0.0 {
            segundos
        } else {
            0.0
        };
        let brilho = f64::from(self.brilho.min(100)) / 100.0;
        match self.efeito {
            EfeitoDeLuz::Fixa => escalar(self.cor, brilho),
            EfeitoDeLuz::Respirar => {
                let fase = TAU * t / self.periodo(PERIODO_DE_RESPIRAR);
                let onda = 0.5 - 0.5 * fase.cos();
                let fator = PISO_DE_RESPIRAR + (1.0 - PISO_DE_RESPIRAR) * onda;
                escalar(self.cor, brilho * fator)
            }
            EfeitoDeLuz::ArcoIris => {
                let voltas = t / self.periodo(PERIODO_DO_ARCO_IRIS);
                hsv(voltas.fract() * 360.0, 1.0, brilho)
            }
            EfeitoDeLuz::Bateria => {
                let carga = f64::from(bateria.min(100));
                let fracao = ((carga - BATERIA_VERMELHA) / (BATERIA_VERDE - BATERIA_VERMELHA))
                    .clamp(0.0, 1.0);
                hsv(fracao * MATIZ_VERDE, 1.0, brilho)
            }
        }
    }

    /// Período, em segundos, que vai de `lento` na velocidade 1 a `rapido`
    /// na 10, em linha reta.
    fn periodo(&self, (lento, rapido): (f64, f64)) -> f64 {
        let v = self.velocidade.clamp(VELOCIDADE_MINIMA, VELOCIDADE_MAXIMA);
        let fracao =
            f64::from(v - VELOCIDADE_MINIMA) / f64::from(VELOCIDADE_MAXIMA - VELOCIDADE_MINIMA);
        lento + (rapido - lento) * fracao
    }
}

/// Canal de cor de 0,0 a 1,0 para o byte mais próximo.
fn canal(valor: f64) -> u8 {
    // `as` satura e leva NaN a zero; o `clamp` deixa isso explícito.
    (valor * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Multiplica os três canais por `fator`, de 0,0 a 1,0.
fn escalar(cor: Cor, fator: f64) -> Cor {
    let f = |c: u8| canal(f64::from(c) / 255.0 * fator);
    Cor {
        vermelho: f(cor.vermelho),
        verde: f(cor.verde),
        azul: f(cor.azul),
    }
}

/// Converte matiz (graus), saturação e valor (0,0 a 1,0) em cor.
fn hsv(matiz: f64, saturacao: f64, valor: f64) -> Cor {
    let h = matiz.rem_euclid(360.0) / 60.0;
    let croma = valor * saturacao;
    let x = croma * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h {
        h if h < 1.0 => (croma, x, 0.0),
        h if h < 2.0 => (x, croma, 0.0),
        h if h < 3.0 => (0.0, croma, x),
        h if h < 4.0 => (0.0, x, croma),
        h if h < 5.0 => (x, 0.0, croma),
        _ => (croma, 0.0, x),
    };
    let m = valor - croma;
    Cor {
        vermelho: canal(r + m),
        verde: canal(g + m),
        azul: canal(b + m),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const fn cor(vermelho: u8, verde: u8, azul: u8) -> Cor {
        Cor {
            vermelho,
            verde,
            azul,
        }
    }

    fn luz(efeito: EfeitoDeLuz) -> Luz {
        Luz {
            cor: cor(200, 100, 50),
            efeito,
            ..Luz::PADRAO
        }
    }

    #[test]
    fn nomes_e_animacao() {
        let nomes: Vec<_> = EfeitoDeLuz::TODOS.iter().map(|e| e.nome()).collect();
        assert_eq!(nomes, ["Fixa", "Respirar", "Arco-íris", "Bateria"]);
        assert!(!EfeitoDeLuz::Fixa.animado());
        assert!(EfeitoDeLuz::Respirar.animado());
        assert!(EfeitoDeLuz::ArcoIris.animado());
        assert!(!EfeitoDeLuz::Bateria.animado());
    }

    #[test]
    fn padrao() {
        assert_eq!(Luz::PADRAO.cor, cor(0, 90, 255));
        assert_eq!(Luz::PADRAO.efeito, EfeitoDeLuz::Fixa);
        assert_eq!(Luz::PADRAO.velocidade, 5);
        assert_eq!(Luz::PADRAO.brilho, 100);
    }

    #[test]
    fn fixa_devolve_a_cor_e_o_brilho_escurece() {
        let l = luz(EfeitoDeLuz::Fixa);
        assert_eq!(l.cor_em(0.0, 50), cor(200, 100, 50));
        assert_eq!(l.cor_em(123.4, 50), cor(200, 100, 50));
        assert_eq!(Luz { brilho: 50, ..l }.cor_em(0.0, 50), cor(100, 50, 25));
        assert_eq!(Luz { brilho: 0, ..l }.cor_em(0.0, 50), cor(0, 0, 0));
    }

    #[test]
    fn brilho_zero_apaga_todos_os_efeitos() {
        for efeito in EfeitoDeLuz::TODOS {
            let l = Luz {
                brilho: 0,
                ..luz(efeito)
            };
            for t in [0.0, 0.3, 1.7, 9.9] {
                assert_eq!(l.cor_em(t, 60), cor(0, 0, 0), "{efeito:?} em {t}");
            }
        }
    }

    #[test]
    fn respirar_vai_do_piso_ao_topo() {
        for velocidade in [1, 5, 10] {
            let l = Luz {
                velocidade,
                ..luz(EfeitoDeLuz::Respirar)
            };
            let periodo = l.periodo(PERIODO_DE_RESPIRAR);
            let mut menor = u8::MAX;
            let mut maior = 0;
            for passo in 0..=200 {
                let t = periodo * f64::from(passo) / 200.0;
                let c = l.cor_em(t, 50);
                // 12 % de 200 é 24; o vermelho manda.
                assert!((24..=200).contains(&c.vermelho), "{c:?} em {t}");
                assert!(c.verde <= 100 && c.azul <= 50);
                menor = menor.min(c.vermelho);
                maior = maior.max(c.vermelho);
            }
            assert_eq!(menor, 24, "velocidade {velocidade}");
            assert_eq!(maior, 200, "velocidade {velocidade}");
            // No meio do período está no topo.
            assert_eq!(l.cor_em(periodo / 2.0, 50), cor(200, 100, 50));
        }
    }

    #[test]
    fn periodos_nas_pontas() {
        let lenta = Luz {
            velocidade: 1,
            ..Luz::PADRAO
        };
        let rapida = Luz {
            velocidade: 10,
            ..Luz::PADRAO
        };
        assert!((lenta.periodo(PERIODO_DE_RESPIRAR) - 4.0).abs() < 1e-9);
        assert!((rapida.periodo(PERIODO_DE_RESPIRAR) - 0.8).abs() < 1e-9);
        assert!((lenta.periodo(PERIODO_DO_ARCO_IRIS) - 10.0).abs() < 1e-9);
        assert!((rapida.periodo(PERIODO_DO_ARCO_IRIS) - 1.5).abs() < 1e-9);
    }

    #[test]
    fn arco_iris_comeca_no_vermelho_e_passa_pelo_verde() {
        for velocidade in [1, 5, 10] {
            let l = Luz {
                velocidade,
                ..luz(EfeitoDeLuz::ArcoIris)
            };
            let periodo = l.periodo(PERIODO_DO_ARCO_IRIS);
            assert_eq!(l.cor_em(0.0, 50), cor(255, 0, 0));
            assert_eq!(l.cor_em(periodo / 3.0, 50), cor(0, 255, 0));
            assert_eq!(l.cor_em(periodo * 2.0 / 3.0, 50), cor(0, 0, 255));
            // Uma volta depois, de novo vermelho.
            assert_eq!(l.cor_em(periodo * 4.0, 50), cor(255, 0, 0));
        }
        let meia_luz = Luz {
            brilho: 50,
            ..luz(EfeitoDeLuz::ArcoIris)
        };
        assert_eq!(meia_luz.cor_em(0.0, 50), cor(128, 0, 0));
    }

    #[test]
    fn bateria_de_vermelho_a_verde() {
        let l = luz(EfeitoDeLuz::Bateria);
        assert_eq!(l.cor_em(0.0, 0), cor(255, 0, 0));
        assert_eq!(l.cor_em(0.0, 5), cor(255, 0, 0));
        assert_eq!(l.cor_em(0.0, 10), cor(255, 0, 0));
        assert_eq!(l.cor_em(0.0, 50), cor(255, 255, 0));
        assert_eq!(l.cor_em(0.0, 90), cor(0, 255, 0));
        assert_eq!(l.cor_em(0.0, 100), cor(0, 255, 0));
        assert_eq!(l.cor_em(0.0, 200), cor(0, 255, 0));
        // Não depende do tempo.
        assert_eq!(l.cor_em(7.3, 50), l.cor_em(0.0, 50));
    }

    #[test]
    fn valores_extremos_nao_entram_em_panico() {
        let tempos = [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -1.0,
            -0.0,
            f64::MAX,
            f64::MIN_POSITIVE,
            1e300,
        ];
        for efeito in EfeitoDeLuz::TODOS {
            for velocidade in [0, 1, 10, 11, 255] {
                for brilho in [0, 100, 101, 255] {
                    let l = Luz {
                        velocidade,
                        brilho,
                        ..luz(efeito)
                    };
                    for t in tempos {
                        for bateria in [0, 100, 255] {
                            let _ = l.cor_em(t, bateria);
                        }
                    }
                }
            }
        }
        // Tempo inválido conta como zero.
        let l = luz(EfeitoDeLuz::ArcoIris);
        assert_eq!(l.cor_em(f64::NAN, 50), l.cor_em(0.0, 50));
        assert_eq!(l.cor_em(-5.0, 50), l.cor_em(0.0, 50));
        // Brilho acima de 100 é 100; velocidade fora da faixa vai para a borda.
        let f = luz(EfeitoDeLuz::Fixa);
        assert_eq!(Luz { brilho: 255, ..f }.cor_em(0.0, 50), f.cor_em(0.0, 50));
        let r = luz(EfeitoDeLuz::Respirar);
        assert_eq!(
            Luz { velocidade: 0, ..r }.cor_em(1.3, 50),
            Luz { velocidade: 1, ..r }.cor_em(1.3, 50)
        );
        assert_eq!(
            Luz {
                velocidade: 255,
                ..r
            }
            .cor_em(1.3, 50),
            Luz {
                velocidade: 10,
                ..r
            }
            .cor_em(1.3, 50)
        );
    }
}
