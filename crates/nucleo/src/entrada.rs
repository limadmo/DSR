//! Relatórios de entrada: o que o controle envia.
//!
//! O conteúdo é o mesmo no USB e no Bluetooth, com 63 bytes. Muda o
//! envelope: no USB há um byte de identificador antes; no Bluetooth há dois
//! bytes antes e um CRC32 nos quatro últimos.

use crate::Transporte;
use crate::crc::{SEMENTE_ENTRADA, crc32_com_semente};

/// Tamanho do relatório de entrada completo por USB, com o identificador.
pub const TAMANHO_USB: usize = 64;
/// Tamanho do relatório de entrada completo por Bluetooth, com o identificador e o CRC.
pub const TAMANHO_BLUETOOTH: usize = 78;

const ID_USB: u8 = 0x01;
pub(crate) const ID_BLUETOOTH: u8 = 0x31;
const TAMANHO_CORPO: usize = 63;

/// No Bluetooth, os 4 bits baixos do segundo byte dizem o que o relatório
/// traz. Nos relatórios de estado capturados de um DualSense real valem 1.
pub(crate) const MASCARA_DO_CONTEUDO_BLUETOOTH: u8 = 0x0F;
/// O relatório traz áudio do microfone no lugar do estado do controle.
pub(crate) const CONTEUDO_BLUETOOTH_AUDIO_DO_MICROFONE: u8 = 0x02;

/// Motivo de um relatório de entrada não ter sido lido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroEntrada {
    /// Identificador ou tamanho que não corresponde a um relatório de entrada.
    RelatorioDesconhecido,
    /// Relatório reduzido do Bluetooth. O controle só passa a enviar o
    /// relatório completo depois que a calibração é lida.
    ModoReduzido,
    /// O CRC do relatório por Bluetooth não confere.
    CrcInvalido,
    /// Relatório do Bluetooth que traz áudio do microfone, e não o estado do
    /// controle. Não é defeito: quem lê o estado descarta e espera o próximo.
    /// O pacote de voz sai por [`crate::microfone::pacote`].
    ///
    /// Vista num controle real em 10/12/2026, com o microfone ligado por
    /// Bluetooth (issue 31).
    AudioDoMicrofone,
}

/// Lê um relatório de entrada, com o byte de identificador na frente.
///
/// O transporte é deduzido do identificador e do tamanho.
///
/// # Errors
///
/// Devolve [`ErroEntrada`] quando o relatório não é o completo, está
/// corrompido ou traz áudio do microfone em vez do estado.
pub fn interpretar(dados: &[u8]) -> Result<Entrada, ErroEntrada> {
    match dados.first() {
        Some(&ID_USB) if dados.len() == TAMANHO_USB => {
            let corpo = dados
                .get(1..)
                .and_then(<[u8]>::first_chunk::<TAMANHO_CORPO>)
                .ok_or(ErroEntrada::RelatorioDesconhecido)?;
            Ok(Entrada::do_corpo(Transporte::Usb, None, corpo))
        }
        Some(&ID_USB) => Err(ErroEntrada::ModoReduzido),
        Some(&ID_BLUETOOTH) => {
            let quadro = dados
                .first_chunk::<TAMANHO_BLUETOOTH>()
                .ok_or(ErroEntrada::RelatorioDesconhecido)?;
            let (conteudo, crc) = quadro
                .split_last_chunk::<4>()
                .ok_or(ErroEntrada::RelatorioDesconhecido)?;
            if crc32_com_semente(SEMENTE_ENTRADA, conteudo) != u32::from_le_bytes(*crc) {
                return Err(ErroEntrada::CrcInvalido);
            }
            // O CRC vem antes: sem ele não dá para confiar na marca.
            let marca = quadro[1];
            if marca & MASCARA_DO_CONTEUDO_BLUETOOTH == CONTEUDO_BLUETOOTH_AUDIO_DO_MICROFONE {
                return Err(ErroEntrada::AudioDoMicrofone);
            }
            let corpo = quadro
                .get(2..)
                .and_then(<[u8]>::first_chunk::<TAMANHO_CORPO>)
                .ok_or(ErroEntrada::RelatorioDesconhecido)?;
            Ok(Entrada::do_corpo(
                Transporte::Bluetooth,
                Some(marca >> 4),
                corpo,
            ))
        }
        _ => Err(ErroEntrada::RelatorioDesconhecido),
    }
}

