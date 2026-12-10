//! Touchpad virando mouse.
//!
//! [`Mouse`] recebe, relatório a relatório, os dois pontos de toque e o
//! clique do touchpad (de [`crate::entrada::Entrada`]) e devolve eventos
//! abstratos de mouse: movimento relativo em pixels, rolagem e botões. Quem
//! chama entrega esses eventos ao sistema. Nada aqui fala com o sistema nem
//! aloca memória.
//!
//! - **Um dedo** move o ponteiro. O movimento é a diferença entre relatórios
//!   seguidos do mesmo identificador de toque; o primeiro quadro de cada
//!   toque só marca a posição, para o ponteiro não saltar.
//! - **Dois dedos**, com [`Ajustes::rolagem_com_dois_dedos`], rolam a página
//!   em vez de mover o ponteiro.
//! - **O clique físico** aperta o botão esquerdo ou o direito, conforme a
//!   metade do touchpad em que está o primeiro dedo.
//! - **O toque rápido**, com [`Ajustes::toque_para_clicar`], vira um clique
//!   esquerdo; com dois dedos, um clique direito.
//!
//! As contas são todas inteiras. Os restos fracionários do movimento e da
//! rolagem ficam guardados em ponto fixo (× 1024), para que um movimento
//! lento, de menos de um pixel por relatório, não se perca.
//!
//! Conferido num DualSense real: x vai de cerca de 5 a 1907, y de 0 a 1079,
//! dois dedos têm identificadores diferentes e chegam de 250 a 700
//! relatórios por segundo. Coordenadas fora do touchpad são limitadas à
//! borda; identificadores repetidos, relógio que volta no tempo e saltos
//! enormes não causam pânico.

use crate::entrada::{ALTURA_DO_TOUCHPAD, LARGURA_DO_TOUCHPAD, Toque};

/// Menor sensibilidade aceita, em porcentagem. Valores menores são elevados a esta.
pub const SENSIBILIDADE_MINIMA: u16 = 10;
/// Maior sensibilidade aceita, em porcentagem. Valores maiores são reduzidos a esta.
pub const SENSIBILIDADE_MAXIMA: u16 = 400;
/// Sensibilidade padrão: percorrer o touchpad inteiro na horizontal (1920
/// unidades) leva o ponteiro 1440 pixels, três quartos de uma tela 1920×1080.
pub const SENSIBILIDADE_PADRAO: u16 = 100;

/// Duração máxima, em microssegundos, de um toque que vira clique.
pub const DURACAO_MAXIMA_DO_TOQUE_US: u64 = 180_000;
/// Percurso máximo, em unidades do touchpad (soma de |dx| + |dy|), de um
/// toque que vira clique.
pub const PERCURSO_MAXIMO_DO_TOQUE: i32 = 30;

/// Uma unidade em ponto fixo.
const UM: i64 = 1024;
/// Pixels por unidade do touchpad com sensibilidade 100: numerador.
const PIXELS_NUMERADOR: i64 = 3;
/// Pixels por unidade do touchpad com sensibilidade 100: denominador, já
/// com o 100 da porcentagem (3 / 4 pixel por unidade a 100 %).
const PIXELS_DENOMINADOR: i64 = 400;

/// Deslocamento, em unidades, que é tratado como tremido e ignorado. A
/// posição de referência não anda; um movimento lento acaba passando dela.
const ZONA_MORTA: i32 = 1;
/// Deslocamento, em unidades, acima do qual um relatório é tratado como
/// salto (toque reaproveitado, relatório perdido) e só marca a nova posição.
/// Um gesto rápido de verdade fica bem abaixo: atravessar o touchpad em
/// 0,1 s a 250 relatórios por segundo dá menos de 80 unidades por relatório.
const SALTO_MAXIMO: i32 = 600;

/// Abaixo desta velocidade, em unidades por segundo, a aceleração não age.
const VELOCIDADE_LENTA: i64 = 1_000;
/// A partir desta velocidade, em unidades por segundo, a aceleração dá o ganho máximo.
const VELOCIDADE_RAPIDA: i64 = 6_000;
/// Ganho máximo da aceleração, em ponto fixo: 2,5 vezes.
const GANHO_MAXIMO_DA_ACELERACAO: i64 = 2_560;
/// Intervalo mínimo e máximo considerados no cálculo da velocidade, em
/// microssegundos. Protegem contra relógio parado, que volta ou que salta.
const INTERVALO_MINIMO_US: u64 = 1_000;
const INTERVALO_MAXIMO_US: u64 = 50_000;

/// Rolagem, em 1/120 de dente e ponto fixo, por unidade da soma dos
/// deslocamentos dos dois dedos. Equivale a 2,5/120 de dente por unidade da
/// média: um dente a cada 48 unidades, cerca de 22 dentes na altura inteira.
const ROLAGEM_POR_UNIDADE_DA_SOMA: i64 = 1_280;

/// Primeira coordenada x da metade direita do touchpad.
const METADE_DA_LARGURA: u16 = 960;

