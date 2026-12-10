//! Tamanhos de relatório declarados no descritor HID.
//!
//! O Windows usa o maior relatório declarado de cada tipo como tamanho de
//! buffer (`InputReportByteLength`, `OutputReportByteLength` e
//! `FeatureReportByteLength`). O `hidapi` não expõe esses números, mas expõe o
//! descritor; este módulo soma os campos de cada relatório para chegar neles.

use std::collections::BTreeMap;

/// Prefixo de item longo, que este leitor só pula.
const ITEM_LONGO: u8 = 0xFE;
/// Tipo de item principal (Input, Output, Feature, Collection).
const PRINCIPAL: u8 = 0;
/// Tipo de item global (tamanho, contagem, identificador).
const GLOBAL: u8 = 1;

/// Tipo de relatório HID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum TipoDeRelatorio {
    /// Do controle para o computador.
    Entrada,
    /// Do computador para o controle.
    Saida,
    /// Configuração (feature), nos dois sentidos.
    Configuracao,
}

impl TipoDeRelatorio {
    /// Nome para o terminal, com o nome que o Windows dá ao maior de cada tipo.
    pub(crate) fn nome(self) -> &'static str {
        match self {
            Self::Entrada => "entrada (InputReportByteLength)",
            Self::Saida => "saída (OutputReportByteLength)",
            Self::Configuracao => "configuração (FeatureReportByteLength)",
        }
    }
}

/// Um relatório declarado no descritor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Declarado {
    /// Tipo.
    pub(crate) tipo: TipoDeRelatorio,
    /// Identificador. Zero quando o descritor não usa identificadores.
    pub(crate) id: u8,
    /// Tamanho dos dados, em bits, sem o identificador.
    pub(crate) bits: u32,
}

impl Declarado {
    /// Tamanho em bytes com o byte de identificador, como o Windows conta.
    pub(crate) fn bytes_com_id(self) -> usize {
        usize::try_from(self.bits.div_ceil(8)).map_or(usize::MAX, |b| b.saturating_add(1))
    }
}

/// Estado global do descritor que importa para o tamanho.
#[derive(Debug, Clone, Copy, Default)]
struct Globais {
    tamanho_em_bits: u32,
    contagem: u32,
    id: u8,
}

/// Lê o descritor e devolve os relatórios ordenados por tipo e identificador.
///
/// # Errors
///
/// Texto dizendo em que byte o descritor acabou antes da hora.
pub(crate) fn interpretar(descritor: &[u8]) -> Result<Vec<Declarado>, String> {
    let mut bits: BTreeMap<(TipoDeRelatorio, u8), u32> = BTreeMap::new();
    let mut globais = Globais::default();
    let mut pilha: Vec<Globais> = Vec::new();
    let mut i = 0;
    while let Some(&prefixo) = descritor.get(i) {
        if prefixo == ITEM_LONGO {
            let tamanho = descritor
                .get(i + 1)
                .ok_or_else(|| format!("item longo truncado no byte {i}"))?;
            i += 3 + usize::from(*tamanho);
            continue;
        }
        let n = match prefixo & 0x03 {
            3 => 4,
            k => usize::from(k),
        };
        let dados = descritor
            .get(i + 1..i + 1 + n)
            .ok_or_else(|| format!("item truncado no byte {i}"))?;
        let valor = dados
            .iter()
            .rev()
            .fold(0u32, |acc, &b| (acc << 8) | u32::from(b));
        let mut somar = |tipo: TipoDeRelatorio, g: Globais| {
            let campo = g.tamanho_em_bits.saturating_mul(g.contagem);
            let total = bits.entry((tipo, g.id)).or_default();
            *total = total.saturating_add(campo);
        };
        match ((prefixo >> 2) & 0x03, prefixo >> 4) {
            (GLOBAL, 7) => globais.tamanho_em_bits = valor,
            (GLOBAL, 8) => {
                globais.id = u8::try_from(valor)
                    .map_err(|_| format!("identificador {valor} fora da faixa no byte {i}"))?;
            }
            (GLOBAL, 9) => globais.contagem = valor,
            (GLOBAL, 10) => pilha.push(globais),
            (GLOBAL, 11) => globais = pilha.pop().unwrap_or(globais),
            (PRINCIPAL, 8) => somar(TipoDeRelatorio::Entrada, globais),
            (PRINCIPAL, 9) => somar(TipoDeRelatorio::Saida, globais),
            (PRINCIPAL, 11) => somar(TipoDeRelatorio::Configuracao, globais),
            _ => {}
        }
        i += 1 + n;
    }
    Ok(bits
        .into_iter()
        .map(|((tipo, id), bits)| Declarado { tipo, id, bits })
        .collect())
}