/// Estado do controle num instante.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entrada {
    /// Por onde o relatório chegou.
    pub transporte: Transporte,
    /// Analógico esquerdo.
    pub analogico_esquerdo: Analogico,
    /// Analógico direito.
    pub analogico_direito: Analogico,
    /// Curso do gatilho esquerdo (L2), de 0 a 255.
    pub gatilho_esquerdo: u8,
    /// Curso do gatilho direito (R2), de 0 a 255.
    pub gatilho_direito: u8,
    /// Número de sequência do relatório. Só vale por USB.
    ///
    /// Conferido num DualSense real: por USB (09/12/2026) avança de um em um a
    /// cada relatório e dá a volta em 255; por Bluetooth (08/12/2026) ficou
    /// parado em 1 durante 1925 relatórios seguidos. Não use para detectar
    /// relatório perdido quando o transporte for Bluetooth.
    pub sequencia: u8,
    /// Os 4 bits altos do segundo byte do relatório por Bluetooth, de 0 a 15.
    /// Por USB não existe e vem `None`.
    ///
    /// Conferido num DualSense real em 09/12/2026: avançou de um em um, dando
    /// a volta em 15, em 2083 relatórios seguidos. Serve para detectar
    /// relatório perdido no Bluetooth, onde [`Entrada::sequencia`] não avança.
    pub contador_do_bluetooth: Option<u8>,
    /// Direcional digital.
    pub direcional: Direcional,
    /// Botões.
    pub botoes: Botoes,
    /// Giroscópio bruto: giro em torno dos eixos x, y e z do controle, nessa
    /// ordem (arfagem, guinada, rolagem). Precisa de calibração.
    ///
    /// Com o controle na posição de jogo (botões para cima, barra de luz para
    /// longe do jogador), x aponta para a direita, y para cima e z para o
    /// jogador. O giro positivo segue a regra da mão direita. Conferido num
    /// DualSense real em 09/12/2026, com os valores calibrados:
    ///
    /// - levantar a frente do controle é arfagem positiva;
    /// - girar no sentido anti-horário, visto de cima, é guinada positiva;
    /// - baixar a empunhadura esquerda é rolagem positiva.
    pub giroscopio: [i16; 3],
    /// Acelerômetro bruto, eixos x, y, z. Precisa de calibração.
    ///
    /// Os eixos são os de [`Entrada::giroscopio`]. Parado, o controle marca
    /// +1 g no eixo que aponta para cima. Conferido no mesmo controle e data,
    /// com os valores calibrados: +1 g em y com o controle deitado, +1 g em x
    /// com a empunhadura esquerda para baixo, e -1 g em z com a barra de luz
    /// para cima.
    pub acelerometro: [i16; 3],
    /// Relógio dos sensores, em unidades de um terço de microssegundo.
    pub marca_de_tempo_dos_sensores: u32,
    /// Os dois pontos de toque do touchpad.
    pub toques: [Toque; 2],
    /// Bateria.
    pub bateria: Bateria,
    /// Há fone ligado na saída do controle. Conferido num DualSense real em
    /// 09/12/2026: passou a verdadeiro ao plugar um fone de 3,5 mm e voltou a
    /// falso ao tirar.
    pub fone_conectado: bool,
    /// Há microfone ligado na saída do controle.
    pub microfone_conectado: bool,
    /// O microfone está no mudo.
    pub microfone_no_mudo: bool,
}

impl Entrada {
    /// O mesmo controle largado: analógicos no centro, e nenhuma tecla,
    /// gatilho ou dedo. A bateria, o fone e os sensores ficam como estavam.
    #[must_use]
    pub fn largada(mut self) -> Self {
        let centro = Analogico { x: 128, y: 128 };
        self.analogico_esquerdo = centro;
        self.analogico_direito = centro;
        self.gatilho_esquerdo = 0;
        self.gatilho_direito = 0;
        self.direcional = Direcional::Neutro;
        self.botoes = Botoes {
            // O direcional divide o primeiro byte com os botões: 8 é neutro.
            bits: [8, 0, 0],
        };
        for toque in &mut self.toques {
            toque.ativo = false;
        }
        self
    }

