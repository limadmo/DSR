//! DualSense de cabo virtual (054C:0CE6), para os jogos que já conhecem o
//! DualSense pelo USB.
//!
//! O controle real fala por Bluetooth com o aplicativo; o Windows vê este
//! aqui como se estivesse no cabo e monta os próprios drivers: o HID na
//! interface 3 e o áudio USB (UAC 1.0) nas interfaces 0 a 2 (issue 15).
//!
//! - **Entrada:** o relatório `0x31` do Bluetooth vira o `0x01` do USB, um
//!   byte mais para a esquerda, e vai pelo endpoint 0x84.
//! - **Saída:** o relatório `0x02` (48 bytes) que o jogo manda pelo endpoint
//!   0x03 ou por `SET_REPORT` vai, como veio, para o painel; quem traduz para
//!   o Bluetooth é o aplicativo.
//! - **Som:** 4 canais de 16 bits a 48 kHz pelo endpoint isócrono 0x01
//!   (alto-falante esquerdo e direito, atuador esquerdo e direito).
//! - **Microfone:** 2 canais de 16 bits a 48 kHz pelo endpoint isócrono 0x82.
//!
//! As transferências isócronas são completadas no ritmo real: cada pacote
//! ocupa uma janela de 1 ms num relógio absoluto ([`RelogioIso`]).
//!
//! Os bytes do descritor de aparelho, da configuração (227 bytes), do
//! relatório HID (273 bytes), as faixas de volume e as respostas aos pedidos
//! de classe vêm do DSZ (<https://github.com/MaximumFreak/dsz>,
//! `crates/dsz/src/virt/usbip/descriptors.rs`, `crates/dsz/src/virt/mod.rs`
//! e `crates/dsz/src/virt/mirror.rs`), licença MIT,
//! "Copyright (c) 2026 DSZ contributors".

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ds_usbip::operacao::{Aparelho, Interface, Velocidade};
use ds_usbip::servidor::AparelhoVirtual;
use ds_usbip::urb::{Direcao, Envio, PacoteIso, Resposta};

use crate::usb::{self, Descritores, EstadoUsb, Setup};

/// Fornecedor: Sony.
pub const FORNECEDOR: u16 = 0x054C;
/// Produto: DualSense.
pub const PRODUTO: u16 = 0x0CE6;
/// Identificador no servidor USB/IP.
pub const BUSID: &str = "1-1";

/// Interface de controle de áudio.
const INTERFACE_DE_CONTROLE_DE_AUDIO: u16 = 0;
/// Interface da saída de som (alt 1 abre).
const INTERFACE_DO_SOM: usize = 1;
/// Interface do microfone (alt 1 abre).
const INTERFACE_DO_MICROFONE: usize = 2;
/// Interface HID.
const INTERFACE_HID: u16 = 3;

/// Endpoint isócrono de saída do som (0x01).
const ENDPOINT_DO_SOM: u32 = 1;
/// Endpoint isócrono de entrada do microfone (0x82).
const ENDPOINT_DO_MICROFONE: u32 = 2;
/// Endpoint de interrupção de saída do HID (0x03).
const ENDPOINT_DE_SAIDA: u32 = 3;
/// Endpoint de interrupção de entrada do HID (0x84).
const ENDPOINT_DE_ENTRADA: u32 = 4;

/// Unidade de recurso do alto-falante (FU2).
const UNIDADE_DO_ALTO_FALANTE: u8 = 2;
/// Unidade de recurso do microfone (FU5).
const UNIDADE_DO_MICROFONE: u8 = 5;

/// Tamanho do relatório de entrada do USB (`0x01`), com o id.
pub const TAMANHO_DA_ENTRADA: usize = 64;
/// Tamanho do relatório de saída do USB (`0x02`), com o id.
pub const TAMANHO_DA_SAIDA: usize = 48;
/// Tamanho do relatório `0x31` do Bluetooth.
pub const TAMANHO_DO_BLUETOOTH: usize = 78;

/// Canais da saída de som.
pub const CANAIS_DO_SOM: usize = 4;
/// Canais do microfone.
pub const CANAIS_DO_MICROFONE: usize = 2;
/// Quadros de áudio em 1 ms a 48 kHz.
const QUADROS_POR_MS: usize = 48;
/// Bytes de um pacote do microfone: 48 quadros, 2 canais, 16 bits.
const PACOTE_DO_MICROFONE: usize = QUADROS_POR_MS * CANAIS_DO_MICROFONE * 2;

/// Maior fila de relatórios de saída à espera do aplicativo.
const MAIS_SAIDAS: usize = 64;
/// Maior fila de PCM, em quadros: 200 ms a 48 kHz.
const MAIS_QUADROS: usize = 9600;
/// Maior fila de janelas isócronas de um endpoint. O Windows mantém duas ou
/// três em andamento; o limite só segura as que foram canceladas.
const MAIS_JANELAS: usize = 64;

/// Uma janela isócrona: um pacote por milissegundo (alta velocidade com
/// `bInterval` 4).
const MS: Duration = Duration::from_millis(1);
/// Quanto tempo a fila isócrona pode ficar vazia e o tempo ainda ser
/// recuperado. O Windows segura só 10 a 20 ms de som; um atraso curto não
/// pode custar som perdido. Mais que isso, o fluxo tinha parado.
const RECUPERA_ATE: Duration = Duration::from_millis(250);

#[rustfmt::skip]
const APARELHO: [u8; 18] = [
    0x12, 0x01, 0x00, 0x02, // USB 2.0
    0x00, 0x00, 0x00, 0x40, // classe por interface; endpoint 0 de 64 bytes
    0x4C, 0x05, 0xE6, 0x0C, // 054C:0CE6
    0x00, 0x01,             // versão 1.00
    0x01, 0x02, 0x03,       // textos: fabricante, produto, série
    0x01,                   // uma configuração
];

/// O descritor de classe HID (0x21) da interface 3: HID 1.11, um relatório
/// de 273 bytes.
const DESCRITOR_HID: [u8; 9] = [0x09, 0x21, 0x11, 0x01, 0x00, 0x01, 0x22, 0x11, 0x01];

/// A configuração de um DualSense de verdade (227 bytes). Os `bInterval` do
/// HID são 4 como no DSZ; o controle real usa 6. Em alta velocidade, 4 é
/// 1 ms.
#[rustfmt::skip]
const CONFIGURACAO: [u8; 227] = [
    0x09, 0x02, 0xE3, 0x00, 0x04, 0x01, 0x00, 0xC0, 0xFA,
    // Interface 0: controle de áudio.
    0x09, 0x04, 0x00, 0x00, 0x00, 0x01, 0x01, 0x00, 0x00,
    // Cabeçalho UAC 1.0, interfaces de fluxo 1 e 2.
    0x0A, 0x24, 0x01, 0x00, 0x01, 0x49, 0x00, 0x02, 0x01, 0x02,
    // IT1: fluxo USB, 4 canais (0x0033).
    0x0C, 0x24, 0x02, 0x01, 0x01, 0x01, 0x06, 0x04, 0x33, 0x00, 0x00, 0x00,
    // FU2: mudo e volume no canal mestre.
    0x0C, 0x24, 0x06, 0x02, 0x01, 0x01, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00,
    // OT3: alto-falante.
    0x09, 0x24, 0x03, 0x03, 0x01, 0x03, 0x04, 0x02, 0x00,
    // IT4: microfone do fone, 2 canais.
    0x0C, 0x24, 0x02, 0x04, 0x02, 0x04, 0x03, 0x02, 0x03, 0x00, 0x00, 0x00,
    // FU5: mudo e volume no canal mestre.
    0x09, 0x24, 0x06, 0x05, 0x04, 0x01, 0x03, 0x00, 0x00,
    // OT6: fluxo USB.
    0x09, 0x24, 0x03, 0x06, 0x01, 0x01, 0x01, 0x05, 0x00,
    // Interface 1: saída de som; alt 0 parada, alt 1 tocando.
    0x09, 0x04, 0x01, 0x00, 0x00, 0x01, 0x02, 0x00, 0x00,
    0x09, 0x04, 0x01, 0x01, 0x01, 0x01, 0x02, 0x00, 0x00,
    0x07, 0x24, 0x01, 0x01, 0x01, 0x01, 0x00,
    // 4 canais, 16 bits, 48 kHz.
    0x0B, 0x24, 0x02, 0x01, 0x04, 0x02, 0x10, 0x01, 0x80, 0xBB, 0x00,
    // 0x01: isócrono adaptativo, 392 bytes, bInterval 4.
    0x09, 0x05, 0x01, 0x09, 0x88, 0x01, 0x04, 0x00, 0x00,
    0x07, 0x25, 0x01, 0x00, 0x00, 0x00, 0x00,
    // Interface 2: microfone.
    0x09, 0x04, 0x02, 0x00, 0x00, 0x01, 0x02, 0x00, 0x00,
    0x09, 0x04, 0x02, 0x01, 0x01, 0x01, 0x02, 0x00, 0x00,
    0x07, 0x24, 0x01, 0x06, 0x01, 0x01, 0x00,
    // 2 canais, 16 bits, 48 kHz.
    0x0B, 0x24, 0x02, 0x01, 0x02, 0x02, 0x10, 0x01, 0x80, 0xBB, 0x00,
    // 0x82: isócrono assíncrono, 196 bytes, bInterval 4.
    0x09, 0x05, 0x82, 0x05, 0xC4, 0x00, 0x04, 0x00, 0x00,
    0x07, 0x25, 0x01, 0x00, 0x00, 0x00, 0x00,
    // Interface 3: HID, dois endpoints.
    0x09, 0x04, 0x03, 0x00, 0x02, 0x03, 0x00, 0x00, 0x00,
    0x09, 0x21, 0x11, 0x01, 0x00, 0x01, 0x22, 0x11, 0x01,
    // 0x84: interrupção de entrada, 64 bytes.
    0x07, 0x05, 0x84, 0x03, 0x40, 0x00, 0x04,
    // 0x03: interrupção de saída, 64 bytes.
    0x07, 0x05, 0x03, 0x03, 0x40, 0x00, 0x04,
];