/// Como o touchpad vira mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ajustes {
    /// Ganho do movimento, em porcentagem, de [`SENSIBILIDADE_MINIMA`] a
    /// [`SENSIBILIDADE_MAXIMA`]. Com 100, cada unidade do touchpad vale 3/4
    /// de pixel; o ganho é proporcional (200 = 1,5 pixel por unidade).
    /// Valores fora da faixa são limitados a ela.
    pub sensibilidade: u16,
    /// Ganho maior em movimento rápido, até 2,5 vezes: cresce em linha reta
    /// de 1 000 a 6 000 unidades por segundo.
    pub aceleracao: bool,
    /// Dois dedos rolam a página em vez de mover o ponteiro.
    pub rolagem_com_dois_dedos: bool,
    /// Inverte a rolagem (rolagem "natural"): dedo para baixo rola para cima.
    pub inverter_rolagem: bool,
    /// Toque rápido e parado vira clique esquerdo; com dois dedos, direito.
    pub toque_para_clicar: bool,
}

impl Ajustes {
    /// Ajustes padrão: sensibilidade 100, aceleração, rolagem com dois dedos
    /// sem inversão e toque para clicar.
    pub const PADRAO: Self = Self {
        sensibilidade: SENSIBILIDADE_PADRAO,
        aceleracao: true,
        rolagem_com_dois_dedos: true,
        inverter_rolagem: false,
        toque_para_clicar: true,
    };
}

impl Default for Ajustes {
    fn default() -> Self {
        Self::PADRAO
    }
}

/// Botão do mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Botao {
    /// Botão esquerdo.
    Esquerdo,
    /// Botão direito.
    Direito,
}

/// Evento abstrato de mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evento {
    /// Movimento relativo em pixels. x positivo para a direita, y positivo
    /// para baixo, como no touchpad e na tela.
    Mover {
        /// Deslocamento horizontal.
        dx: i32,
        /// Deslocamento vertical.
        dy: i32,
    },
    /// Rolagem em 1/120 de "dente" da roda (120 = um dente, como o
    /// `WHEEL_DELTA` do Windows). Positivo = para cima / direita.
    Rolar {
        /// Rolagem vertical.
        vertical: i32,
        /// Rolagem horizontal.
        horizontal: i32,
    },
    /// Botão apertado ou solto.
    Botao {
        /// Qual botão.
        botao: Botao,
        /// Verdadeiro ao apertar, falso ao soltar.
        apertado: bool,
    },
}

/// Até [`Eventos::CAPACIDADE`] eventos de um relatório, sem alocação, na
/// ordem em que devem ser entregues ao sistema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Eventos {
    itens: [Option<Evento>; Eventos::CAPACIDADE],
}

impl Eventos {
    /// Quantos eventos cabem. Um relatório gera no máximo um movimento ou
    /// rolagem, uma mudança do clique físico e os dois eventos de um toque
    /// para clicar.
    pub const CAPACIDADE: usize = 4;

    const VAZIO: Self = Self {
        itens: [None; Self::CAPACIDADE],
    };

    /// Os eventos, na ordem.
    pub fn iter(&self) -> impl Iterator<Item = Evento> + '_ {
        self.itens.iter().flatten().copied()
    }

    /// Não há evento.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.itens.iter().all(Option::is_none)
    }

    /// Quantos eventos há.
    #[must_use]
    pub fn len(&self) -> usize {
        self.itens.iter().flatten().count()
    }

    /// Acrescenta um evento. Se não couber, é descartado; pela conta de
    /// [`Eventos::CAPACIDADE`] isso não acontece.
    fn empurrar(&mut self, evento: Evento) {
        if let Some(livre) = self.itens.iter_mut().find(|i| i.is_none()) {
            *livre = Some(evento);
        }
    }
}

/// Posição de referência de um dedo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rastro {
    id: u8,
    x: i32,
    y: i32,
    instante_us: u64,
}

impl Rastro {
    fn de(toque: Toque, instante_us: u64) -> Self {
        Self {
            id: toque.id,
            x: i32::from(toque.x.min(LARGURA_DO_TOUCHPAD)),
            y: i32::from(toque.y.min(ALTURA_DO_TOUCHPAD)),
            instante_us,
        }
    }

    /// Deslocamento desde `self` até `novo`.
    const fn ate(self, novo: Self) -> (i32, i32) {
        (novo.x.saturating_sub(self.x), novo.y.saturating_sub(self.y))
    }
}

/// Um gesto: do primeiro dedo que encosta até o último que levanta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Gesto {
    inicio_us: u64,
    maximo_de_dedos: u8,
    percurso: i32,
    houve_clique: bool,
}

/// Transforma o touchpad em mouse. Guarda o estado entre relatórios.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mouse {
    ajustes: Ajustes,
    /// Dedo que move o ponteiro.
    dedo: Option<Rastro>,
    /// Dois dedos que rolam.
    dois_dedos: Option<[Rastro; 2]>,
    /// Restos do movimento, em pixels × [`UM`]: x e y.
    resto_do_movimento: (i64, i64),
    /// Restos da rolagem, em 1/120 de dente × [`UM`]: horizontal e vertical.
    resto_da_rolagem: (i64, i64),
    /// Botão apertado pelo clique físico, para soltar o mesmo.
    botao_do_clique: Option<Botao>,
    clique_anterior: bool,
    gesto: Option<Gesto>,
}

