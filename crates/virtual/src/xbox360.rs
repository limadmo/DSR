//! Xbox 360 com fio virtual (045E:028E), para os jogos que só leem a XInput.
//!
//! O Windows carrega o `xusb22` para ele, e o botão Guia (o PS do DualSense)
//! chega à Game Bar, que só aceita o botão Xbox de um controle Xbox.
//!
//! Só a interface 0 do controle real (entrada e vibração) é oferecida: a de
//! áudio e a de segurança não fazem falta no PC.
//!
//! Os bytes dos descritores, do descritor de classe 0x21 e das respostas aos
//! pedidos de fabricante vêm do DSZ (<https://github.com/MaximumFreak/dsz>,
//! `crates/dsz/src/virt/usbip/descriptors.rs`), licença MIT,
//! "Copyright (c) 2026 DSZ contributors". O formato do relatório de entrada
//! e da vibração é o do controle real, conferido também em
//! <https://tattiebogle.net/ProjectRoot/Xbox360Controller/UsbInfo> (só
//! fatos).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ds_nucleo::entrada::{Direcional, Entrada};
use ds_usbip::operacao::{Aparelho, Interface, Velocidade};
use ds_usbip::servidor::AparelhoVirtual;
use ds_usbip::urb::{Direcao, Envio, Resposta};

use crate::usb::{self, Descritores, EstadoUsb, Setup};

/// Fornecedor: Microsoft.
pub const FORNECEDOR: u16 = 0x045E;
/// Produto: Xbox 360 Controller (com fio).
pub const PRODUTO: u16 = 0x028E;
/// Identificador no servidor USB/IP.
pub const BUSID: &str = "1-2";

/// Endpoint de entrada (0x81), sem o bit de direção.
const ENDPOINT_DE_ENTRADA: u32 = 1;
/// Endpoint de saída (0x01).
const ENDPOINT_DE_SAIDA: u32 = 1;

/// Tamanho do relatório de entrada.
pub const TAMANHO_DA_ENTRADA: usize = 20;

#[rustfmt::skip]
const APARELHO: [u8; 18] = [
    0x12, 0x01, 0x00, 0x02, // USB 2.0
    0xFF, 0xFF, 0xFF, 0x08, // classe do fabricante; endpoint 0 de 8 bytes
    0x5E, 0x04, 0x8E, 0x02, // 045E:028E
    0x14, 0x01,             // versão 1.14
    0x01, 0x02, 0x03,       // textos: fabricante, produto, série
    0x01,                   // uma configuração
];

#[rustfmt::skip]
const CONFIGURACAO: [u8; 49] = [
    0x09, 0x02, 0x31, 0x00, 0x01, 0x01, 0x00, 0xA0, 0xFA,
    // Interface 0: FF/5D/01, dois endpoints.
    0x09, 0x04, 0x00, 0x00, 0x02, 0xFF, 0x5D, 0x01, 0x00,
    // Descritor de classe 0x21, que o xusb22 lê para saber os endpoints.
    0x11, 0x21, 0x00, 0x01, 0x01, 0x25, 0x81, 0x14, 0x00,
    0x00, 0x00, 0x00, 0x13, 0x01, 0x08, 0x00, 0x00,
    // 0x81: interrupção de entrada, 32 bytes, a cada 1 ms.
    0x07, 0x05, 0x81, 0x03, 0x20, 0x00, 0x01,
    // 0x01: interrupção de saída, 32 bytes, a cada 8 ms.
    0x07, 0x05, 0x01, 0x03, 0x20, 0x00, 0x08,
];

const DESCRITORES: Descritores = Descritores {
    aparelho: &APARELHO,
    configuracao: &CONFIGURACAO,
    textos: &["PS5-REVENGE", "Controller", "PS5R0001"],
    relatorios_hid: &[],
};

/// Pedido de fabricante de entrada dirigido à interface (`bmRequestType`).
const FABRICANTE_DE_ENTRADA: u8 = 0xC1;
/// O que o controle sabe vibrar (`C1 01`, `wValue` 0).
const CAPACIDADE_DE_VIBRACAO: [u8; 8] = [0x00, 0x08, 0x00, 0xFF, 0xFF, 0x00, 0x00, 0x00];
/// Quais bits da entrada valem (`C1 01`, `wValue` 0x0100): todos os botões
/// menos o bit 11, e eixos de 10 bits.
const MASCARA_DA_ENTRADA: [u8; 20] = [
    0x00, 0x14, 0xFF, 0xF7, 0xFF, 0xFF, 0xC0, 0xFF, 0xC0, 0xFF, 0xC0, 0xFF, 0xC0, 0xFF, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
];