/// O descritor de relatório HID do DualSense (273 bytes): entrada 0x01,
/// saída 0x02 e os relatórios de recurso.
#[rustfmt::skip]
const RELATORIO_HID: [u8; 273] = [
    0x05, 0x01, 0x09, 0x05, 0xA1, 0x01, 0x85, 0x01, 0x09, 0x30, 0x09, 0x31, 0x09, 0x32, 0x09, 0x35,
    0x09, 0x33, 0x09, 0x34, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x06, 0x81, 0x02, 0x06,
    0x00, 0xFF, 0x09, 0x20, 0x95, 0x01, 0x81, 0x02, 0x05, 0x01, 0x09, 0x39, 0x15, 0x00, 0x25, 0x07,
    0x35, 0x00, 0x46, 0x3B, 0x01, 0x65, 0x14, 0x75, 0x04, 0x95, 0x01, 0x81, 0x42, 0x65, 0x00, 0x05,
    0x09, 0x19, 0x01, 0x29, 0x0F, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x0F, 0x81, 0x02, 0x06,
    0x00, 0xFF, 0x09, 0x21, 0x95, 0x0D, 0x81, 0x02, 0x06, 0x00, 0xFF, 0x09, 0x22, 0x15, 0x00, 0x26,
    0xFF, 0x00, 0x75, 0x08, 0x95, 0x34, 0x81, 0x02, 0x85, 0x02, 0x09, 0x23, 0x95, 0x2F, 0x91, 0x02,
    0x85, 0x05, 0x09, 0x33, 0x95, 0x28, 0xB1, 0x02, 0x85, 0x08, 0x09, 0x34, 0x95, 0x2F, 0xB1, 0x02,
    0x85, 0x09, 0x09, 0x24, 0x95, 0x13, 0xB1, 0x02, 0x85, 0x0A, 0x09, 0x25, 0x95, 0x1A, 0xB1, 0x02,
    0x85, 0x20, 0x09, 0x26, 0x95, 0x3F, 0xB1, 0x02, 0x85, 0x21, 0x09, 0x27, 0x95, 0x04, 0xB1, 0x02,
    0x85, 0x22, 0x09, 0x40, 0x95, 0x3F, 0xB1, 0x02, 0x85, 0x80, 0x09, 0x28, 0x95, 0x3F, 0xB1, 0x02,
    0x85, 0x81, 0x09, 0x29, 0x95, 0x3F, 0xB1, 0x02, 0x85, 0x82, 0x09, 0x2A, 0x95, 0x09, 0xB1, 0x02,
    0x85, 0x83, 0x09, 0x2B, 0x95, 0x3F, 0xB1, 0x02, 0x85, 0x84, 0x09, 0x2C, 0x95, 0x3F, 0xB1, 0x02,
    0x85, 0x85, 0x09, 0x2D, 0x95, 0x02, 0xB1, 0x02, 0x85, 0xA0, 0x09, 0x2E, 0x95, 0x01, 0xB1, 0x02,
    0x85, 0xE0, 0x09, 0x2F, 0x95, 0x3F, 0xB1, 0x02, 0x85, 0xF0, 0x09, 0x30, 0x95, 0x3F, 0xB1, 0x02,
    0x85, 0xF1, 0x09, 0x31, 0x95, 0x3F, 0xB1, 0x02, 0x85, 0xF2, 0x09, 0x32, 0x95, 0x0F, 0xB1, 0x02,
    0x85, 0xF4, 0x09, 0x35, 0x95, 0x3F, 0xB1, 0x02, 0x85, 0xF5, 0x09, 0x36, 0x95, 0x03, 0xB1, 0x02,
    0xC0,
];

const DESCRITORES: Descritores = Descritores {
    aparelho: &APARELHO,
    configuracao: &CONFIGURACAO,
    textos: &[
        "Sony Interactive Entertainment",
        "Wireless Controller",
        ds_nucleo::NUMERO_DE_SERIE_DO_VIRTUAL,
    ],
    relatorios_hid: &[(INTERFACE_HID, &RELATORIO_HID)],
};

/// Pedidos de classe HID (`bRequest`).
mod hid {
    pub const GET_REPORT: u8 = 0x01;
    pub const GET_IDLE: u8 = 0x02;
    pub const GET_PROTOCOL: u8 = 0x03;
    pub const SET_REPORT: u8 = 0x09;
    pub const SET_IDLE: u8 = 0x0A;
    pub const SET_PROTOCOL: u8 = 0x0B;
    /// Tipos de relatório, no byte alto de `wValue`.
    pub const ENTRADA: u8 = 1;
    pub const SAIDA: u8 = 2;
    pub const RECURSO: u8 = 3;
}

/// Pedidos de classe de áudio UAC 1.0 (`bRequest`).
mod uac {
    pub const SET_CUR: u8 = 0x01;
    pub const GET_CUR: u8 = 0x81;
    pub const GET_MIN: u8 = 0x82;
    pub const GET_MAX: u8 = 0x83;
    pub const GET_RES: u8 = 0x84;
    /// Seletores de controle da unidade de recurso, no byte alto de `wValue`.
    pub const MUDO: u8 = 1;
    pub const VOLUME: u8 = 2;
}

/// Faixa de volume de uma unidade de recurso, em dB×256: mínimo, máximo e
/// resolução.
#[derive(Debug, Clone, Copy)]
struct Faixa {
    minimo: i16,
    maximo: i16,
    resolucao: i16,
}

/// FU2, alto-falante: −100 a 0 dB, de 1 em 1 dB.
const FAIXA_DO_ALTO_FALANTE: Faixa = Faixa {
    minimo: -100 * 256,
    maximo: 0,
    resolucao: 256,
};
/// FU5, microfone: 0 a 48 dB, resolução 0x7A.
const FAIXA_DO_MICROFONE: Faixa = Faixa {
    minimo: 0,
    maximo: 48 * 256,
    resolucao: 0x7A,
};

/// Taxa de amostragem de 48 kHz, em 3 bytes little-endian.
const TAXA: [u8; 3] = [0x80, 0xBB, 0x00];

/// Menor "update version" do firmware (bytes 44..46 do `0x20`): 2.24. Abaixo
/// dela o SDL reduz a vibração do DualSense à metade.
const VERSAO_MINIMA: u16 = 0x0224;
/// "Update version" do espelho neutro: a do firmware atual de um DualSense
/// comum (6.30). Com uma versão antiga, o Steam oferece atualizar o
/// firmware do controle virtual.
const VERSAO_NEUTRA: u16 = 0x0630;
/// Data de compilação do firmware 6.30, como o controle a escreve.
const DATA_NEUTRA: &[u8; 11] = b"Jul  4 2025";
/// Endereço Bluetooth do espelho neutro, na ordem de transmissão:
/// administrado localmente (0x02), que nenhum controle de verdade tem, e
/// "PS5R" nos bytes baixos.
const ENDERECO_NEUTRO: [u8; 6] = [0x02, 0x00, b'P', b'S', b'5', b'R'];