    fn do_corpo(
        transporte: Transporte,
        contador_do_bluetooth: Option<u8>,
        c: &[u8; TAMANHO_CORPO],
    ) -> Self {
        Self {
            transporte,
            analogico_esquerdo: Analogico { x: c[0], y: c[1] },
            analogico_direito: Analogico { x: c[2], y: c[3] },
            gatilho_esquerdo: c[4],
            gatilho_direito: c[5],
            sequencia: c[6],
            contador_do_bluetooth,
            direcional: Direcional::do_valor(c[7] & 0x0F),
            botoes: Botoes {
                bits: [c[7], c[8], c[9]],
            },
            giroscopio: [i16_em!(c, 15), i16_em!(c, 17), i16_em!(c, 19)],
            acelerometro: [i16_em!(c, 21), i16_em!(c, 23), i16_em!(c, 25)],
            marca_de_tempo_dos_sensores: u32::from_le_bytes([c[27], c[28], c[29], c[30]]),
            toques: [
                Toque::dos_bytes([c[32], c[33], c[34], c[35]]),
                Toque::dos_bytes([c[36], c[37], c[38], c[39]]),
            ],
            bateria: Bateria::do_status(c[52]),
            fone_conectado: c[53] & 0x01 != 0,
            microfone_conectado: c[53] & 0x02 != 0,
            microfone_no_mudo: c[53] & 0x04 != 0,
        }
    }

    /// Monta o relatório de entrada por USB que, lido por [`interpretar`],
    /// devolve este mesmo estado. Serve para levar o estado de um programa a
    /// outro sem inventar um segundo formato.
    ///
    /// O relatório só leva o que o estado guarda; o resto vai zerado. O
    /// direcional vai junto com os botões, no mesmo byte em que veio. O
    /// transporte e o [`Entrada::contador_do_bluetooth`] não cabem no
    /// relatório por USB: quem precisa deles leva à parte.
    #[must_use]
    pub fn relatorio_usb(&self) -> [u8; TAMANHO_USB] {
        // Cada posição é a mesma de `do_corpo`, com o índice constante: quem
        // confere o limite é o compilador.
        let mut c = [0u8; TAMANHO_CORPO];
        c[0] = self.analogico_esquerdo.x;
        c[1] = self.analogico_esquerdo.y;
        c[2] = self.analogico_direito.x;
        c[3] = self.analogico_direito.y;
        c[4] = self.gatilho_esquerdo;
        c[5] = self.gatilho_direito;
        c[6] = self.sequencia;
        [c[7], c[8], c[9]] = self.botoes.bits;
        let [giro_x, giro_y, giro_z] = self.giroscopio.map(i16::to_le_bytes);
        [c[15], c[16]] = giro_x;
        [c[17], c[18]] = giro_y;
        [c[19], c[20]] = giro_z;
        let [aceleracao_x, aceleracao_y, aceleracao_z] = self.acelerometro.map(i16::to_le_bytes);
        [c[21], c[22]] = aceleracao_x;
        [c[23], c[24]] = aceleracao_y;
        [c[25], c[26]] = aceleracao_z;
        [c[27], c[28], c[29], c[30]] = self.marca_de_tempo_dos_sensores.to_le_bytes();
        let [primeiro, segundo] = self.toques;
        [c[32], c[33], c[34], c[35]] = primeiro.para_bytes();
        [c[36], c[37], c[38], c[39]] = segundo.para_bytes();
        c[52] = self.bateria.para_status();
        c[53] = u8::from(self.fone_conectado)
            | u8::from(self.microfone_conectado) << 1
            | u8::from(self.microfone_no_mudo) << 2;

        let mut r = [0u8; TAMANHO_USB];
        r[0] = ID_USB;
        for (destino, origem) in r.iter_mut().skip(1).zip(c) {
            *destino = origem;
        }
        r
    }
}

/// Posição de um analógico. O centro fica perto de 128 em cada eixo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Analogico {
    /// Horizontal: 0 à esquerda, 255 à direita.
    pub x: u8,
    /// Vertical: 0 em cima, 255 embaixo.
    pub y: u8,
}

