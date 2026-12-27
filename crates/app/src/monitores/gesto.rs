//! O gesto: segurar L1, R1 e um lado do direcional por 2 segundos.
//!
//! O primeiro toque num lado é sempre a primeira cena dele, para dar certo
//! sem olhar. Com mais de uma cena no mesmo lado, soltar o direcional e
//! apertar o mesmo lado de novo, sem largar L1 e R1, passa para a próxima.
//!
//! Aqui só há a regra: quem lê o controle é o serviço, e quem troca é
//! [`super::trabalho`].

use std::time::{Duration, Instant};

use super::cenas::Lado;

/// Quanto tempo segurar.
pub const SEGURAR: Duration = Duration::from_secs(2);

/// O que interessa do controle, como o serviço o vê.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Teclas {
    /// L1 e R1 juntos.
    pub ombros: bool,
    /// O lado do direcional apertado.
    pub lado: Option<Lado>,
    /// O direcional está numa diagonal: o dedo escorregou, mas não soltou.
    pub diagonal: bool,
    /// ✕ apertado.
    pub xis: bool,
    /// ○ apertado.
    pub circulo: bool,
    /// Com a pergunta aberta, o botão para onde o direcional aponta: ficar,
    /// à esquerda (`true`), ou voltar, à direita.
    pub para_ficar: Option<bool>,
}

impl Teclas {
    /// O que serve de resposta à pergunta.
    #[must_use]
    pub fn so_a_resposta(self) -> Self {
        Self {
            xis: self.xis,
            circulo: self.circulo,
            para_ficar: self.para_ficar,
            ..Self::default()
        }
    }

    /// As de `velhas` que seguem apertadas aqui.
    #[must_use]
    pub fn ainda(self, velhas: Self) -> Self {
        Self {
            xis: self.xis && velhas.xis,
            circulo: self.circulo && velhas.circulo,
            para_ficar: self
                .para_ficar
                .filter(|_| self.para_ficar == velhas.para_ficar),
            ..Self::default()
        }
    }

    /// Estas teclas sem a resposta que está em `velhas`.
    #[must_use]
    pub fn sem(self, velhas: Self) -> Self {
        Self {
            xis: self.xis && !velhas.xis,
            circulo: self.circulo && !velhas.circulo,
            para_ficar: self.para_ficar.filter(|_| velhas.para_ficar.is_none()),
            ..self
        }
    }
}

/// Um destino do gesto: a cena `vez` (contando do zero) de um lado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Destino {
    /// O lado do direcional.
    pub lado: Lado,
    /// Qual das cenas desse lado.
    pub vez: usize,
}

/// Em que pé está o gesto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Passo {
    /// Nada.
    Solto,
    /// L1 e R1 presos, com o último lado apertado, se já houve um.
    Preso(Option<Destino>),
    /// Contando os 2 segundos.
    Segurando { destino: Destino, ate: Instant },
    /// Já valeu, ou foi cancelado: só recomeça depois de soltar L1 ou R1.
    Feito,
}

/// O gesto, acompanhado tecla a tecla.
#[derive(Debug)]
pub struct Gesto {
    passo: Passo,
}

impl Default for Gesto {
    fn default() -> Self {
        Self {
            passo: Passo::Solto,
        }
    }
}

impl Gesto {
    /// As teclas mudaram. `quantas` diz quantas cenas há num lado.
    pub fn teclas(&mut self, teclas: Teclas, agora: Instant, quantas: impl Fn(Lado) -> usize) {
        if !teclas.ombros {
            self.passo = Passo::Solto;
            return;
        }
        let ultimo = match self.passo {
            Passo::Feito => return,
            Passo::Solto => {
                // O direcional apertado antes de L1 e R1 também conta: a ordem
                // dos dedos não importa.
                None
            }
            Passo::Preso(ultimo) => ultimo,
            Passo::Segurando { destino, .. } => {
                if teclas.diagonal || teclas.lado == Some(destino.lado) {
                    return;
                }
                Some(destino)
            }
        };
        self.passo = match teclas.lado {
            None => Passo::Preso(ultimo),
            Some(lado) => {
                let vez = match ultimo {
                    Some(antes) if antes.lado == lado => (antes.vez + 1) % quantas(lado).max(1),
                    _ => 0,
                };
                Passo::Segurando {
                    destino: Destino { lado, vez },
                    ate: agora + SEGURAR,
                }
            }
        };
    }

    /// O destino que está sendo segurado e quando ele vale.
    pub const fn segurando(&self) -> Option<(Destino, Instant)> {
        match self.passo {
            Passo::Segurando { destino, ate } => Some((destino, ate)),
            _ => None,
        }
    }