/// Os relatórios de recurso do controle real que o virtual repete, com o
/// id no byte 0: assim os jogos veem a calibração, o endereço e o firmware
/// do controle que de fato está na mão (formatos do `hid-playstation` do
/// Linux).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Espelho {
    /// Calibração dos sensores (`0x05`).
    pub calibracao: [u8; 41],
    /// Pareamento (`0x09`): endereço nos bytes 1..7, o menos significativo
    /// primeiro.
    pub pareamento: [u8; 20],
    /// Firmware (`0x20`).
    pub firmware: [u8; 64],
}

impl Espelho {
    /// Valores para antes de algum controle se conectar:
    ///
    /// - calibração sem desvio do giroscópio, ±8192 nas faixas do
    ///   giroscópio e do acelerômetro e velocidade 540;
    /// - pareamento com o endereço [`ENDERECO_NEUTRO`];
    /// - firmware só com a data e a "update version" do firmware 6.30.
    #[must_use]
    pub fn neutro() -> Self {
        const CALIBRACAO: [i16; 17] = [
            0, 0, 0, 8192, -8192, 8192, -8192, 8192, -8192, 540, 540, 8192, -8192, 8192, -8192,
            8192, -8192,
        ];
        let mut calibracao = [0u8; 41];
        calibracao[0] = 0x05;
        for (i, v) in CALIBRACAO.iter().enumerate() {
            calibracao[1 + 2 * i..3 + 2 * i].copy_from_slice(&v.to_le_bytes());
        }
        let mut pareamento = [0u8; 20];
        pareamento[0] = 0x09;
        for (i, b) in ENDERECO_NEUTRO.iter().rev().enumerate() {
            pareamento[1 + i] = *b;
        }
        let mut firmware = [0u8; 64];
        firmware[0] = 0x20;
        firmware[1..12].copy_from_slice(DATA_NEUTRA);
        firmware[44..46].copy_from_slice(&VERSAO_NEUTRA.to_le_bytes());
        Self {
            calibracao,
            pareamento,
            firmware,
        }
    }

    /// Sobe a "update version" para pelo menos 2.24 e acerta os ids.
    fn ajustado(mut self) -> Self {
        self.calibracao[0] = 0x05;
        self.pareamento[0] = 0x09;
        self.firmware[0] = 0x20;
        let versao = u16::from_le_bytes([self.firmware[44], self.firmware[45]]);
        if versao < VERSAO_MINIMA {
            self.firmware[44..46].copy_from_slice(&VERSAO_MINIMA.to_le_bytes());
        }
        self
    }

    /// Resposta a `GET_REPORT` de recurso; `None` recusa.
    fn recurso(&self, id: u8) -> Option<Vec<u8>> {
        match id {
            0x05 => Some(self.calibracao.to_vec()),
            0x09 => Some(self.pareamento.to_vec()),
            0x20 => Some(self.firmware.to_vec()),
            _ => None,
        }
    }
}

/// Nada apertado, analógicos no meio, direcional solto e nenhum dedo no
/// painel de toque (bit 7 dos bytes de contato).
fn ocioso() -> [u8; TAMANHO_DA_ENTRADA] {
    let mut r = [0u8; TAMANHO_DA_ENTRADA];
    r[0] = 0x01;
    r[1..5].copy_from_slice(&[0x80; 4]);
    r[8] = 0x08;
    r[33] = 0x80;
    r[37] = 0x80;
    r
}

/// Quadro inicial das respostas isócronas: milissegundos desde a criação
/// do controle. O usbip-win2 não usa esse número hoje (há uma lacuna
/// conhecida na issue 200 dele); se passar a usar, é aqui que se troca.
fn quadro_inicial(inicio: Instant, criacao: Instant) -> i32 {
    let ms = inicio.saturating_duration_since(criacao).as_millis();
    // Dá a volta como um contador de quadros.
    (ms % (1 << 31)) as i32
}

/// Fila limitada: ao passar de `limite`, descarta os mais velhos.
fn por_na_fila<T>(fila: &mut VecDeque<T>, itens: impl IntoIterator<Item = T>, limite: usize) {
    fila.extend(itens);
    let sobra = fila.len().saturating_sub(limite);
    fila.drain(..sobra);
}

/// Mudo e volume de uma unidade de recurso.
#[derive(Debug, Clone, Copy)]
struct Unidade {
    mudo: bool,
    volume: i16,
}

/// O que os dois lados dividem.
#[derive(Debug)]
struct Compartilhado {
    relatorio: [u8; TAMANHO_DA_ENTRADA],
    /// Sobe a cada relatório novo.
    versao: u64,
    espelho: Espelho,
    saidas: VecDeque<[u8; TAMANHO_DA_SAIDA]>,
    som: VecDeque<[i16; CANAIS_DO_SOM]>,
    microfone: VecDeque<[i16; CANAIS_DO_MICROFONE]>,
    alto_falante: Unidade,
    unidade_do_microfone: Unidade,
    /// O Windows configurou o aparelho e a conexão segue aberta.
    conectado: bool,
    som_aberto: bool,
    microfone_aberto: bool,
}

fn travar(c: &Mutex<Compartilhado>) -> MutexGuard<'_, Compartilhado> {
    c.lock().unwrap_or_else(PoisonError::into_inner)
}

/// O lado do aplicativo: publica o estado do controle real e lê o que o
/// jogo mandou.
#[derive(Debug, Clone)]
pub struct Painel(Arc<Mutex<Compartilhado>>);

impl Painel {
    /// Publica um relatório `0x31` do Bluetooth, cru (78 bytes). Os bytes
    /// 2..65 viram os bytes 1..64 do relatório `0x01` do USB. Qualquer
    /// outro relatório é ignorado.
    pub fn publicar_bluetooth(&self, relatorio: &[u8]) {
        if relatorio.len() != TAMANHO_DO_BLUETOOTH || relatorio[0] != 0x31 {
            return;
        }
        let mut c = travar(&self.0);
        c.relatorio[0] = 0x01;
        c.relatorio[1..].copy_from_slice(&relatorio[2..TAMANHO_DA_ENTRADA + 1]);
        c.versao += 1;
    }

    /// Solta tudo: volta ao estado parado (analógicos no meio, nada
    /// apertado, nenhum dedo no touchpad). Para quando o controle real cai, e
    /// o jogo não ficar com um botão preso.
    pub fn soltar(&self) {
        let mut c = travar(&self.0);
        c.relatorio = ocioso();
        c.versao += 1;
    }

    /// Troca os relatórios de recurso repetidos, normalmente pelos do
    /// controle que acabou de se conectar. A "update version" do firmware
    /// sobe para pelo menos 2.24.
    pub fn trocar_espelho(&self, espelho: Espelho) {
        travar(&self.0).espelho = espelho.ajustado();
    }

    /// Tira os relatórios `0x02` que o jogo mandou, na ordem de chegada.
    #[must_use]
    pub fn tirar_saidas(&self) -> Vec<[u8; TAMANHO_DA_SAIDA]> {
        travar(&self.0).saidas.drain(..).collect()
    }

    /// Tira todo o som recebido do jogo: quadros de 4 canais (alto-falante
    /// esquerdo e direito, atuador esquerdo e direito), a 48 kHz. A fila
    /// guarda até 200 ms; o mais velho é descartado.
    pub fn tirar_som(&self, destino: &mut Vec<[i16; CANAIS_DO_SOM]>) {
        destino.extend(travar(&self.0).som.drain(..));
    }

    /// Põe som do microfone (48 kHz, estéreo) para o Windows ler. A fila
    /// guarda até 200 ms; o mais velho é descartado.
    pub fn por_microfone(&self, amostras: &[[i16; CANAIS_DO_MICROFONE]]) {
        let mut c = travar(&self.0);
        por_na_fila(&mut c.microfone, amostras.iter().copied(), MAIS_QUADROS);
    }

    /// O Windows configurou o controle e a conexão segue aberta.
    #[must_use]
    pub fn conectado(&self) -> bool {
        travar(&self.0).conectado
    }

    /// O Windows abriu a saída de som (alt 1 na interface 1).
    #[must_use]
    pub fn som_aberto(&self) -> bool {
        travar(&self.0).som_aberto
    }

    /// O Windows abriu o microfone (alt 1 na interface 2).
    #[must_use]
    pub fn microfone_aberto(&self) -> bool {
        travar(&self.0).microfone_aberto
    }

    /// Mudo e volume do alto-falante (FU2), em dB×256 (0 é o máximo).
    #[must_use]
    pub fn volume_do_som(&self) -> (bool, i16) {
        let u = travar(&self.0).alto_falante;
        (u.mudo, u.volume)
    }
}