/// Direcional digital.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direcional {
    /// Nada pressionado.
    Neutro,
    /// Cima.
    Cima,
    /// Cima e direita.
    CimaDireita,
    /// Direita.
    Direita,
    /// Baixo e direita.
    BaixoDireita,
    /// Baixo.
    Baixo,
    /// Baixo e esquerda.
    BaixoEsquerda,
    /// Esquerda.
    Esquerda,
    /// Cima e esquerda.
    CimaEsquerda,
}

impl Direcional {
    const fn do_valor(valor: u8) -> Self {
        match valor {
            0 => Self::Cima,
            1 => Self::CimaDireita,
            2 => Self::Direita,
            3 => Self::BaixoDireita,
            4 => Self::Baixo,
            5 => Self::BaixoEsquerda,
            6 => Self::Esquerda,
            7 => Self::CimaEsquerda,
            _ => Self::Neutro,
        }
    }
}

/// Botões pressionados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Botoes {
    bits: [u8; 3],
}

macro_rules! botoes {
    ($($(#[$doc:meta])* $nome:ident => ($byte:literal, $bit:literal)),* $(,)?) => {
        impl Botoes {
            $(
                $(#[$doc])*
                #[must_use]
                pub const fn $nome(self) -> bool {
                    self.bits[$byte] & (1 << $bit) != 0
                }
            )*
        }
    };
}

botoes! {
    /// Quadrado.
    quadrado => (0, 4),
    /// Xis.
    xis => (0, 5),
    /// Círculo.
    circulo => (0, 6),
    /// Triângulo.
    triangulo => (0, 7),
    /// L1.
    l1 => (1, 0),
    /// R1.
    r1 => (1, 1),
    /// L2 passou do ponto de clique. O curso está em `gatilho_esquerdo`.
    l2 => (1, 2),
    /// R2 passou do ponto de clique. O curso está em `gatilho_direito`.
    r2 => (1, 3),
    /// Create, à esquerda do touchpad.
    create => (1, 4),
    /// Options, à direita do touchpad.
    options => (1, 5),
    /// Clique do analógico esquerdo.
    l3 => (1, 6),
    /// Clique do analógico direito.
    r3 => (1, 7),
    /// Botão PS.
    ps => (2, 0),
    /// Clique do touchpad.
    touchpad => (2, 1),
    /// Botão de mudo do microfone.
    mudo => (2, 2),
}

/// Largura do touchpad, em unidades do controle.
pub const LARGURA_DO_TOUCHPAD: u16 = 1920;
/// Altura do touchpad, em unidades do controle.
pub const ALTURA_DO_TOUCHPAD: u16 = 1080;

/// Um ponto de toque no touchpad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Toque {
    /// Há um dedo neste ponto.
    pub ativo: bool,
    /// Número que o controle dá ao toque e mantém enquanto o dedo não levanta.
    pub id: u8,
    /// Horizontal, de 0 a [`LARGURA_DO_TOUCHPAD`].
    pub x: u16,
    /// Vertical, de 0 a [`ALTURA_DO_TOUCHPAD`].
    pub y: u16,
}

impl Toque {
    const fn dos_bytes(b: [u8; 4]) -> Self {
        Self {
            ativo: b[0] & 0x80 == 0,
            id: b[0] & 0x7F,
            x: ((b[2] as u16 & 0x0F) << 8) | b[1] as u16,
            y: ((b[3] as u16) << 4) | (b[2] as u16 >> 4),
        }
    }

    /// O inverso de [`Toque::dos_bytes`].
    const fn para_bytes(self) -> [u8; 4] {
        let levantado = if self.ativo { 0 } else { 0x80 };
        [
            levantado | (self.id & 0x7F),
            (self.x & 0xFF) as u8,
            ((self.x >> 8) & 0x0F) as u8 | (((self.y & 0x0F) as u8) << 4),
            ((self.y >> 4) & 0xFF) as u8,
        ]
    }
}

/// Bateria do controle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bateria {
    /// Carga estimada, de 0 a 100. O controle informa em passos de 10.
    pub percentual: u8,
    /// O que a bateria está fazendo.
    pub estado: EstadoDaBateria,
}

/// O que a bateria está fazendo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoDaBateria {
    /// Em uso, sem carregar.
    Descarregando,
    /// Carregando.
    Carregando,
    /// Carga completa.
    Cheia,
    /// Não carrega: tensão ou temperatura fora da faixa.
    ForaDaFaixa,
    /// Erro de carga ou estado que o controle não explica.
    Desconhecido,
}