/// Maior relatório declarado de um tipo, em bytes com o identificador. É o
/// tamanho de buffer que o Windows usa para esse tipo.
pub(crate) fn maior(declarados: &[Declarado], tipo: TipoDeRelatorio) -> Option<usize> {
    declarados
        .iter()
        .filter(|d| d.tipo == tipo)
        .map(|d| d.bytes_com_id())
        .max()
}

/// Tamanho declarado de um relatório, em bytes com o identificador.
pub(crate) fn tamanho_de(declarados: &[Declarado], tipo: TipoDeRelatorio, id: u8) -> Option<usize> {
    declarados
        .iter()
        .find(|d| d.tipo == tipo && d.id == id)
        .map(|d| d.bytes_com_id())
}

/// Imprime os relatórios declarados, um tipo por linha.
pub(crate) fn imprimir(recuo: &str, declarados: &[Declarado]) {
    for tipo in [
        TipoDeRelatorio::Entrada,
        TipoDeRelatorio::Saida,
        TipoDeRelatorio::Configuracao,
    ] {
        let lista: Vec<String> = declarados
            .iter()
            .filter(|d| d.tipo == tipo)
            .map(|d| format!("0x{:02X}={}", d.id, d.bytes_com_id()))
            .collect();
        let maior = maior(declarados, tipo).map_or_else(|| "nenhum".to_owned(), |m| m.to_string());
        println!("{recuo}{}: maior = {maior} bytes", tipo.nome());
        if !lista.is_empty() {
            println!("{recuo}  por identificador: {}", lista.join(" "));
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Gamepad com entrada 0x01 de 63 bytes e configuração 0x05 de 40.
    const EXEMPLO: [u8; 23] = [
        0x05, 0x01, // Usage Page (Generic Desktop)
        0x09, 0x05, // Usage (Game Pad)
        0xA1, 0x01, // Collection (Application)
        0x85, 0x01, // Report ID 1
        0x75, 0x08, // Report Size 8
        0x95, 0x3F, // Report Count 63
        0x81, 0x02, // Input
        0x85, 0x05, // Report ID 5
        0x95, 0x28, // Report Count 40
        0xB1, 0x02, // Feature
        0x91, 0x02, // Output (com o mesmo ID 5 e 40 bytes)
        0xC0, // End Collection
    ];

    #[test]
    fn soma_os_campos_de_cada_relatorio() {
        let d = interpretar(&EXEMPLO).unwrap();
        assert_eq!(tamanho_de(&d, TipoDeRelatorio::Entrada, 1), Some(64));
        assert_eq!(tamanho_de(&d, TipoDeRelatorio::Configuracao, 5), Some(41));
        assert_eq!(tamanho_de(&d, TipoDeRelatorio::Saida, 5), Some(41));
        assert_eq!(maior(&d, TipoDeRelatorio::Entrada), Some(64));
        assert_eq!(tamanho_de(&d, TipoDeRelatorio::Entrada, 5), None);
    }

    #[test]
    fn push_e_pop_restauram_os_globais() {
        let d = interpretar(&[
            0x75, 0x08, // Report Size 8
            0x95, 0x02, // Report Count 2
            0xA4, // Push
            0x95, 0x10, // Report Count 16
            0x81, 0x02, // Input: 16 bytes
            0xB4, // Pop
            0x81, 0x02, // Input: mais 2 bytes
        ])
        .unwrap();
        assert_eq!(tamanho_de(&d, TipoDeRelatorio::Entrada, 0), Some(19));
    }

    #[test]
    fn descritor_truncado_da_erro() {
        assert!(interpretar(&[0x75]).is_err());
        assert!(interpretar(&[0x95, 0x3F, 0x27, 0x01]).is_err());
    }
}