/// Como uma transferência isócrona encontrou o relógio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chegada {
    /// Logo depois da anterior: a janela começa onde a última termina.
    NaHora,
    /// A fila ficou vazia por menos de [`RECUPERA_ATE`]: a janela começa
    /// onde a última terminou, no passado, e completa logo.
    Recuperada,
    /// A fila ficou vazia por mais tempo: o relógio recomeça de agora.
    Reancorada,
}

/// Uma transferência isócrona e o tempo dela.
#[derive(Debug, Clone, Copy)]
struct Janela {
    sequencia: u32,
    inicio: Instant,
    fim: Instant,
}

/// Relógio isócrono de um endpoint: reserva janelas de 1 ms por pacote, de
/// ponta a ponta num relógio absoluto. Recebe a hora como parâmetro, para
/// os testes não dormirem.
#[derive(Debug, Default)]
struct RelogioIso {
    janelas: VecDeque<Janela>,
    /// Onde termina a última janela reservada.
    cursor: Option<Instant>,
}

impl RelogioIso {
    /// Reserva a próxima janela para `pacotes` pacotes de 1 ms.
    fn admitir(&mut self, sequencia: u32, pacotes: usize, agora: Instant) -> Chegada {
        let (inicio, chegada) = match self.cursor {
            Some(c) if c + MS >= agora => (c, Chegada::NaHora),
            Some(c) if c + RECUPERA_ATE >= agora => (c, Chegada::Recuperada),
            Some(_) => (agora, Chegada::Reancorada),
            None => (agora, Chegada::NaHora),
        };
        let duracao = MS * u32::try_from(pacotes.max(1)).unwrap_or(u32::MAX);
        let fim = inicio + duracao;
        self.cursor = Some(fim);
        por_na_fila(
            &mut self.janelas,
            [Janela {
                sequencia,
                inicio,
                fim,
            }],
            MAIS_JANELAS,
        );
        chegada
    }

    /// Se a janela de `sequencia` já terminou, tira-a e devolve o início
    /// dela. As janelas mais velhas que ainda estiverem na fila foram
    /// canceladas (o servidor oferece as pendentes na ordem) e saem junto.
    /// Uma transferência sem janela (o relógio foi zerado) completa já.
    fn vencida(&mut self, sequencia: u32, agora: Instant) -> Option<Instant> {
        let Some(i) = self.janelas.iter().position(|j| j.sequencia == sequencia) else {
            return Some(agora);
        };
        let janela = self.janelas[i];
        if janela.fim > agora {
            return None;
        }
        self.janelas.drain(..=i);
        Some(janela.inicio)
    }

    /// Esquece tudo: o próximo envio começa de agora.
    fn zerar(&mut self) {
        self.janelas.clear();
        self.cursor = None;
    }
}

/// O lado do servidor USB/IP.
#[derive(Debug)]
pub struct DualSense {
    compartilhado: Arc<Mutex<Compartilhado>>,
    /// Versão do último relatório entregue.
    entregue: u64,
    usb: EstadoUsb,
    /// Taxa ociosa do HID (`SET_IDLE`), guardada só para devolver.
    ocioso: u8,
    som: RelogioIso,
    microfone: RelogioIso,
    /// Origem do quadro inicial das isócronas.
    criacao: Instant,
}

impl DualSense {
    /// Um controle parado, com os relatórios de recurso de `espelho`, e o
    /// painel ligado a ele.
    #[must_use]
    pub fn novo(espelho: Espelho) -> (Self, Painel) {
        let compartilhado = Arc::new(Mutex::new(Compartilhado {
            relatorio: ocioso(),
            versao: 1,
            espelho: espelho.ajustado(),
            saidas: VecDeque::new(),
            som: VecDeque::new(),
            microfone: VecDeque::new(),
            alto_falante: Unidade {
                mudo: false,
                volume: FAIXA_DO_ALTO_FALANTE.maximo,
            },
            unidade_do_microfone: Unidade {
                mudo: false,
                volume: FAIXA_DO_MICROFONE.minimo,
            },
            conectado: false,
            som_aberto: false,
            microfone_aberto: false,
        }));
        let painel = Painel(Arc::clone(&compartilhado));
        (
            Self {
                compartilhado,
                entregue: 0,
                usb: EstadoUsb::default(),
                ocioso: 0,
                som: RelogioIso::default(),
                microfone: RelogioIso::default(),
                criacao: Instant::now(),
            },
            painel,
        )
    }