/// Bits de `wButtons`.
mod botao {
    pub const CIMA: u16 = 0x0001;
    pub const BAIXO: u16 = 0x0002;
    pub const ESQUERDA: u16 = 0x0004;
    pub const DIREITA: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    pub const BACK: u16 = 0x0020;
    pub const L3: u16 = 0x0040;
    pub const R3: u16 = 0x0080;
    pub const LB: u16 = 0x0100;
    pub const RB: u16 = 0x0200;
    pub const GUIA: u16 = 0x0400;
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;
}

/// O relatório de entrada de 20 bytes para o estado do DualSense.
///
/// Cruz é A, Círculo é B, Quadrado é X, Triângulo é Y, Create é Back,
/// Options é Start e PS é Guia. No Xbox o eixo vertical cresce para cima;
/// no DualSense, para baixo.
#[must_use]
pub fn relatorio(entrada: &Entrada) -> [u8; TAMANHO_DA_ENTRADA] {
    let b = entrada.botoes;
    let (cima, baixo, esquerda, direita) = direcoes(entrada.direcional);
    let pares = [
        (cima, botao::CIMA),
        (baixo, botao::BAIXO),
        (esquerda, botao::ESQUERDA),
        (direita, botao::DIREITA),
        (b.options(), botao::START),
        (b.create(), botao::BACK),
        (b.l3(), botao::L3),
        (b.r3(), botao::R3),
        (b.l1(), botao::LB),
        (b.r1(), botao::RB),
        (b.ps(), botao::GUIA),
        (b.xis(), botao::A),
        (b.circulo(), botao::B),
        (b.quadrado(), botao::X),
        (b.triangulo(), botao::Y),
    ];
    let botoes = pares
        .iter()
        .filter(|(apertado, _)| *apertado)
        .fold(0u16, |soma, (_, bit)| soma | bit);
    let mut r = [0u8; TAMANHO_DA_ENTRADA];
    r[1] = 0x14;
    r[2..4].copy_from_slice(&botoes.to_le_bytes());
    r[4] = entrada.gatilho_esquerdo;
    r[5] = entrada.gatilho_direito;
    let eixos = [
        horizontal(entrada.analogico_esquerdo.x),
        vertical(entrada.analogico_esquerdo.y),
        horizontal(entrada.analogico_direito.x),
        vertical(entrada.analogico_direito.y),
    ];
    for (i, eixo) in eixos.into_iter().enumerate() {
        r[6 + 2 * i..8 + 2 * i].copy_from_slice(&eixo.to_le_bytes());
    }
    r
}

/// Nada apertado, analógicos no meio (128), como o DualSense parado.
fn ocioso() -> [u8; TAMANHO_DA_ENTRADA] {
    let mut r = [0u8; TAMANHO_DA_ENTRADA];
    r[1] = 0x14;
    for i in [6, 10] {
        r[i..i + 2].copy_from_slice(&horizontal(128).to_le_bytes());
        r[i + 2..i + 4].copy_from_slice(&vertical(128).to_le_bytes());
    }
    r
}

/// 0 à esquerda e 255 à direita viram -32768 e 32767.
fn horizontal(v: u8) -> i16 {
    (i32::from(v) * 257 - 32768) as i16
}

/// 0 em cima e 255 embaixo viram 32767 e -32768.
fn vertical(v: u8) -> i16 {
    (32767 - i32::from(v) * 257) as i16
}

/// Cima, baixo, esquerda e direita do direcional.
fn direcoes(d: Direcional) -> (bool, bool, bool, bool) {
    use Direcional as D;
    (
        matches!(d, D::Cima | D::CimaDireita | D::CimaEsquerda),
        matches!(d, D::Baixo | D::BaixoDireita | D::BaixoEsquerda),
        matches!(d, D::Esquerda | D::CimaEsquerda | D::BaixoEsquerda),
        matches!(d, D::Direita | D::CimaDireita | D::BaixoDireita),
    )
}