impl Bateria {
    const fn do_status(status: u8) -> Self {
        let nivel = status & 0x0F;
        let estimado = {
            // No máximo 15 * 10 + 5: cabe em u8.
            let p = nivel.saturating_mul(10).saturating_add(5);
            if p > 100 { 100 } else { p }
        };
        match status >> 4 {
            0x0 => Self {
                percentual: estimado,
                estado: EstadoDaBateria::Descarregando,
            },
            0x1 => Self {
                percentual: estimado,
                estado: EstadoDaBateria::Carregando,
            },
            0x2 => Self {
                percentual: 100,
                estado: EstadoDaBateria::Cheia,
            },
            0xA | 0xB => Self {
                percentual: 0,
                estado: EstadoDaBateria::ForaDaFaixa,
            },
            _ => Self {
                percentual: 0,
                estado: EstadoDaBateria::Desconhecido,
            },
        }
    }

    /// O inverso de [`Bateria::do_status`]: o byte que, lido, dá esta bateria.
    const fn para_status(self) -> u8 {
        // O controle informa a carga em passos de 10, do nível 0 ao 10.
        let nivel = if self.percentual >= 100 {
            10
        } else {
            self.percentual.saturating_sub(5) / 10
        };
        match self.estado {
            EstadoDaBateria::Descarregando => nivel,
            EstadoDaBateria::Carregando => 0x10 | nivel,
            EstadoDaBateria::Cheia => 0x20 | nivel,
            EstadoDaBateria::ForaDaFaixa => 0xA0,
            EstadoDaBateria::Desconhecido => 0xF0,
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Corpo de 63 bytes com valores escolhidos à mão, um por campo.
    fn corpo_de_exemplo() -> [u8; TAMANHO_CORPO] {
        let mut c = [0u8; TAMANHO_CORPO];
        c[0] = 10; // analógico esquerdo x
        c[1] = 20; // analógico esquerdo y
        c[2] = 30; // analógico direito x
        c[3] = 40; // analógico direito y
        c[4] = 50; // L2
        c[5] = 60; // R2
        c[6] = 7; // sequência
        c[7] = 0x20 | 0x02; // xis + direcional para a direita
        c[8] = 0x01 | 0x80; // L1 + R3
        c[9] = 0x04; // mudo
        c[15..17].copy_from_slice(&100i16.to_le_bytes());
        c[17..19].copy_from_slice(&(-200i16).to_le_bytes());
        c[19..21].copy_from_slice(&300i16.to_le_bytes());
        c[21..23].copy_from_slice(&(-8192i16).to_le_bytes());
        c[23..25].copy_from_slice(&8192i16.to_le_bytes());
        c[25..27].copy_from_slice(&1i16.to_le_bytes());
        c[27..31].copy_from_slice(&0x0102_0304u32.to_le_bytes());
        // Toque 0: ativo, id 5, x = 0x345, y = 0x12A.
        c[32] = 0x05;
        c[33] = 0x45;
        c[34] = 0xA3;
        c[35] = 0x12;
        // Toque 1: inativo.
        c[36] = 0x80;
        c[52] = 0x18; // carregando, nível 8
        c[53] = 0x05; // fone conectado + microfone no mudo
        c
    }

    fn quadro_usb() -> [u8; TAMANHO_USB] {
        let mut r = [0u8; TAMANHO_USB];
        r[0] = ID_USB;
        r[1..].copy_from_slice(&corpo_de_exemplo());
        r
    }

    fn quadro_bluetooth() -> [u8; TAMANHO_BLUETOOTH] {
        let mut r = [0u8; TAMANHO_BLUETOOTH];
        r[0] = ID_BLUETOOTH;
        r[2..2 + TAMANHO_CORPO].copy_from_slice(&corpo_de_exemplo());
        let crc = crc32_com_semente(SEMENTE_ENTRADA, &r[..TAMANHO_BLUETOOTH - 4]);
        r[TAMANHO_BLUETOOTH - 4..].copy_from_slice(&crc.to_le_bytes());
        r
    }

    fn conferir_campos(e: &Entrada) {
        assert_eq!(e.analogico_esquerdo, Analogico { x: 10, y: 20 });
        assert_eq!(e.analogico_direito, Analogico { x: 30, y: 40 });
        assert_eq!(e.gatilho_esquerdo, 50);
        assert_eq!(e.gatilho_direito, 60);
        assert_eq!(e.sequencia, 7);
        assert_eq!(e.direcional, Direcional::Direita);
        assert!(e.botoes.xis());
        assert!(e.botoes.l1());
        assert!(e.botoes.r3());
        assert!(e.botoes.mudo());
        assert!(!e.botoes.quadrado());
        assert!(!e.botoes.circulo());
        assert!(!e.botoes.ps());
        assert_eq!(e.giroscopio, [100, -200, 300]);
        assert_eq!(e.acelerometro, [-8192, 8192, 1]);
        assert_eq!(e.marca_de_tempo_dos_sensores, 0x0102_0304);
        assert_eq!(
            e.toques[0],
            Toque {
                ativo: true,
                id: 5,
                x: 0x345,
                y: 0x12A
            }
        );
        assert!(!e.toques[1].ativo);
        assert_eq!(
            e.bateria,
            Bateria {
                percentual: 85,
                estado: EstadoDaBateria::Carregando
            }
        );
        assert!(e.fone_conectado);
        assert!(!e.microfone_conectado);
        assert!(e.microfone_no_mudo);
    }

    #[test]
    fn le_relatorio_usb() {
        let e = interpretar(&quadro_usb()).unwrap();
        assert_eq!(e.transporte, Transporte::Usb);
        conferir_campos(&e);
    }

    #[test]
    fn largada_solta_as_teclas_e_guarda_o_resto() {
        let antes = interpretar(&quadro_usb()).unwrap();
        let depois = antes.largada();
        assert_eq!(depois.direcional, Direcional::Neutro);
        assert_eq!(depois.botoes.bits, [8, 0, 0]);
        assert_eq!([depois.gatilho_esquerdo, depois.gatilho_direito], [0, 0]);
        assert!(depois.toques.iter().all(|toque| !toque.ativo));
        assert_eq!(depois.bateria, antes.bateria);
        assert_eq!(depois.fone_conectado, antes.fone_conectado);
        assert_eq!(depois.microfone_conectado, antes.microfone_conectado);
        assert_eq!(depois.giroscopio, antes.giroscopio);
    }

    #[test]
    fn le_relatorio_bluetooth() {
        let e = interpretar(&quadro_bluetooth()).unwrap();
        assert_eq!(e.transporte, Transporte::Bluetooth);
        conferir_campos(&e);
    }

    #[test]
    fn aceita_buffer_bluetooth_maior_que_o_relatorio() {
        let mut maior = [0u8; TAMANHO_BLUETOOTH + 16];
        maior[..TAMANHO_BLUETOOTH].copy_from_slice(&quadro_bluetooth());
        assert!(interpretar(&maior).is_ok());
    }

    #[test]
    fn recusa_bluetooth_com_crc_errado() {
        let mut r = quadro_bluetooth();
        r[10] ^= 0xFF;
        assert_eq!(interpretar(&r), Err(ErroEntrada::CrcInvalido));
    }

    /// Troca o segundo byte de um relatório por Bluetooth e refaz o CRC.
    fn quadro_bluetooth_com_marca(marca: u8) -> [u8; TAMANHO_BLUETOOTH] {
        let mut r = quadro_bluetooth();
        r[1] = marca;
        let crc = crc32_com_semente(SEMENTE_ENTRADA, &r[..TAMANHO_BLUETOOTH - 4]);
        r[TAMANHO_BLUETOOTH - 4..].copy_from_slice(&crc.to_le_bytes());
        r
    }

    #[test]
    fn recusa_bluetooth_com_audio_do_microfone() {
        // 4 bits baixos em 2: áudio do microfone, com qualquer contador.
        for contador in 0..16u8 {
            assert_eq!(
                interpretar(&quadro_bluetooth_com_marca(contador << 4 | 0x02)),
                Err(ErroEntrada::AudioDoMicrofone)
            );
        }
        // 4 bits baixos em 1: estado, como nos relatórios do controle real.
        let estado = interpretar(&quadro_bluetooth_com_marca(0x41)).unwrap();
        assert_eq!(estado.contador_do_bluetooth, Some(4));
        conferir_campos(&estado);
        // O CRC é conferido antes da marca.
        let mut corrompido = quadro_bluetooth_com_marca(0x42);
        corrompido[10] ^= 0xFF;
        assert_eq!(interpretar(&corrompido), Err(ErroEntrada::CrcInvalido));
    }

    #[test]
    fn reconhece_o_modo_reduzido_do_bluetooth() {
        let reduzido = [ID_USB, 0x80, 0x80, 0x80, 0x80, 0x08, 0, 0, 0, 0];
        assert_eq!(interpretar(&reduzido), Err(ErroEntrada::ModoReduzido));
    }

    #[test]
    fn recusa_o_que_nao_conhece() {
        assert_eq!(interpretar(&[]), Err(ErroEntrada::RelatorioDesconhecido));
        assert_eq!(
            interpretar(&[0x99; 64]),
            Err(ErroEntrada::RelatorioDesconhecido)
        );
        assert_eq!(
            interpretar(&[ID_BLUETOOTH; 20]),
            Err(ErroEntrada::RelatorioDesconhecido)
        );
    }

    #[test]
    fn o_relatorio_montado_do_estado_volta_ao_mesmo_estado() {
        let do_usb = interpretar(&quadro_usb()).unwrap();
        assert_eq!(interpretar(&do_usb.relatorio_usb()), Ok(do_usb));
        // O que veio pelo Bluetooth volta igual, menos o que é do envelope.
        let do_bluetooth = interpretar(&quadro_bluetooth()).unwrap();
        let de_volta = interpretar(&do_bluetooth.relatorio_usb()).unwrap();
        assert_eq!(
            Entrada {
                transporte: Transporte::Bluetooth,
                contador_do_bluetooth: do_bluetooth.contador_do_bluetooth,
                ..de_volta
            },
            do_bluetooth
        );
    }

    #[test]
    fn todo_byte_de_botoes_toques_e_bateria_volta_igual() {
        // Cada byte que o estado guarda em pedaços, com todos os valores.
        for valor in 0..=u8::MAX {
            let mut quadro = quadro_usb();
            // Botões (com o direcional), os dois toques, a bateria e as chaves.
            for posicao in (7..10).chain(32..40).chain(52..54) {
                quadro[1 + posicao] = valor.wrapping_mul(31).wrapping_add(posicao as u8);
            }
            quadro[1 + 52] = valor;
            let lido = interpretar(&quadro).unwrap();
            assert_eq!(
                interpretar(&lido.relatorio_usb()),
                Ok(lido),
                "valor {valor}"
            );
        }
    }

    #[test]
    fn direcional_neutro_e_valores_fora_da_tabela() {
        assert_eq!(Direcional::do_valor(8), Direcional::Neutro);
        assert_eq!(Direcional::do_valor(15), Direcional::Neutro);
        assert_eq!(Direcional::do_valor(0), Direcional::Cima);
        assert_eq!(Direcional::do_valor(7), Direcional::CimaEsquerda);
    }

    #[test]
    fn bateria_em_cada_estado() {
        assert_eq!(
            Bateria::do_status(0x03),
            Bateria {
                percentual: 35,
                estado: EstadoDaBateria::Descarregando
            }
        );
        assert_eq!(Bateria::do_status(0x0A).percentual, 100);
        assert_eq!(Bateria::do_status(0x25).estado, EstadoDaBateria::Cheia);
        assert_eq!(Bateria::do_status(0x25).percentual, 100);
        assert_eq!(
            Bateria::do_status(0xB0).estado,
            EstadoDaBateria::ForaDaFaixa
        );
        assert_eq!(
            Bateria::do_status(0xF0).estado,
            EstadoDaBateria::Desconhecido
        );
    }
}