    fn travar(&self) -> MutexGuard<'_, Compartilhado> {
        travar(&self.compartilhado)
    }

    /// Um relatório de saída do jogo, pelo endpoint 0x03 ou por
    /// `SET_REPORT`. Só os `0x02`; curtos são completados com zeros.
    fn saida(&self, dados: &[u8]) {
        if dados.first() != Some(&0x02) {
            return;
        }
        let mut r = [0u8; TAMANHO_DA_SAIDA];
        let n = dados.len().min(TAMANHO_DA_SAIDA);
        r[..n].copy_from_slice(&dados[..n]);
        por_na_fila(&mut self.travar().saidas, [r], MAIS_SAIDAS);
    }

    /// O relatório de entrada novo, se houver.
    fn entrada(&mut self, envio: &Envio) -> Option<Resposta> {
        let c = self.travar();
        if c.versao == self.entregue {
            return None;
        }
        let (versao, relatorio) = (c.versao, c.relatorio);
        drop(c);
        self.entregue = versao;
        Some(Resposta::com_dados(envio, relatorio.to_vec()))
    }

    /// Pedidos do endpoint 0.
    fn controle(&mut self, envio: &Envio) -> Resposta {
        let setup = Setup::de(envio.setup);
        let destinatario = setup.tipo & 0x1F;
        let [_, tipo_do_descritor] = setup.valor.to_le_bytes();
        // O descritor de classe HID é um GET_DESCRIPTOR padrão dirigido à
        // interface, que o `usb` não conhece.
        if setup.padrao()
            && setup.pedido == 0x06
            && destinatario == 1
            && tipo_do_descritor == 0x21
            && setup.indice == INTERFACE_HID
        {
            return usb::com_limite(envio, DESCRITOR_HID.to_vec(), setup.tamanho);
        }
        let antes = self.usb.alternativas;
        if let Some(r) = usb::responder_padrao(envio, &DESCRITORES, &mut self.usb) {
            self.depois_do_padrao(antes);
            return r;
        }
        // Daqui em diante, só pedidos de classe.
        if setup.tipo & 0x60 != 0x20 {
            return Resposta::recusada(envio);
        }
        let [interface, entidade] = setup.indice.to_le_bytes();
        let resposta = match destinatario {
            1 if u16::from(interface) == INTERFACE_HID => self.pedido_hid(envio, setup),
            1 if u16::from(interface) == INTERFACE_DE_CONTROLE_DE_AUDIO => {
                self.pedido_de_unidade(envio, setup, entidade)
            }
            // Taxa de amostragem de um endpoint: fixa em 48 kHz.
            2 => match setup.pedido {
                uac::SET_CUR => Some(Resposta::aceita(envio)),
                uac::GET_CUR..=uac::GET_RES => {
                    Some(usb::com_limite(envio, TAXA.to_vec(), setup.tamanho))
                }
                _ => None,
            },
            _ => None,
        };
        resposta.unwrap_or_else(|| Resposta::recusada(envio))
    }

    /// Acompanha a configuração e as alternativas depois de um pedido
    /// padrão. Trocar a alternativa de uma interface de áudio zera o
    /// relógio do endpoint dela e esvazia a fila de PCM.
    fn depois_do_padrao(&mut self, antes: [u8; 8]) {
        let depois = self.usb.alternativas;
        let mut c = travar(&self.compartilhado);
        c.conectado = self.usb.configuracao != 0;
        if antes[INTERFACE_DO_SOM] != depois[INTERFACE_DO_SOM] {
            self.som.zerar();
            c.som.clear();
        }
        if antes[INTERFACE_DO_MICROFONE] != depois[INTERFACE_DO_MICROFONE] {
            self.microfone.zerar();
            c.microfone.clear();
        }
        c.som_aberto = depois[INTERFACE_DO_SOM] == 1;
        c.microfone_aberto = depois[INTERFACE_DO_MICROFONE] == 1;
    }

    /// Pedidos de classe HID à interface 3.
    fn pedido_hid(&mut self, envio: &Envio, setup: Setup) -> Option<Resposta> {
        let [id, tipo] = setup.valor.to_le_bytes();
        match (setup.pedido, tipo) {
            (hid::GET_REPORT, hid::ENTRADA) => {
                let relatorio = self.travar().relatorio;
                Some(usb::com_limite(envio, relatorio.to_vec(), setup.tamanho))
            }
            (hid::GET_REPORT, hid::RECURSO) => {
                let dados = self.travar().espelho.recurso(id)?;
                Some(usb::com_limite(envio, dados, setup.tamanho))
            }
            (hid::SET_REPORT, hid::SAIDA) => {
                self.saida(&envio.dados);
                Some(Resposta::aceita(envio))
            }
            (hid::SET_REPORT, hid::RECURSO) | (hid::SET_PROTOCOL, _) => {
                Some(Resposta::aceita(envio))
            }
            (hid::GET_IDLE, _) => Some(usb::com_limite(envio, vec![self.ocioso], setup.tamanho)),
            (hid::SET_IDLE, _) => {
                self.ocioso = setup.valor.to_be_bytes()[0];
                Some(Resposta::aceita(envio))
            }
            // Sempre o protocolo de relatório.
            (hid::GET_PROTOCOL, _) => Some(usb::com_limite(envio, vec![1], setup.tamanho)),
            _ => None,
        }
    }

    /// Mudo e volume das unidades de recurso FU2 e FU5.
    fn pedido_de_unidade(&self, envio: &Envio, setup: Setup, unidade: u8) -> Option<Resposta> {
        let faixa = match unidade {
            UNIDADE_DO_ALTO_FALANTE => FAIXA_DO_ALTO_FALANTE,
            UNIDADE_DO_MICROFONE => FAIXA_DO_MICROFONE,
            _ => return None,
        };
        let mut c = self.travar();
        let u = if unidade == UNIDADE_DO_ALTO_FALANTE {
            &mut c.alto_falante
        } else {
            &mut c.unidade_do_microfone
        };
        let seletor = setup.valor.to_be_bytes()[0];
        let dados = match (seletor, setup.pedido) {
            (uac::MUDO, uac::SET_CUR) => {
                u.mudo = envio.dados.first().is_some_and(|b| *b != 0);
                return Some(Resposta::aceita(envio));
            }
            (uac::MUDO, uac::GET_CUR) => vec![u8::from(u.mudo)],
            (uac::VOLUME, uac::SET_CUR) => {
                if let [a, b, ..] = envio.dados[..] {
                    u.volume = i16::from_le_bytes([a, b]).clamp(faixa.minimo, faixa.maximo);
                }
                return Some(Resposta::aceita(envio));
            }
            (uac::VOLUME, uac::GET_CUR) => u.volume.to_le_bytes().to_vec(),
            (uac::VOLUME, uac::GET_MIN) => faixa.minimo.to_le_bytes().to_vec(),
            (uac::VOLUME, uac::GET_MAX) => faixa.maximo.to_le_bytes().to_vec(),
            (uac::VOLUME, uac::GET_RES) => faixa.resolucao.to_le_bytes().to_vec(),
            _ => return None,
        };
        Some(usb::com_limite(envio, dados, setup.tamanho))
    }

    /// Som do jogo: tira o PCM de cada pacote e reserva a janela.
    fn som_chegou(&mut self, envio: &Envio, pacotes: &[PacoteIso], agora: Instant) {
        let mut quadros = Vec::with_capacity(pacotes.len() * QUADROS_POR_MS);
        for p in pacotes {
            let inicio = p.deslocamento as usize;
            let fim = inicio
                .saturating_add(p.tamanho as usize)
                .min(envio.dados.len());
            let Some(bytes) = envio.dados.get(inicio..fim) else {
                continue;
            };
            let (inteiros, _) = bytes.as_chunks::<{ CANAIS_DO_SOM * 2 }>();
            quadros.extend(inteiros.iter().map(|q| {
                let a = |i: usize| i16::from_le_bytes([q[2 * i], q[2 * i + 1]]);
                [a(0), a(1), a(2), a(3)]
            }));
        }
        por_na_fila(&mut self.travar().som, quadros, MAIS_QUADROS);
        self.som.admitir(envio.sequencia, pacotes.len(), agora);
    }

    /// Completa a transferência de som se a janela dela terminou.
    fn completar_som(
        &mut self,
        envio: &Envio,
        pacotes: &[PacoteIso],
        agora: Instant,
    ) -> Option<Resposta> {
        let inicio = self.som.vencida(envio.sequencia, agora)?;
        let pacotes: Vec<PacoteIso> = pacotes
            .iter()
            .map(|p| PacoteIso {
                tamanho_real: p.tamanho,
                situacao: 0,
                ..*p
            })
            .collect();
        let total = pacotes.iter().map(|p| p.tamanho).sum();
        Some(Resposta {
            tamanho_real: total,
            quadro_inicial: quadro_inicial(inicio, self.criacao),
            pacotes: Some(pacotes),
            ..Resposta::aceita(envio)
        })
    }

    /// Completa a transferência do microfone se a janela dela terminou: até
    /// 48 quadros por pacote, do que o painel deu; silêncio no que faltar
    /// ou com o microfone no mudo.
    fn completar_microfone(
        &mut self,
        envio: &Envio,
        pacotes: &[PacoteIso],
        agora: Instant,
    ) -> Option<Resposta> {
        let inicio = self.microfone.vencida(envio.sequencia, agora)?;
        let mut c = self.travar();
        let mudo = c.unidade_do_microfone.mudo;
        let mut dados = Vec::with_capacity(pacotes.len() * PACOTE_DO_MICROFONE);
        let mut respostas = Vec::with_capacity(pacotes.len());
        for p in pacotes {
            let quadros = (p.tamanho as usize).min(PACOTE_DO_MICROFONE) / (CANAIS_DO_MICROFONE * 2);
            for _ in 0..quadros {
                let quadro = c.microfone.pop_front().unwrap_or_default();
                let quadro = if mudo {
                    [0; CANAIS_DO_MICROFONE]
                } else {
                    quadro
                };
                for canal in quadro {
                    dados.extend_from_slice(&canal.to_le_bytes());
                }
            }
            respostas.push(PacoteIso {
                tamanho_real: u32::try_from(quadros * CANAIS_DO_MICROFONE * 2).unwrap_or(0),
                situacao: 0,
                ..*p
            });
        }
        drop(c);
        Some(Resposta {
            quadro_inicial: quadro_inicial(inicio, self.criacao),
            pacotes: Some(respostas),
            ..Resposta::com_dados(envio, dados)
        })
    }

    /// [`AparelhoVirtual::envio`] com a hora dada.
    fn envio_em(&mut self, envio: &Envio, agora: Instant) -> Option<Resposta> {
        match (envio.endpoint, envio.direcao, &envio.pacotes) {
            (0, _, _) => Some(self.controle(envio)),
            (ENDPOINT_DE_ENTRADA, Direcao::Entrada, None) => self.entrada(envio),
            (ENDPOINT_DE_SAIDA, Direcao::Saida, None) => {
                self.saida(&envio.dados);
                Some(Resposta::aceita(envio))
            }
            // As isócronas sempre ficam pendentes: o servidor as oferece de
            // novo logo em seguida, na ordem, e completa as já vencidas.
            (ENDPOINT_DO_SOM, Direcao::Saida, Some(pacotes)) => {
                self.som_chegou(envio, pacotes, agora);
                None
            }
            (ENDPOINT_DO_MICROFONE, Direcao::Entrada, Some(pacotes)) => {
                self.microfone
                    .admitir(envio.sequencia, pacotes.len(), agora);
                None
            }
            _ => Some(Resposta::recusada(envio)),
        }
    }

    /// [`AparelhoVirtual::pendente`] com a hora dada.
    fn pendente_em(&mut self, envio: &Envio, agora: Instant) -> Option<Resposta> {
        match (envio.endpoint, &envio.pacotes) {
            (ENDPOINT_DE_ENTRADA, None) => self.entrada(envio),
            (ENDPOINT_DO_SOM, Some(pacotes)) => self.completar_som(envio, pacotes, agora),
            (ENDPOINT_DO_MICROFONE, Some(pacotes)) => {
                self.completar_microfone(envio, pacotes, agora)
            }
            _ => Some(Resposta::recusada(envio)),
        }
    }
}