impl Mouse {
    /// Mouse parado, sem dedo e sem botão.
    #[must_use]
    pub const fn novo(ajustes: Ajustes) -> Self {
        Self {
            ajustes,
            dedo: None,
            dois_dedos: None,
            resto_do_movimento: (0, 0),
            resto_da_rolagem: (0, 0),
            botao_do_clique: None,
            clique_anterior: false,
            gesto: None,
        }
    }

    /// Troca os ajustes. Vale a partir do próximo relatório.
    pub fn ajustar(&mut self, ajustes: Ajustes) {
        self.ajustes = ajustes;
    }

    /// Os ajustes em uso.
    #[must_use]
    pub const fn ajustes(&self) -> Ajustes {
        self.ajustes
    }

    /// Processa um relatório.
    ///
    /// `toques` e `clique` vêm de [`crate::entrada::Entrada`] (os toques e o
    /// botão do touchpad); `instante_us` é um relógio monotônico em
    /// microssegundos fornecido por quem chama. Um relógio que volta no
    /// tempo não causa pânico: os intervalos negativos contam como zero.
    pub fn processar(&mut self, toques: [Toque; 2], clique: bool, instante_us: u64) -> Eventos {
        let mut eventos = Eventos::VAZIO;
        let [a, b] = toques;
        let quantos: u8 = u8::from(a.ativo).saturating_add(u8::from(b.ativo));
        let primeiro = if a.ativo {
            Some(a)
        } else if b.ativo {
            Some(b)
        } else {
            None
        };

        if quantos > 0 && self.gesto.is_none() {
            self.gesto = Some(Gesto {
                inicio_us: instante_us,
                maximo_de_dedos: 0,
                percurso: 0,
                houve_clique: false,
            });
        }
        if let Some(gesto) = &mut self.gesto {
            gesto.maximo_de_dedos = gesto.maximo_de_dedos.max(quantos);
            gesto.houve_clique |= clique;
        }

        // Movimento ou rolagem.
        let percurso = if quantos >= 2 && self.ajustes.rolagem_com_dois_dedos {
            self.dedo = None;
            self.rolar(a, b, instante_us, &mut eventos)
        } else if let Some(primeiro) = primeiro {
            self.dois_dedos = None;
            // Com dois dedos e sem rolagem, segue o dedo que já movia.
            let escolhido = match self.dedo {
                Some(r) if b.ativo && b.id == r.id && !(a.ativo && a.id == r.id) => b,
                _ => primeiro,
            };
            self.mover(escolhido, instante_us, &mut eventos)
        } else {
            self.dedo = None;
            self.dois_dedos = None;
            0
        };
        if let Some(gesto) = &mut self.gesto {
            gesto.percurso = gesto.percurso.saturating_add(percurso);
        }

        // Clique físico.
        if clique && !self.clique_anterior {
            let botao = match primeiro {
                Some(t) if t.x >= METADE_DA_LARGURA => Botao::Direito,
                _ => Botao::Esquerdo,
            };
            if let Some(antigo) = self.botao_do_clique.replace(botao) {
                eventos.empurrar(Evento::Botao {
                    botao: antigo,
                    apertado: false,
                });
            }
            eventos.empurrar(Evento::Botao {
                botao,
                apertado: true,
            });
        } else if !clique
            && self.clique_anterior
            && let Some(botao) = self.botao_do_clique.take()
        {
            eventos.empurrar(Evento::Botao {
                botao,
                apertado: false,
            });
        }
        self.clique_anterior = clique;

        // Fim do gesto: talvez um toque para clicar.
        if quantos == 0
            && let Some(gesto) = self.gesto.take()
        {
            let duracao = instante_us.saturating_sub(gesto.inicio_us);
            if self.ajustes.toque_para_clicar
                && !gesto.houve_clique
                && duracao < DURACAO_MAXIMA_DO_TOQUE_US
                && gesto.percurso <= PERCURSO_MAXIMO_DO_TOQUE
            {
                let botao = if gesto.maximo_de_dedos >= 2 {
                    Botao::Direito
                } else {
                    Botao::Esquerdo
                };
                eventos.empurrar(Evento::Botao {
                    botao,
                    apertado: true,
                });
                eventos.empurrar(Evento::Botao {
                    botao,
                    apertado: false,
                });
            }
        }

        eventos
    }

    /// Solta qualquer botão que esteja apertado (ex.: ao desligar o mouse ou
    /// perder o controle). Devolve os eventos de soltar.
    ///
    /// Também esquece os dedos e o gesto em curso: o próximo relatório
    /// começa do zero, sem salto. Se o clique físico continuar apertado, ele
    /// só volta a contar depois de solto e apertado de novo.
    pub fn soltar_tudo(&mut self) -> Eventos {
        let mut eventos = Eventos::VAZIO;
        if let Some(botao) = self.botao_do_clique.take() {
            eventos.empurrar(Evento::Botao {
                botao,
                apertado: false,
            });
        }
        self.dedo = None;
        self.dois_dedos = None;
        self.gesto = None;
        self.resto_do_movimento = (0, 0);
        self.resto_da_rolagem = (0, 0);
        eventos
    }