/// O que os dois lados dividem.
#[derive(Debug)]
struct Compartilhado {
    relatorio: [u8; TAMANHO_DA_ENTRADA],
    /// Sobe a cada relatório novo.
    versao: u64,
    /// Motor grande (esquerdo) e pequeno (direito), de 0 a 255.
    vibracao: (u8, u8),
    /// Último padrão da luz em anel que o Windows mandou.
    luz: u8,
    /// O Windows configurou o aparelho e a conexão segue aberta.
    conectado: bool,
}

fn travar(c: &Mutex<Compartilhado>) -> MutexGuard<'_, Compartilhado> {
    c.lock().unwrap_or_else(PoisonError::into_inner)
}

/// O lado do aplicativo: publica o estado do DualSense e lê a vibração.
#[derive(Debug, Clone)]
pub struct Painel(Arc<Mutex<Compartilhado>>);

impl Painel {
    /// Publica o estado do controle real. Só vira relatório novo se mudou
    /// algo que o Xbox mostra.
    pub fn publicar(&self, entrada: &Entrada) {
        let novo = relatorio(entrada);
        let mut c = travar(&self.0);
        if c.relatorio != novo {
            c.relatorio = novo;
            c.versao += 1;
        }
    }

    /// Solta tudo: analógicos no meio, nada apertado. Para quando o controle
    /// real cai, e o jogo não ficar com um botão preso.
    pub fn soltar(&self) {
        let mut c = travar(&self.0);
        if c.relatorio != ocioso() {
            c.relatorio = ocioso();
            c.versao += 1;
        }
    }

    /// A vibração que o jogo pediu: motor grande (esquerdo) e pequeno
    /// (direito), de 0 a 255.
    #[must_use]
    pub fn vibracao(&self) -> (u8, u8) {
        travar(&self.0).vibracao
    }

    /// O lugar na XInput (0 a 3) que o Windows deu ao controle, pela luz em
    /// anel. `None` antes de o Windows escolher.
    #[must_use]
    pub fn lugar(&self) -> Option<u8> {
        match travar(&self.0).luz {
            p @ 2..=5 => Some(p - 2),
            p @ 6..=9 => Some(p - 6),
            _ => None,
        }
    }

    /// O Windows está usando o controle virtual.
    #[must_use]
    pub fn conectado(&self) -> bool {
        travar(&self.0).conectado
    }
}

/// O lado do servidor USB/IP.
#[derive(Debug)]
pub struct Xbox360 {
    compartilhado: Arc<Mutex<Compartilhado>>,
    /// Versão do último relatório entregue.
    entregue: u64,
    usb: EstadoUsb,
}

impl Xbox360 {
    /// Um controle sem nada apertado, e o painel ligado a ele.
    #[must_use]
    pub fn novo() -> (Self, Painel) {
        let compartilhado = Arc::new(Mutex::new(Compartilhado {
            relatorio: ocioso(),
            versao: 1,
            vibracao: (0, 0),
            luz: 0,
            conectado: false,
        }));
        let painel = Painel(Arc::clone(&compartilhado));
        (
            Self {
                compartilhado,
                entregue: 0,
                usb: EstadoUsb::default(),
            },
            painel,
        )
    }

    /// Pedidos de fabricante do `xusb22`.
    fn fabricante(envio: &Envio, setup: Setup) -> Resposta {
        if setup.tipo == FABRICANTE_DE_ENTRADA && setup.pedido == 0x01 {
            let dados = match setup.valor {
                0x0000 => CAPACIDADE_DE_VIBRACAO.to_vec(),
                0x0100 => MASCARA_DA_ENTRADA.to_vec(),
                _ => vec![0; usize::from(setup.tamanho)],
            };
            return usb::com_limite(envio, dados, setup.tamanho);
        }
        // Outros pedidos de fabricante: zeros na entrada, aceitos na saída.
        usb::com_limite(envio, vec![0; usize::from(setup.tamanho)], setup.tamanho)
    }

    /// Vibração (`00 08 00 grande pequeno ...`) ou luz (`01 03 padrão`).
    fn saida(&self, dados: &[u8]) {
        let mut c = travar(&self.compartilhado);
        match dados {
            [0x00, 0x08, _, grande, pequeno, ..] => c.vibracao = (*grande, *pequeno),
            [0x01, 0x03, padrao, ..] => c.luz = *padrao,
            _ => {}
        }
    }