impl AparelhoVirtual for DualSense {
    fn aparelho(&self) -> Aparelho {
        let audio = |subclasse| Interface {
            classe: 0x01,
            subclasse,
            protocolo: 0x00,
        };
        Aparelho {
            caminho: "/dsr/dualsense".to_owned(),
            busid: BUSID.to_owned(),
            barramento: 1,
            numero: 1,
            velocidade: Velocidade::Alta,
            fornecedor: FORNECEDOR,
            produto: PRODUTO,
            versao: 0x0100,
            classe: 0,
            subclasse: 0,
            protocolo: 0,
            configuracao: 1,
            configuracoes: 1,
            interfaces: vec![
                audio(0x01),
                audio(0x02),
                audio(0x02),
                Interface {
                    classe: 0x03,
                    subclasse: 0x00,
                    protocolo: 0x00,
                },
            ],
        }
    }

    fn envio(&mut self, envio: &Envio) -> Option<Resposta> {
        self.envio_em(envio, Instant::now())
    }

    fn pendente(&mut self, envio: &Envio) -> Option<Resposta> {
        self.pendente_em(envio, Instant::now())
    }

    fn desconectado(&mut self) {
        let mut c = travar(&self.compartilhado);
        c.conectado = false;
        c.som_aberto = false;
        c.microfone_aberto = false;
        c.som.clear();
        c.microfone.clear();
        drop(c);
        self.usb = EstadoUsb::default();
        self.ocioso = 0;
        self.som.zerar();
        self.microfone.zerar();
        // Na próxima conexão, o primeiro pedido recebe o estado atual.
        self.entregue = 0;
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::usb::testes::controle;
    use ds_usbip::urb::RECUSADA;

    /// O pedido de controle com dados de saída.
    fn controle_com(setup: [u8; 8], dados: Vec<u8>) -> Envio {
        Envio {
            tamanho: dados.len() as u32,
            dados,
            ..controle(setup)
        }
    }

    fn interrupcao(endpoint: u32, direcao: Direcao, dados: Vec<u8>) -> Envio {
        Envio {
            endpoint,
            direcao,
            tamanho: if direcao == Direcao::Saida {
                dados.len() as u32
            } else {
                64
            },
            dados,
            ..controle([0; 8])
        }
    }

    /// Uma isócrona com `n` pacotes de `tamanho` bytes, colados.
    fn isocrona(sequencia: u32, endpoint: u32, direcao: Direcao, n: u32, tamanho: u32) -> Envio {
        let pacotes = (0..n)
            .map(|i| PacoteIso {
                deslocamento: i * tamanho,
                tamanho,
                tamanho_real: 0,
                situacao: 0,
            })
            .collect();
        let dados = if direcao == Direcao::Saida {
            (0..n * tamanho).map(|i| i as u8).collect()
        } else {
            Vec::new()
        };
        Envio {
            sequencia,
            endpoint,
            direcao,
            tamanho: n * tamanho,
            dados,
            pacotes: Some(pacotes),
            ..controle([0; 8])
        }
    }

    fn novo() -> (DualSense, Painel) {
        DualSense::novo(Espelho::neutro())
    }

    /// Cada descritor, na ordem, cortado pelo próprio tamanho.
    fn caminhar(c: &[u8]) -> Vec<u8> {
        let mut i = 0;
        let mut tipos = Vec::new();
        while i < c.len() {
            assert!(c[i] >= 2 && i + c[i] as usize <= c.len());
            tipos.push(c[i + 1]);
            i += c[i] as usize;
        }
        assert_eq!(i, c.len());
        tipos
    }

    #[test]
    fn os_descritores_batem_com_os_tamanhos() {
        assert_eq!(APARELHO[0] as usize, APARELHO.len());
        assert_eq!(CONFIGURACAO.len(), 227);
        assert_eq!(u16::from_le_bytes([CONFIGURACAO[2], CONFIGURACAO[3]]), 227);
        assert_eq!(RELATORIO_HID.len(), 273);
        assert_eq!(
            u16::from_le_bytes([DESCRITOR_HID[7], DESCRITOR_HID[8]]) as usize,
            RELATORIO_HID.len()
        );
        assert!(CONFIGURACAO.windows(9).any(|d| d == DESCRITOR_HID));
        assert_eq!(
            caminhar(&CONFIGURACAO),
            [
                0x02, // configuração
                0x04, 0x24, 0x24, 0x24, 0x24, 0x24, 0x24, 0x24, // controle de áudio
                0x04, 0x04, 0x24, 0x24, 0x05, 0x25, // som
                0x04, 0x04, 0x24, 0x24, 0x05, 0x25, // microfone
                0x04, 0x21, 0x05, 0x05, // HID
            ]
        );
    }

    #[test]
    fn os_bytes_sao_os_do_dsz() {
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02X}")).collect::<String>();
        assert_eq!(hex(&APARELHO), "12010002000000404C05E60C000101020301");
        assert_eq!(
            hex(&CONFIGURACAO),
            concat!(
                "0902E300040100C0FA0904000000010100000A2401000149000201020C2402010101060433000000",
                "0C24060201010300000000000924030301030402000C240204020403020300000009240605040103",
                "0000092403060101010500090401000001020000090401010101020000072401010101000B240201",
                "0402100180BB00090501098801040000072501000000000904020000010200000904020101010200",
                "00072401060101000B2402010202100180BB0009058205C400040000072501000000000904030002",
                "030000000921110100012211010705840340000407050303400004",
            )
        );
    }

    #[test]
    fn responde_descritores_e_textos() {
        let (mut d, painel) = novo();
        let r = d.envio(&controle([0x80, 6, 0, 1, 0, 0, 0x40, 0])).unwrap();
        assert_eq!(r.dados, APARELHO);
        let r = d.envio(&controle([0x80, 6, 0, 2, 0, 0, 0xFF, 0])).unwrap();
        assert_eq!(r.dados, CONFIGURACAO);
        let r = d
            .envio(&controle([0x81, 6, 0, 0x22, 3, 0, 0xFF, 1]))
            .unwrap();
        assert_eq!(r.dados, RELATORIO_HID);
        let r = d.envio(&controle([0x81, 6, 0, 0x21, 3, 0, 9, 0])).unwrap();
        assert_eq!(r.dados, DESCRITOR_HID);
        // O 0x21 só na interface HID.
        let r = d.envio(&controle([0x81, 6, 0, 0x21, 1, 0, 9, 0])).unwrap();
        assert_eq!(r.situacao, RECUSADA);
        let r = d.envio(&controle([0x80, 6, 3, 3, 9, 4, 0xFF, 0])).unwrap();
        assert_eq!(r.dados, DESCRITORES.texto(3).unwrap());
        assert_eq!(r.dados[2..6], [b'P', 0, b'S', 0]);
        assert!(!painel.conectado());
        let _ = d.envio(&controle([0x00, 9, 1, 0, 0, 0, 0, 0]));
        assert!(painel.conectado());
        let a = d.aparelho();
        assert_eq!((a.busid.as_str(), a.velocidade), ("1-1", Velocidade::Alta));
        assert_eq!(a.devid(), 0x0001_0001);
        assert_eq!(a.interfaces.len(), 4);
    }

    #[test]
    fn pedidos_de_classe_hid() {
        let (mut d, _) = novo();
        // GET_REPORT de entrada: o estado atual.
        let r = d.envio(&controle([0xA1, 1, 0x01, 1, 3, 0, 64, 0])).unwrap();
        assert_eq!(r.dados, ocioso());
        // GET/SET_IDLE e GET/SET_PROTOCOL.
        let r = d.envio(&controle([0x21, 0x0A, 0, 4, 3, 0, 0, 0])).unwrap();
        assert_eq!(r.situacao, 0);
        let r = d.envio(&controle([0xA1, 0x02, 0, 0, 3, 0, 1, 0])).unwrap();
        assert_eq!(r.dados, [4]);
        let r = d.envio(&controle([0xA1, 0x03, 0, 0, 3, 0, 1, 0])).unwrap();
        assert_eq!(r.dados, [1]);
        let r = d.envio(&controle([0x21, 0x0B, 1, 0, 3, 0, 0, 0])).unwrap();
        assert_eq!(r.situacao, 0);
        // SET_REPORT de recurso é aceito; GET_REPORT de saída, recusado.
        let r = d
            .envio(&controle_com([0x21, 0x09, 0x08, 3, 3, 0, 2, 0], vec![8, 0]))
            .unwrap();
        assert_eq!((r.situacao, r.tamanho_real), (0, 2));
        let r = d.envio(&controle([0xA1, 1, 0x02, 2, 3, 0, 48, 0])).unwrap();
        assert_eq!(r.situacao, RECUSADA);
    }