    /// Move o ponteiro com um dedo. Devolve o percurso do relatório, em unidades.
    fn mover(&mut self, toque: Toque, instante_us: u64, eventos: &mut Eventos) -> i32 {
        let novo = Rastro::de(toque, instante_us);
        let Some(ancora) = self.dedo.filter(|r| r.id == toque.id) else {
            // Primeiro quadro do toque: só marca a posição.
            self.dedo = Some(novo);
            self.resto_do_movimento = (0, 0);
            return 0;
        };
        let (dx, dy) = ancora.ate(novo);
        let maior = dx.saturating_abs().max(dy.saturating_abs());
        if maior > SALTO_MAXIMO {
            self.dedo = Some(novo);
            return maior;
        }
        if maior <= ZONA_MORTA {
            return 0;
        }
        self.dedo = Some(novo);

        let percurso = dx.saturating_abs().saturating_add(dy.saturating_abs());
        let intervalo = instante_us.saturating_sub(ancora.instante_us);
        let ganho = self.ganho(percurso, intervalo);
        let px = acumular(
            &mut self.resto_do_movimento.0,
            i64::from(dx).saturating_mul(ganho),
        );
        let py = acumular(
            &mut self.resto_do_movimento.1,
            i64::from(dy).saturating_mul(ganho),
        );
        if px != 0 || py != 0 {
            eventos.empurrar(Evento::Mover { dx: px, dy: py });
        }
        percurso
    }

    /// Pixels por unidade do touchpad, em ponto fixo, para um deslocamento
    /// de `percurso` unidades feito em `intervalo_us`.
    fn ganho(&self, percurso: i32, intervalo_us: u64) -> i64 {
        let sensibilidade = i64::from(
            self.ajustes
                .sensibilidade
                .clamp(SENSIBILIDADE_MINIMA, SENSIBILIDADE_MAXIMA),
        );
        let fator = if self.ajustes.aceleracao {
            fator_de_aceleracao(percurso, intervalo_us)
        } else {
            UM
        };
        sensibilidade
            .saturating_mul(PIXELS_NUMERADOR)
            .saturating_mul(fator)
            .checked_div(PIXELS_DENOMINADOR)
            .unwrap_or(0)
    }

    /// Rola com dois dedos. Devolve o percurso médio do relatório, em unidades.
    fn rolar(&mut self, a: Toque, b: Toque, instante_us: u64, eventos: &mut Eventos) -> i32 {
        let novos = [Rastro::de(a, instante_us), Rastro::de(b, instante_us)];
        let pares = match self.dois_dedos {
            Some([p, q]) if p.id == a.id && q.id == b.id => Some((p, q)),
            Some([p, q]) if q.id == a.id && p.id == b.id => Some((q, p)),
            _ => None,
        };
        let Some((ancora_a, ancora_b)) = pares else {
            // Primeiro quadro com estes dois dedos: só marca as posições.
            self.dois_dedos = Some(novos);
            self.resto_da_rolagem = (0, 0);
            return 0;
        };
        let [novo_a, novo_b] = novos;
        let (dax, day) = ancora_a.ate(novo_a);
        let (dbx, dby) = ancora_b.ate(novo_b);
        let maior = dax
            .saturating_abs()
            .max(day.saturating_abs())
            .max(dbx.saturating_abs())
            .max(dby.saturating_abs());
        if maior > SALTO_MAXIMO {
            self.dois_dedos = Some(novos);
            return maior;
        }
        // Soma dos deslocamentos: o dobro da média.
        let sx = dax.saturating_add(dbx);
        let sy = day.saturating_add(dby);
        let zona = ZONA_MORTA.saturating_mul(2);
        if sx.saturating_abs() <= zona && sy.saturating_abs() <= zona {
            return 0;
        }
        self.dois_dedos = Some(novos);

        // Dedo para baixo (y cresce) rola para baixo (negativo); dedo para a
        // direita rola para a direita (positivo). A inversão troca os dois.
        let sinal: i64 = if self.ajustes.inverter_rolagem { -1 } else { 1 };
        let passo = ROLAGEM_POR_UNIDADE_DA_SOMA.saturating_mul(sinal);
        let horizontal = acumular(
            &mut self.resto_da_rolagem.0,
            i64::from(sx).saturating_mul(passo),
        );
        let vertical = acumular(
            &mut self.resto_da_rolagem.1,
            i64::from(sy).saturating_neg().saturating_mul(passo),
        );
        if vertical != 0 || horizontal != 0 {
            eventos.empurrar(Evento::Rolar {
                vertical,
                horizontal,
            });
        }
        sx.saturating_abs()
            .saturating_add(sy.saturating_abs())
            .checked_div(2)
            .unwrap_or(0)
    }
}

impl Default for Mouse {
    fn default() -> Self {
        Self::novo(Ajustes::PADRAO)
    }
}