    /// O relatório novo, se houver.
    fn entrada(&mut self, envio: &Envio) -> Option<Resposta> {
        let c = travar(&self.compartilhado);
        if c.versao == self.entregue {
            return None;
        }
        self.entregue = c.versao;
        Some(Resposta::com_dados(envio, c.relatorio.to_vec()))
    }
}

impl AparelhoVirtual for Xbox360 {
    fn aparelho(&self) -> Aparelho {
        Aparelho {
            caminho: "/ps5-revenge/xbox360".to_owned(),
            busid: BUSID.to_owned(),
            barramento: 1,
            numero: 2,
            velocidade: Velocidade::Plena,
            fornecedor: FORNECEDOR,
            produto: PRODUTO,
            versao: 0x0114,
            classe: 0xFF,
            subclasse: 0xFF,
            protocolo: 0xFF,
            configuracao: 1,
            configuracoes: 1,
            interfaces: vec![Interface {
                classe: 0xFF,
                subclasse: 0x5D,
                protocolo: 0x01,
            }],
        }
    }

    fn envio(&mut self, envio: &Envio) -> Option<Resposta> {
        match (envio.endpoint, envio.direcao) {
            (0, _) => {
                let resposta = usb::responder_padrao(envio, &DESCRITORES, &mut self.usb)
                    .unwrap_or_else(|| Self::fabricante(envio, Setup::de(envio.setup)));
                if self.usb.configuracao != 0 {
                    travar(&self.compartilhado).conectado = true;
                }
                Some(resposta)
            }
            (ENDPOINT_DE_ENTRADA, Direcao::Entrada) => self.entrada(envio),
            (ENDPOINT_DE_SAIDA, Direcao::Saida) => {
                self.saida(&envio.dados);
                Some(Resposta::aceita(envio))
            }
            _ => Some(Resposta::recusada(envio)),
        }
    }

    fn pendente(&mut self, envio: &Envio) -> Option<Resposta> {
        self.entrada(envio)
    }