    /// O destino, se os 2 segundos acabaram. Só o diz uma vez.
    pub fn completou(&mut self, agora: Instant) -> Option<Destino> {
        let (destino, ate) = self.segurando()?;
        if agora < ate {
            return None;
        }
        self.passo = Passo::Feito;
        Some(destino)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const fn com(lado: Option<Lado>) -> Teclas {
        Teclas {
            ombros: true,
            lado,
            diagonal: false,
            xis: false,
            circulo: false,
            para_ficar: None,
        }
    }

    const SOLTAS: Teclas = Teclas {
        ombros: false,
        ..com(None)
    };

    const fn destino(lado: Lado, vez: usize) -> Destino {
        Destino { lado, vez }
    }

    #[test]
    fn segurar_dois_segundos_vale_uma_vez() {
        let mut gesto = Gesto::default();
        let zero = Instant::now();
        gesto.teclas(com(None), zero, |_| 1);
        assert_eq!(gesto.segurando(), None);
        gesto.teclas(com(Some(Lado::Direita)), zero, |_| 1);
        assert_eq!(
            gesto.segurando(),
            Some((destino(Lado::Direita, 0), zero + SEGURAR))
        );
        assert_eq!(gesto.completou(zero + SEGURAR / 2), None);
        assert_eq!(
            gesto.completou(zero + SEGURAR),
            Some(destino(Lado::Direita, 0))
        );
        // Quem segue segurando não troca de novo, nem mudando de lado.
        gesto.teclas(com(Some(Lado::Esquerda)), zero + SEGURAR, |_| 1);
        assert_eq!(gesto.completou(zero + SEGURAR * 9), None);
        gesto.teclas(SOLTAS, zero + SEGURAR * 9, |_| 1);
        gesto.teclas(com(Some(Lado::Esquerda)), zero + SEGURAR * 9, |_| 1);
        assert_eq!(
            gesto.completou(zero + SEGURAR * 10),
            Some(destino(Lado::Esquerda, 0))
        );
    }

    #[test]
    fn soltar_antes_cancela() {
        let zero = Instant::now();
        for solta in [SOLTAS, com(None)] {
            let mut gesto = Gesto::default();
            gesto.teclas(com(Some(Lado::Cima)), zero, |_| 1);
            gesto.teclas(solta, zero + SEGURAR / 2, |_| 1);
            assert_eq!(gesto.segurando(), None);
            assert_eq!(gesto.completou(zero + SEGURAR * 3), None);
        }
    }

    #[test]
    fn so_o_direcional_ou_so_os_ombros_nao_e_gesto() {
        let mut gesto = Gesto::default();
        let zero = Instant::now();
        gesto.teclas(
            Teclas {
                lado: Some(Lado::Cima),
                ..SOLTAS
            },
            zero,
            |_| 1,
        );
        assert_eq!(gesto.completou(zero + SEGURAR * 2), None);
        // Prender L1 e R1 com o direcional já apertado começa a contar daí.
        gesto.teclas(com(Some(Lado::Cima)), zero + SEGURAR * 2, |_| 1);
        assert_eq!(
            gesto.segurando(),
            Some((destino(Lado::Cima, 0), zero + SEGURAR * 3))
        );
    }

    #[test]
    fn mudar_de_lado_recomeca_a_contagem() {
        let mut gesto = Gesto::default();
        let zero = Instant::now();
        gesto.teclas(com(Some(Lado::Cima)), zero, |_| 1);
        gesto.teclas(com(Some(Lado::Baixo)), zero + SEGURAR / 2, |_| 1);
        assert_eq!(gesto.completou(zero + SEGURAR), None);
        assert_eq!(
            gesto.completou(zero + SEGURAR / 2 + SEGURAR),
            Some(destino(Lado::Baixo, 0))
        );
    }

    #[test]
    fn o_dedo_que_escorrega_para_a_diagonal_nao_perde_a_contagem() {
        let mut gesto = Gesto::default();
        let zero = Instant::now();
        gesto.teclas(com(Some(Lado::Direita)), zero, |_| 1);
        gesto.teclas(
            Teclas {
                diagonal: true,
                ..com(None)
            },
            zero + SEGURAR / 2,
            |_| 1,
        );
        gesto.teclas(com(Some(Lado::Direita)), zero + SEGURAR / 2, |_| 1);
        assert_eq!(
            gesto.completou(zero + SEGURAR),
            Some(destino(Lado::Direita, 0))
        );
    }

    #[test]
    fn repetir_o_lado_passa_pelas_cenas_dele_e_da_a_volta() {
        let mut gesto = Gesto::default();
        let zero = Instant::now();
        let mut vezes = Vec::new();
        for _ in 0..4 {
            gesto.teclas(com(Some(Lado::Direita)), zero, |_| 3);
            vezes.extend(gesto.segurando().map(|(d, _)| d.vez));
            gesto.teclas(com(None), zero, |_| 3);
        }
        assert_eq!(vezes, [0, 1, 2, 0]);
        // Outro lado começa da primeira, e voltar também.
        gesto.teclas(com(Some(Lado::Cima)), zero, |_| 3);
        gesto.teclas(com(Some(Lado::Direita)), zero, |_| 3);
        assert_eq!(gesto.segurando().map(|(d, _)| d.vez), Some(0));
        // Soltar L1 ou R1 também: o primeiro toque é sempre a mesma cena.
        gesto.teclas(com(None), zero, |_| 3);
        gesto.teclas(SOLTAS, zero, |_| 3);
        gesto.teclas(com(Some(Lado::Direita)), zero, |_| 3);
        assert_eq!(gesto.segurando().map(|(d, _)| d.vez), Some(0));
    }

    #[test]
    fn lado_sem_cena_nao_estraga_a_conta() {
        let mut gesto = Gesto::default();
        let zero = Instant::now();
        for _ in 0..2 {
            gesto.teclas(com(Some(Lado::Baixo)), zero, |_| 0);
            assert_eq!(gesto.segurando().map(|(d, _)| d.vez), Some(0));
            gesto.teclas(com(None), zero, |_| 0);
        }
    }
}