/// Fator de aceleração, em ponto fixo: [`UM`] até [`VELOCIDADE_LENTA`],
/// subindo em linha reta até [`GANHO_MAXIMO_DA_ACELERACAO`] em
/// [`VELOCIDADE_RAPIDA`].
fn fator_de_aceleracao(percurso: i32, intervalo_us: u64) -> i64 {
    let intervalo = intervalo_us.clamp(INTERVALO_MINIMO_US, INTERVALO_MAXIMO_US);
    let intervalo = i64::try_from(intervalo).unwrap_or(i64::MAX);
    let velocidade = i64::from(percurso)
        .saturating_mul(1_000_000)
        .checked_div(intervalo)
        .unwrap_or(0);
    let excesso = velocidade
        .saturating_sub(VELOCIDADE_LENTA)
        .clamp(0, VELOCIDADE_RAPIDA.saturating_sub(VELOCIDADE_LENTA));
    let extra = excesso
        .saturating_mul(GANHO_MAXIMO_DA_ACELERACAO.saturating_sub(UM))
        .checked_div(VELOCIDADE_RAPIDA.saturating_sub(VELOCIDADE_LENTA))
        .unwrap_or(0);
    UM.saturating_add(extra)
}

/// Soma `incremento` (em ponto fixo) ao resto, tira a parte inteira e deixa
/// a fração no resto. A parte inteira trunca em direção a zero, então o
/// resto tem o sinal do movimento.
fn acumular(resto: &mut i64, incremento: i64) -> i32 {
    let total = resto.saturating_add(incremento);
    let inteiro = total.checked_div(UM).unwrap_or(0);
    *resto = total.checked_rem(UM).unwrap_or(0);
    let limitado = inteiro.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    i32::try_from(limitado).unwrap_or(0)
}

#[cfg(test)]
mod testes {
    // O crate é `no_std`; os testes rodam no computador e podem usar `Vec`.
    extern crate std;

    use super::*;
    use std::vec::Vec;

    /// Intervalo entre relatórios nos testes: 250 por segundo.
    const PASSO_US: u64 = 4_000;

    const NENHUM: Toque = Toque {
        ativo: false,
        id: 0,
        x: 0,
        y: 0,
    };

    const fn dedo(id: u8, x: u16, y: u16) -> Toque {
        Toque {
            ativo: true,
            id,
            x,
            y,
        }
    }

    fn sem_aceleracao() -> Ajustes {
        Ajustes {
            aceleracao: false,
            ..Ajustes::PADRAO
        }
    }

    /// Mouse com relógio próprio, que avança [`PASSO_US`] a cada relatório.
    struct Bancada {
        mouse: Mouse,
        agora: u64,
    }

    impl Bancada {
        fn nova(ajustes: Ajustes) -> Self {
            Self {
                mouse: Mouse::novo(ajustes),
                agora: 1_000_000,
            }
        }

        fn relatorio(&mut self, toques: [Toque; 2], clique: bool) -> Vec<Evento> {
            self.agora += PASSO_US;
            self.mouse
                .processar(toques, clique, self.agora)
                .iter()
                .collect()
        }

        fn um(&mut self, t: Toque) -> Vec<Evento> {
            self.relatorio([t, NENHUM], false)
        }

        fn dois(&mut self, a: Toque, b: Toque) -> Vec<Evento> {
            self.relatorio([a, b], false)
        }

        fn nada(&mut self) -> Vec<Evento> {
            self.relatorio([NENHUM, NENHUM], false)
        }
    }

    fn movimento(eventos: &[Evento]) -> (i32, i32) {
        eventos.iter().fold((0, 0), |(x, y), e| match *e {
            Evento::Mover { dx, dy } => (x + dx, y + dy),
            _ => (x, y),
        })
    }

    fn rolagem(eventos: &[Evento]) -> (i32, i32) {
        eventos.iter().fold((0, 0), |(v, h), e| match *e {
            Evento::Rolar {
                vertical,
                horizontal,
            } => (v + vertical, h + horizontal),
            _ => (v, h),
        })
    }