    fn desconectado(&mut self) {
        let mut c = travar(&self.compartilhado);
        c.conectado = false;
        c.vibracao = (0, 0);
        c.luz = 0;
        self.usb = EstadoUsb::default();
        // Na próxima conexão, o primeiro pedido recebe o estado atual.
        self.entregue = 0;
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::usb::testes::controle;
    use ds_nucleo::entrada::interpretar;

    /// Estado do controle pelo USB, montado à mão: analógicos no meio.
    fn entrada(ajustar: impl FnOnce(&mut [u8; 64])) -> Entrada {
        let mut r = [0u8; 64];
        r[0] = 0x01;
        r[1..5].copy_from_slice(&[128, 128, 128, 128]);
        r[8] = 0x08; // direcional neutro
        ajustar(&mut r);
        interpretar(&r).unwrap()
    }

    #[test]
    fn os_descritores_batem_com_os_tamanhos() {
        assert_eq!(APARELHO[0] as usize, APARELHO.len());
        let total = u16::from_le_bytes([CONFIGURACAO[2], CONFIGURACAO[3]]);
        assert_eq!(total as usize, CONFIGURACAO.len());
        // Cada descritor dentro da configuração começa pelo próprio tamanho.
        let mut i = 0;
        let mut tipos = Vec::new();
        while i < CONFIGURACAO.len() {
            tipos.push(CONFIGURACAO[i + 1]);
            i += CONFIGURACAO[i] as usize;
        }
        assert_eq!(i, CONFIGURACAO.len());
        assert_eq!(tipos, [0x02, 0x04, 0x21, 0x05, 0x05]);
    }

    #[test]
    fn ocioso_e_so_o_cabecalho_com_eixos_quase_no_meio() {
        let r = relatorio(&entrada(|_| {}));
        assert_eq!(r, ocioso());
        assert_eq!(r[..6], [0x00, 0x14, 0, 0, 0, 0]);
        assert_eq!(i16::from_le_bytes([r[6], r[7]]), 128);
        assert_eq!(i16::from_le_bytes([r[8], r[9]]), -129);
    }

    #[test]
    fn botoes_gatilhos_e_eixos_vao_aos_lugares_do_xbox() {
        let r = relatorio(&entrada(|r| {
            r[1] = 0; // esquerdo todo à esquerda
            r[2] = 0; // e todo para cima
            r[3] = 255; // direito todo à direita
            r[4] = 255; // e todo para baixo
            r[5] = 10;
            r[6] = 250;
            r[8] = 0x20 | 0x01; // xis; direcional cima-direita
            r[9] = 0x01 | 0x20; // L1, Options
            r[10] = 0x01; // PS
        }));
        let botoes = u16::from_le_bytes([r[2], r[3]]);
        assert_eq!(
            botoes,
            botao::A | botao::CIMA | botao::DIREITA | botao::LB | botao::START | botao::GUIA
        );
        assert_eq!((r[4], r[5]), (10, 250));
        let eixo = |i: usize| i16::from_le_bytes([r[i], r[i + 1]]);
        assert_eq!(
            (eixo(6), eixo(8), eixo(10), eixo(12)),
            (-32768, 32767, 32767, -32768)
        );
    }

    #[test]
    fn responde_os_pedidos_do_xusb22() {
        let (mut x, painel) = Xbox360::novo();
        let r = x
            .envio(&controle([0xC1, 0x01, 0x00, 0x01, 0, 0, 20, 0]))
            .unwrap();
        assert_eq!(r.dados, MASCARA_DA_ENTRADA);
        let r = x
            .envio(&controle([0xC1, 0x01, 0x00, 0x00, 0, 0, 8, 0]))
            .unwrap();
        assert_eq!(r.dados, CAPACIDADE_DE_VIBRACAO);
        let r = x
            .envio(&controle([0xC0, 0x01, 0x00, 0x00, 0, 0, 4, 0]))
            .unwrap();
        assert_eq!(r.dados, [0; 4]);
        assert!(!painel.conectado());
        let _ = x.envio(&controle([0x00, 0x09, 0x01, 0, 0, 0, 0, 0]));
        assert!(painel.conectado());
        let r = x
            .envio(&controle([0x80, 0x06, 0x00, 0x02, 0, 0, 0xFF, 0]))
            .unwrap();
        assert_eq!(r.dados, CONFIGURACAO);
    }

    fn interrupcao(direcao: Direcao, dados: Vec<u8>) -> Envio {
        Envio {
            endpoint: 1,
            direcao,
            tamanho: if direcao == Direcao::Saida {
                dados.len() as u32
            } else {
                32
            },
            dados,
            ..controle([0; 8])
        }
    }

    #[test]
    fn entrega_o_relatorio_so_quando_muda() {
        let (mut x, painel) = Xbox360::novo();
        let pedido = interrupcao(Direcao::Entrada, Vec::new());
        // O primeiro pedido leva o estado ocioso na hora.
        assert_eq!(x.envio(&pedido).unwrap().dados.len(), 20);
        assert!(x.envio(&pedido).is_none());
        painel.publicar(&entrada(|_| {}));
        // O mesmo estado ocioso não é novidade.
        assert!(x.pendente(&pedido).is_none());
        painel.publicar(&entrada(|r| r[10] = 1));
        let r = x.pendente(&pedido).unwrap();
        assert_eq!(u16::from_le_bytes([r.dados[2], r.dados[3]]), botao::GUIA);
        assert!(x.pendente(&pedido).is_none());
        // Numa conexão nova, o estado atual vai de novo.
        x.desconectado();
        assert!(x.envio(&pedido).is_some());
    }

    #[test]
    fn vibracao_e_luz_chegam_ao_painel() {
        let (mut x, painel) = Xbox360::novo();
        let r = x
            .envio(&interrupcao(
                Direcao::Saida,
                vec![0, 8, 0, 200, 50, 0, 0, 0],
            ))
            .unwrap();
        assert_eq!(r.tamanho_real, 8);
        assert_eq!(painel.vibracao(), (200, 50));
        assert_eq!(painel.lugar(), None);
        let _ = x.envio(&interrupcao(Direcao::Saida, vec![1, 3, 6]));
        assert_eq!(painel.lugar(), Some(0));
        let _ = x.envio(&interrupcao(Direcao::Saida, vec![1, 3, 5]));
        assert_eq!(painel.lugar(), Some(3));
        x.desconectado();
        assert_eq!(painel.vibracao(), (0, 0));
        assert_eq!(painel.lugar(), None);
    }
}