    #[test]
    fn recursos_vem_do_espelho_com_o_firmware_no_minimo_2_24() {
        let (mut d, painel) = novo();
        let pedir =
            |d: &mut DualSense, id: u8| d.envio(&controle([0xA1, 1, id, 3, 3, 0, 64, 0])).unwrap();
        let r = pedir(&mut d, 0x05);
        assert_eq!(r.dados.len(), 41);
        assert_eq!(r.dados[0], 0x05);
        assert_eq!(i16::from_le_bytes([r.dados[19], r.dados[20]]), 540);
        let r = pedir(&mut d, 0x09);
        assert_eq!(r.dados.len(), 20);
        assert_eq!(r.dados[1..7], [b'R', b'5', b'S', b'P', 0x00, 0x02]);
        let r = pedir(&mut d, 0x20);
        assert_eq!(r.dados.len(), 64);
        assert_eq!(
            u16::from_le_bytes([r.dados[44], r.dados[45]]),
            VERSAO_NEUTRA
        );
        assert_eq!(pedir(&mut d, 0x22).situacao, RECUSADA);

        // Um firmware real antigo sobe para 2.24; um novo fica como está.
        let mut real = Espelho::neutro();
        real.firmware[44..46].copy_from_slice(&0x0110u16.to_le_bytes());
        real.calibracao[1] = 7;
        painel.trocar_espelho(real.clone());
        let r = pedir(&mut d, 0x20);
        assert_eq!(u16::from_le_bytes([r.dados[44], r.dados[45]]), 0x0224);
        assert_eq!(pedir(&mut d, 0x05).dados[1], 7);
        real.firmware[44..46].copy_from_slice(&0x0500u16.to_le_bytes());
        painel.trocar_espelho(real);
        let r = pedir(&mut d, 0x20);
        assert_eq!(u16::from_le_bytes([r.dados[44], r.dados[45]]), 0x0500);
    }

    #[test]
    fn volume_mudo_e_taxa_do_audio() {
        let (mut d, painel) = novo();
        assert_eq!(painel.volume_do_som(), (false, 0));
        // FU2: faixa −100..0 dB, resolução 1 dB.
        let pedir = |d: &mut DualSense, pedido: u8, seletor: u8, unidade: u8| {
            d.envio(&controle([0xA1, pedido, 0, seletor, 0, unidade, 2, 0]))
                .unwrap()
                .dados
        };
        assert_eq!(pedir(&mut d, 0x82, 2, 2), (-100i16 * 256).to_le_bytes());
        assert_eq!(pedir(&mut d, 0x83, 2, 2), [0, 0]);
        assert_eq!(pedir(&mut d, 0x84, 2, 2), 256i16.to_le_bytes());
        // FU5: 0..48 dB, resolução 0x7A.
        assert_eq!(pedir(&mut d, 0x83, 2, 5), (48i16 * 256).to_le_bytes());
        assert_eq!(pedir(&mut d, 0x84, 2, 5), [0x7A, 0]);
        // SET_CUR de volume e de mudo.
        let volume = (-20i16 * 256).to_le_bytes().to_vec();
        let r = d
            .envio(&controle_com([0x21, 0x01, 0, 2, 0, 2, 2, 0], volume))
            .unwrap();
        assert_eq!(r.situacao, 0);
        let _ = d.envio(&controle_com([0x21, 0x01, 0, 1, 0, 2, 1, 0], vec![1]));
        assert_eq!(painel.volume_do_som(), (true, -20 * 256));
        assert_eq!(pedir(&mut d, 0x81, 1, 2), [1]);
        assert_eq!(pedir(&mut d, 0x81, 2, 2), (-20i16 * 256).to_le_bytes());
        // Fora da faixa é cortado.
        let alto = 10i16.to_le_bytes().to_vec();
        let _ = d.envio(&controle_com([0x21, 0x01, 0, 2, 0, 2, 2, 0], alto));
        assert_eq!(painel.volume_do_som(), (true, 0));
        // Unidade que não existe: recusa.
        let r = d.envio(&controle([0xA1, 0x81, 0, 2, 0, 9, 2, 0])).unwrap();
        assert_eq!(r.situacao, RECUSADA);
        // Taxa do endpoint: 48 kHz.
        let r = d
            .envio(&controle([0xA2, 0x81, 0, 1, 0x82, 0, 3, 0]))
            .unwrap();
        assert_eq!(r.dados, TAXA);
        let r = d
            .envio(&controle_com(
                [0x22, 0x01, 0, 1, 0x01, 0, 3, 0],
                TAXA.to_vec(),
            ))
            .unwrap();
        assert_eq!(r.situacao, 0);
    }

    #[test]
    fn a_entrada_vem_do_bluetooth_um_byte_para_a_esquerda() {
        let (mut d, painel) = novo();
        let pedido = interrupcao(4, Direcao::Entrada, Vec::new());
        assert_eq!(d.envio(&pedido).unwrap().dados, ocioso());
        assert!(d.envio(&pedido).is_none());
        let mut bt = [0u8; TAMANHO_DO_BLUETOOTH];
        bt[0] = 0x31;
        bt[1] = 0xAA; // número de sequência do Bluetooth: some
        for (i, b) in bt.iter_mut().enumerate().skip(2) {
            *b = i as u8;
        }
        // Outros relatórios e tamanhos são ignorados.
        painel.publicar_bluetooth(&bt[..64]);
        painel.publicar_bluetooth(&[0x01; 78]);
        assert!(d.pendente(&pedido).is_none());
        painel.publicar_bluetooth(&bt);
        let r = d.pendente(&pedido).unwrap();
        assert_eq!(r.dados.len(), 64);
        assert_eq!(r.dados[0], 0x01);
        assert_eq!(r.dados[1], 2);
        assert_eq!(r.dados[63], 64);
        assert!(d.pendente(&pedido).is_none());
        // Cada relatório publicado é novo, mesmo igual.
        painel.publicar_bluetooth(&bt);
        assert!(d.pendente(&pedido).is_some());
        // Soltar volta ao estado parado.
        painel.soltar();
        assert_eq!(d.pendente(&pedido).unwrap().dados, ocioso());
    }