    fn botoes(eventos: &[Evento]) -> Vec<(Botao, bool)> {
        eventos
            .iter()
            .filter_map(|e| match *e {
                Evento::Botao { botao, apertado } => Some((botao, apertado)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn padrao_e_default_coincidem() {
        assert_eq!(Ajustes::default(), Ajustes::PADRAO);
        assert_eq!(Mouse::default(), Mouse::novo(Ajustes::PADRAO));
        assert!(Eventos::default().is_empty());
    }

    #[test]
    fn primeiro_quadro_e_descartado() {
        let mut m = Bancada::nova(sem_aceleracao());
        assert!(m.um(dedo(1, 1500, 900)).is_empty());
    }

    #[test]
    fn movimento_basico_e_sinais() {
        let mut m = Bancada::nova(sem_aceleracao());
        m.um(dedo(1, 500, 500));
        // 3/4 de pixel por unidade: 40 unidades = 30 pixels.
        assert_eq!(movimento(&m.um(dedo(1, 540, 500))), (30, 0));
        assert_eq!(movimento(&m.um(dedo(1, 500, 500))), (-30, 0));
        assert_eq!(movimento(&m.um(dedo(1, 500, 540))), (0, 30));
        assert_eq!(movimento(&m.um(dedo(1, 500, 500))), (0, -30));
    }

    #[test]
    fn sensibilidade_e_proporcional_e_limitada() {
        let mut m = Bancada::nova(Ajustes {
            sensibilidade: 200,
            ..sem_aceleracao()
        });
        m.um(dedo(1, 500, 500));
        assert_eq!(movimento(&m.um(dedo(1, 540, 500))), (60, 0));

        let mut m = Bancada::nova(Ajustes {
            sensibilidade: 60_000,
            ..sem_aceleracao()
        });
        m.um(dedo(1, 500, 500));
        // Limitada a 400: 3 pixels por unidade.
        assert_eq!(movimento(&m.um(dedo(1, 540, 500))), (120, 0));
    }

    #[test]
    fn percorrer_o_touchpad_da_tres_quartos_de_tela() {
        let mut m = Bancada::nova(sem_aceleracao());
        let mut total = 0;
        for x in (0..=1920).step_by(20) {
            total += movimento(&m.um(dedo(1, x, 500))).0;
        }
        assert_eq!(total, 1440);
    }

    #[test]
    fn troca_de_identificador_nao_salta() {
        let mut m = Bancada::nova(sem_aceleracao());
        m.um(dedo(1, 100, 100));
        m.um(dedo(1, 120, 100));
        // Outro dedo, longe: só marca a posição.
        assert!(m.um(dedo(2, 1800, 1000)).is_empty());
        assert_eq!(movimento(&m.um(dedo(2, 1820, 1000))), (15, 0));
    }

    #[test]
    fn levantar_e_encostar_de_novo_nao_salta() {
        let mut m = Bancada::nova(sem_aceleracao());
        m.um(dedo(1, 100, 100));
        m.um(dedo(1, 120, 100));
        m.nada();
        // O controle pode reaproveitar o mesmo identificador.
        assert!(m.um(dedo(1, 1800, 1000)).is_empty());
    }

    #[test]
    fn salto_enorme_so_marca_a_posicao() {
        let mut m = Bancada::nova(sem_aceleracao());
        m.um(dedo(1, 10, 10));
        assert!(m.um(dedo(1, 1900, 1070)).is_empty());
        assert_eq!(movimento(&m.um(dedo(1, 1880, 1070))), (-15, 0));
    }

    #[test]
    fn zona_morta_ignora_tremido() {
        let mut m = Bancada::nova(sem_aceleracao());
        m.um(dedo(1, 500, 500));
        for i in 0..50 {
            let x = if i % 2 == 0 { 501 } else { 499 };
            assert!(m.um(dedo(1, x, 500)).is_empty());
        }
    }

    #[test]
    fn movimento_lento_e_acumulado() {
        let mut m = Bancada::nova(sem_aceleracao());
        m.um(dedo(1, 500, 500));
        // Uma unidade por relatório: a zona morta segura, o movimento passa
        // de dois em dois e cada dois valem 1,5 pixel.
        let mut total = (0, 0);
        for i in 1..=20u16 {
            let e = m.um(dedo(1, 500 + i, 500 - i));
            let (x, y) = movimento(&e);
            total = (total.0 + x, total.1 + y);
        }
        assert_eq!(total, (15, -15));
    }

    #[test]
    fn aceleracao_aumenta_o_movimento_rapido() {
        let percorrer = |ajustes: Ajustes, passo: u16| {
            let mut m = Bancada::nova(ajustes);
            let mut total = 0;
            let mut x = 100;
            m.um(dedo(1, x, 500));
            while x < 1700 {
                x += passo;
                total += movimento(&m.um(dedo(1, x, 500))).0;
            }
            total
        };
        // Sem aceleração, a velocidade não muda nada.
        assert_eq!(percorrer(sem_aceleracao(), 4), 1200);
        assert_eq!(percorrer(sem_aceleracao(), 40), 1200);
        // Com aceleração, devagar (1 000 unidades/s) fica igual; rápido
        // (10 000 unidades/s) ganha 2,5 vezes.
        assert_eq!(percorrer(Ajustes::PADRAO, 4), 1200);
        assert_eq!(percorrer(Ajustes::PADRAO, 40), 3000);
    }

    #[test]
    fn rolagem_com_dois_dedos_e_inversao() {
        let rolar = |ajustes: Ajustes, de: u16, para: u16, dx: u16| {
            let mut m = Bancada::nova(ajustes);
            let mut eventos = m.dois(dedo(1, 400, de), dedo(2, 800, de));
            eventos.extend(m.dois(dedo(1, 400 + dx, para), dedo(2, 800 + dx, para)));
            assert_eq!(movimento(&eventos), (0, 0));
            rolagem(&eventos)
        };
        // 48 unidades para baixo = um dente para baixo.
        assert_eq!(rolar(Ajustes::PADRAO, 300, 348, 0), (-120, 0));
        assert_eq!(rolar(Ajustes::PADRAO, 348, 300, 0), (120, 0));
        assert_eq!(rolar(Ajustes::PADRAO, 300, 300, 48), (0, 120));
        let natural = Ajustes {
            inverter_rolagem: true,
            ..Ajustes::PADRAO
        };
        assert_eq!(rolar(natural, 300, 348, 0), (120, 0));
        assert_eq!(rolar(natural, 300, 300, 48), (0, -120));
    }

    #[test]
    fn rolagem_lenta_e_acumulada_e_ordem_dos_dedos_nao_importa() {
        let mut m = Bancada::nova(Ajustes::PADRAO);
        let mut total = (0, 0);
        m.dois(dedo(1, 400, 300), dedo(2, 800, 300));
        for i in 1..=24u16 {
            // Dois em dois: a média passa da zona morta; troca a ordem dos slots.
            let e = if i % 2 == 0 {
                m.dois(dedo(1, 400, 300 + 2 * i), dedo(2, 800, 300 + 2 * i))
            } else {
                m.dois(dedo(2, 800, 300 + 2 * i), dedo(1, 400, 300 + 2 * i))
            };
            let (v, h) = rolagem(&e);
            total = (total.0 + v, total.1 + h);
        }
        assert_eq!(total, (-120, 0));
    }

    #[test]
    fn sem_rolagem_dois_dedos_movem_o_ponteiro() {
        let mut m = Bancada::nova(Ajustes {
            rolagem_com_dois_dedos: false,
            ..sem_aceleracao()
        });
        m.dois(dedo(1, 400, 300), dedo(2, 800, 300));
        let e = m.dois(dedo(1, 440, 300), dedo(2, 800, 900));
        assert_eq!(movimento(&e), (30, 0));
        assert_eq!(rolagem(&e), (0, 0));
    }

    #[test]
    fn de_dois_dedos_para_um_nao_salta() {
        let mut m = Bancada::nova(sem_aceleracao());
        m.dois(dedo(1, 400, 300), dedo(2, 800, 300));
        m.dois(dedo(1, 400, 360), dedo(2, 800, 360));
        // Fica só o dedo 2: começa do zero.
        assert!(m.relatorio([NENHUM, dedo(2, 800, 360)], false).is_empty());
        assert_eq!(
            movimento(&m.relatorio([NENHUM, dedo(2, 840, 360)], false)),
            (30, 0)
        );
    }

    #[test]
    fn clique_pela_metade_e_soltura_do_mesmo_botao() {
        let mut m = Bancada::nova(Ajustes::PADRAO);
        m.um(dedo(1, 300, 500));
        assert_eq!(
            botoes(&m.relatorio([dedo(1, 300, 500), NENHUM], true)),
            [(Botao::Esquerdo, true)]
        );
        // O dedo escorrega para a direita, mas solta o mesmo botão.
        assert!(botoes(&m.relatorio([dedo(1, 1500, 500), NENHUM], true)).is_empty());
        assert_eq!(
            botoes(&m.relatorio([dedo(1, 1500, 500), NENHUM], false)),
            [(Botao::Esquerdo, false)]
        );

        assert_eq!(
            botoes(&m.relatorio([dedo(1, 1500, 500), NENHUM], true)),
            [(Botao::Direito, true)]
        );
        assert_eq!(
            botoes(&m.relatorio([dedo(1, 300, 500), NENHUM], false)),
            [(Botao::Direito, false)]
        );
        // Sem dedo: esquerdo. Borda exata: 960 já é a metade direita.
        assert_eq!(
            botoes(&m.relatorio([NENHUM, NENHUM], true)),
            [(Botao::Esquerdo, true)]
        );
        m.relatorio([NENHUM, NENHUM], false);
        assert_eq!(
            botoes(&m.relatorio([NENHUM, dedo(3, 960, 10)], true)),
            [(Botao::Direito, true)]
        );
        // O clique físico não vira também um toque para clicar.
        assert_eq!(
            botoes(&m.relatorio([NENHUM, NENHUM], false)),
            [(Botao::Direito, false)]
        );
    }

    #[test]
    fn toque_para_clicar_dentro_da_janela() {
        let mut m = Bancada::nova(Ajustes::PADRAO);
        m.um(dedo(1, 500, 500));
        m.um(dedo(1, 503, 501));
        assert_eq!(
            botoes(&m.nada()),
            [(Botao::Esquerdo, true), (Botao::Esquerdo, false)]
        );
        // Só uma vez: o relatório seguinte, sem dedo, não repete.
        assert!(m.nada().is_empty());
    }

    #[test]
    fn toque_longo_ou_com_movimento_nao_clica() {
        // Longo: 50 relatórios de 4 ms = 200 ms.
        let mut m = Bancada::nova(Ajustes::PADRAO);
        for _ in 0..50 {
            m.um(dedo(1, 500, 500));
        }
        assert!(botoes(&m.nada()).is_empty());

        // No limite de tempo: 44 relatórios, 176 ms do primeiro ao último sem dedo.
        let mut m = Bancada::nova(Ajustes::PADRAO);
        for _ in 0..44 {
            m.um(dedo(1, 500, 500));
        }
        assert_eq!(botoes(&m.nada()).len(), 2);

        // Movido: 40 unidades passa do percurso máximo.
        let mut m = Bancada::nova(Ajustes::PADRAO);
        m.um(dedo(1, 500, 500));
        m.um(dedo(1, 540, 500));
        assert!(botoes(&m.nada()).is_empty());

        // Desligado.
        let mut m = Bancada::nova(Ajustes {
            toque_para_clicar: false,
            ..Ajustes::PADRAO
        });
        m.um(dedo(1, 500, 500));
        assert!(m.nada().is_empty());
    }

    #[test]
    fn toque_com_dois_dedos_clica_o_direito() {
        let mut m = Bancada::nova(Ajustes::PADRAO);
        m.um(dedo(1, 500, 500));
        m.dois(dedo(1, 500, 500), dedo(2, 900, 500));
        m.dois(dedo(1, 501, 500), dedo(2, 900, 501));
        // Um dedo levanta antes do outro: ainda é o mesmo gesto.
        m.relatorio([NENHUM, dedo(2, 900, 501)], false);
        assert_eq!(
            botoes(&m.nada()),
            [(Botao::Direito, true), (Botao::Direito, false)]
        );
    }

    #[test]
    fn soltar_tudo_solta_o_botao_apertado() {
        let mut m = Bancada::nova(Ajustes::PADRAO);
        assert!(m.mouse.soltar_tudo().is_empty());
        m.relatorio([dedo(1, 1500, 500), NENHUM], true);
        let soltos: Vec<_> = m.mouse.soltar_tudo().iter().collect();
        assert_eq!(botoes(&soltos), [(Botao::Direito, false)]);
        // Soltar o clique depois não repete a soltura nem vira toque para clicar.
        assert!(m.relatorio([NENHUM, NENHUM], false).is_empty());
        // E não sobra nada para soltar.
        assert!(m.mouse.soltar_tudo().is_empty());
    }

    #[test]
    fn ajustar_vale_no_proximo_relatorio() {
        let mut m = Bancada::nova(sem_aceleracao());
        m.um(dedo(1, 500, 500));
        m.mouse.ajustar(Ajustes {
            sensibilidade: 200,
            ..sem_aceleracao()
        });
        assert_eq!(m.mouse.ajustes().sensibilidade, 200);
        assert_eq!(movimento(&m.um(dedo(1, 540, 500))), (60, 0));
    }

    #[test]
    fn coordenadas_fora_do_touchpad_sao_limitadas() {
        let mut m = Bancada::nova(sem_aceleracao());
        m.um(dedo(1, 1900, 1000));
        // u16::MAX vira 1920: 20 unidades, 15 pixels.
        assert_eq!(movimento(&m.um(dedo(1, u16::MAX, 1000))), (15, 0));
    }

    /// Gerador pseudoaleatório pequeno, de sequência fixa (xorshift de 64 bits).
    struct Gerador(u64);

    impl Gerador {
        fn proximo(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }

        fn toque(&mut self) -> Toque {
            let r = self.proximo();
            let x = match r % 4 {
                0 => u16::MAX,
                1 => (r >> 8) as u16,
                _ => ((r >> 8) % 1921) as u16,
            };
            let y = match (r >> 32) % 4 {
                0 => u16::MAX,
                1 => (r >> 40) as u16,
                _ => ((r >> 40) % 1081) as u16,
            };
            Toque {
                ativo: !(r >> 2).is_multiple_of(3),
                id: ((r >> 56) % 3) as u8,
                x,
                y,
            }
        }
    }

    #[test]
    fn nao_entra_em_panico_com_entrada_qualquer() {
        let mut g = Gerador(0x9E37_79B9_7F4A_7C15);
        let ajustes_possiveis = [
            Ajustes::PADRAO,
            Ajustes {
                sensibilidade: u16::MAX,
                aceleracao: true,
                rolagem_com_dois_dedos: false,
                inverter_rolagem: true,
                toque_para_clicar: true,
            },
            Ajustes {
                sensibilidade: 0,
                aceleracao: false,
                rolagem_com_dois_dedos: true,
                inverter_rolagem: true,
                toque_para_clicar: false,
            },
        ];
        for ajustes in ajustes_possiveis {
            let mut m = Mouse::novo(ajustes);
            let mut agora: u64 = 0;
            let mut apertados = 0i32;
            for _ in 0..20_000 {
                let r = g.proximo();
                agora = match r % 8 {
                    0 => r >> 3,
                    1 => 0,
                    2 => u64::MAX,
                    3 => agora.saturating_sub(r % 100_000),
                    _ => agora.saturating_add(r % 20_000),
                };
                let toques = [g.toque(), g.toque()];
                let clique = (r >> 20).is_multiple_of(5);
                let eventos = if (r >> 30).is_multiple_of(997) {
                    m.soltar_tudo()
                } else {
                    m.processar(toques, clique, agora)
                };
                assert!(eventos.len() <= Eventos::CAPACIDADE);
                for e in eventos.iter() {
                    if let Evento::Botao { apertado, .. } = e {
                        apertados += if apertado { 1 } else { -1 };
                    }
                }
                // Nunca solta o que não apertou nem aperta dois de uma vez.
                assert!((0..=1).contains(&apertados));
            }
        }
    }
}