    #[test]
    fn as_saidas_do_jogo_chegam_na_ordem_e_limitadas() {
        let (mut d, painel) = novo();
        let mut saida = vec![0u8; 48];
        saida[0] = 0x02;
        saida[1] = 1;
        let r = d
            .envio(&interrupcao(3, Direcao::Saida, saida.clone()))
            .unwrap();
        assert_eq!(r.tamanho_real, 48);
        saida[1] = 2;
        let _ = d.envio(&controle_com([0x21, 0x09, 0x02, 2, 3, 0, 48, 0], saida));
        // Curto completa com zeros; outro id é ignorado.
        let _ = d.envio(&interrupcao(3, Direcao::Saida, vec![0x02, 3]));
        let _ = d.envio(&interrupcao(3, Direcao::Saida, vec![0x05, 4]));
        let saidas = painel.tirar_saidas();
        assert_eq!(saidas.iter().map(|s| s[1]).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(saidas.iter().all(|s| s[0] == 0x02));
        assert!(painel.tirar_saidas().is_empty());
        for i in 0..100u8 {
            let _ = d.envio(&interrupcao(3, Direcao::Saida, vec![0x02, i]));
        }
        let saidas = painel.tirar_saidas();
        assert_eq!(saidas.len(), MAIS_SAIDAS);
        assert_eq!(saidas[0][1], 100 - MAIS_SAIDAS as u8);
    }

    #[test]
    fn interfaces_de_audio_abrem_e_fecham() {
        let (mut d, painel) = novo();
        let _ = d.envio(&controle([0x00, 9, 1, 0, 0, 0, 0, 0]));
        assert!(!painel.som_aberto() && !painel.microfone_aberto());
        let _ = d.envio(&controle([0x01, 0x0B, 1, 0, 1, 0, 0, 0]));
        assert!(painel.som_aberto() && !painel.microfone_aberto());
        let _ = d.envio(&controle([0x01, 0x0B, 1, 0, 2, 0, 0, 0]));
        assert!(painel.microfone_aberto());
        let _ = d.envio(&controle([0x01, 0x0B, 0, 0, 1, 0, 0, 0]));
        assert!(!painel.som_aberto() && painel.microfone_aberto());
    }

    #[test]
    fn o_som_completa_no_ritmo_real() {
        let (mut d, painel) = novo();
        let t0 = d.criacao + Duration::from_millis(5);
        let a = isocrona(10, 1, Direcao::Saida, 10, 384);
        let b = isocrona(11, 1, Direcao::Saida, 10, 384);
        assert!(d.envio_em(&a, t0).is_none());
        assert!(d.envio_em(&b, t0).is_none());
        // O PCM chega ao painel na hora: 10 × 48 quadros por transferência.
        let mut som = Vec::new();
        painel.tirar_som(&mut som);
        assert_eq!(som.len(), 960);
        assert_eq!(som[0], [0x0100, 0x0302, 0x0504, 0x0706]);
        // Antes de a janela terminar, nada.
        let ms = |n: u64| Duration::from_millis(n);
        assert!(d.pendente_em(&a, t0 + ms(9)).is_none());
        let r = d.pendente_em(&a, t0 + ms(10)).unwrap();
        assert_eq!((r.situacao, r.tamanho_real, r.quadro_inicial), (0, 3840, 5));
        assert!(r.dados.is_empty());
        let pacotes = r.pacotes.unwrap();
        assert_eq!(pacotes.len(), 10);
        assert!(pacotes.iter().all(|p| p.tamanho_real == 384));
        assert_eq!(pacotes[3].deslocamento, 3 * 384);
        // A segunda começa onde a primeira termina.
        assert!(d.pendente_em(&b, t0 + ms(19)).is_none());
        let r = d.pendente_em(&b, t0 + ms(20)).unwrap();
        assert_eq!(r.quadro_inicial, 15);
    }

    #[test]
    fn o_som_recupera_ate_250_ms_e_depois_reancora() {
        let (mut d, _) = novo();
        let ms = |n: u64| Duration::from_millis(n);
        let t0 = d.criacao;
        let a = isocrona(1, 1, Direcao::Saida, 10, 384);
        let _ = d.envio_em(&a, t0);
        assert!(d.pendente_em(&a, t0 + ms(10)).is_some());
        // 40 ms depois do fim: a janela começa no passado e já venceu.
        let b = isocrona(2, 1, Direcao::Saida, 10, 384);
        assert!(d.envio_em(&b, t0 + ms(50)).is_none());
        let r = d.pendente_em(&b, t0 + ms(50)).unwrap();
        assert_eq!(r.quadro_inicial, 10);
        // A seguinte também, até alcançar o agora.
        let c = isocrona(3, 1, Direcao::Saida, 10, 384);
        let _ = d.envio_em(&c, t0 + ms(50));
        assert_eq!(d.pendente_em(&c, t0 + ms(50)).unwrap().quadro_inicial, 20);
        // Muito depois do fim (mais de 250 ms): recomeça de agora.
        let tarde = t0 + ms(30) + RECUPERA_ATE + ms(1);
        let e = isocrona(4, 1, Direcao::Saida, 2, 384);
        let _ = d.envio_em(&e, tarde);
        assert!(d.pendente_em(&e, tarde + ms(1)).is_none());
        let r = d.pendente_em(&e, tarde + ms(2)).unwrap();
        assert_eq!(r.quadro_inicial, 281);
    }

    #[test]
    fn o_relogio_classifica_a_chegada() {
        let agora = Instant::now();
        let ms = |n: u64| Duration::from_millis(n);
        let mut r = RelogioIso::default();
        assert_eq!(r.admitir(1, 10, agora), Chegada::NaHora);
        assert_eq!(r.admitir(2, 10, agora + ms(5)), Chegada::NaHora);
        assert_eq!(r.admitir(3, 10, agora + ms(100)), Chegada::Recuperada);
        assert_eq!(r.admitir(4, 10, agora + ms(400)), Chegada::Reancorada);
        // Uma janela cancelada some junto com a seguinte que vence.
        assert_eq!(r.vencida(2, agora + ms(400)), Some(agora + ms(10)));
        assert_eq!(r.janelas.len(), 2);
        // Sem janela (o relógio foi zerado): completa já.
        r.zerar();
        assert_eq!(r.vencida(4, agora + ms(1)), Some(agora + ms(1)));
    }

    #[test]
    fn o_microfone_manda_o_que_o_painel_deu_ou_silencio() {
        let (mut d, painel) = novo();
        let ms = |n: u64| Duration::from_millis(n);
        let t0 = d.criacao;
        // Sem amostras: silêncio, 192 bytes por pacote mesmo pedindo 196.
        let a = isocrona(1, 2, Direcao::Entrada, 2, 196);
        assert!(d.envio_em(&a, t0).is_none());
        assert!(d.pendente_em(&a, t0 + ms(1)).is_none());
        let r = d.pendente_em(&a, t0 + ms(2)).unwrap();
        assert_eq!(r.dados, vec![0; 384]);
        assert_eq!(r.tamanho_real, 384);
        let p = r.pacotes.unwrap();
        assert_eq!(
            (p[1].deslocamento, p[1].tamanho, p[1].tamanho_real),
            (196, 196, 192)
        );
        // Com amostras: na ordem; o que faltar é silêncio.
        let amostras: Vec<[i16; 2]> = (0..50).map(|i| [i, -i]).collect();
        painel.por_microfone(&amostras);
        let b = isocrona(2, 2, Direcao::Entrada, 2, 196);
        let _ = d.envio_em(&b, t0 + ms(2));
        let r = d.pendente_em(&b, t0 + ms(4)).unwrap();
        assert_eq!(r.quadro_inicial, 2);
        let quadro = |i: usize| {
            let a = |j: usize| i16::from_le_bytes([r.dados[i * 4 + j], r.dados[i * 4 + j + 1]]);
            [a(0), a(2)]
        };
        assert_eq!(quadro(0), [0, 0]);
        assert_eq!(quadro(1), [1, -1]);
        assert_eq!(quadro(49), [49, -49]);
        assert_eq!(quadro(50), [0, 0]);
        // No mudo, silêncio mesmo com amostras.
        painel.por_microfone(&amostras);
        let _ = d.envio(&controle_com([0x21, 0x01, 0, 1, 0, 5, 1, 0], vec![1]));
        let c = isocrona(3, 2, Direcao::Entrada, 1, 196);
        let _ = d.envio_em(&c, t0 + ms(4));
        let r = d.pendente_em(&c, t0 + ms(5)).unwrap();
        assert!(r.dados.iter().all(|b| *b == 0));
    }

    #[test]
    fn trocar_a_alternativa_zera_o_relogio() {
        let (mut d, _) = novo();
        let ms = |n: u64| Duration::from_millis(n);
        let t0 = d.criacao;
        let a = isocrona(1, 1, Direcao::Saida, 10, 384);
        let _ = d.envio_em(&a, t0);
        let _ = d.envio(&controle([0x01, 0x0B, 1, 0, 1, 0, 0, 0]));
        // A janela foi esquecida: a pendente completa já.
        assert!(d.pendente_em(&a, t0 + ms(1)).is_some());
        // E o próximo envio começa de agora, sem herdar o cursor.
        let b = isocrona(2, 1, Direcao::Saida, 1, 384);
        let _ = d.envio_em(&b, t0 + ms(3));
        assert!(d.pendente_em(&b, t0 + ms(3)).is_none());
        assert_eq!(d.pendente_em(&b, t0 + ms(4)).unwrap().quadro_inicial, 3);
    }

    #[test]
    fn a_fila_de_som_guarda_200_ms() {
        let (mut d, painel) = novo();
        let t0 = d.criacao;
        for i in 0..30 {
            let _ = d.envio_em(&isocrona(i, 1, Direcao::Saida, 10, 384), t0);
        }
        let mut som = Vec::new();
        painel.tirar_som(&mut som);
        assert_eq!(som.len(), MAIS_QUADROS);
    }

    #[test]
    fn desconectar_fecha_tudo_e_reentrega_o_estado() {
        let (mut d, painel) = novo();
        let _ = d.envio(&controle([0x00, 9, 1, 0, 0, 0, 0, 0]));
        let _ = d.envio(&controle([0x01, 0x0B, 1, 0, 1, 0, 0, 0]));
        let _ = d.envio(&controle([0x01, 0x0B, 1, 0, 2, 0, 0, 0]));
        let pedido = interrupcao(4, Direcao::Entrada, Vec::new());
        assert!(d.envio(&pedido).is_some());
        assert!(d.envio(&pedido).is_none());
        let _ = d.envio_em(&isocrona(1, 1, Direcao::Saida, 10, 384), d.criacao);
        assert!(painel.conectado() && painel.som_aberto() && painel.microfone_aberto());
        d.desconectado();
        assert!(!painel.conectado() && !painel.som_aberto() && !painel.microfone_aberto());
        let mut som = Vec::new();
        painel.tirar_som(&mut som);
        assert!(som.is_empty());
        assert!(d.envio(&pedido).is_some());
        // Endpoint desconhecido: recusa.
        let r = d
            .envio(&interrupcao(7, Direcao::Entrada, Vec::new()))
            .unwrap();
        assert_eq!(r.situacao, RECUSADA);
    }
}
