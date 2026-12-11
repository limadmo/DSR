//! Fase de operação: lista de aparelhos e importação.
//!
//! Cada mensagem começa com um cabeçalho de 8 bytes: versão (`u16`), código
//! (`u16`) e situação (`u32`, zero quando deu certo).

use std::io::{self, Read, Write};

use crate::{LerNumeros, VERSAO, invalido};

/// Pedido da lista de aparelhos.
pub const OP_REQ_DEVLIST: u16 = 0x8005;
/// Resposta com a lista de aparelhos.
pub const OP_REP_DEVLIST: u16 = 0x0005;
/// Pedido de importação de um aparelho.
pub const OP_REQ_IMPORT: u16 = 0x8003;
/// Resposta à importação.
pub const OP_REP_IMPORT: u16 = 0x0003;

/// Tamanho do caminho do aparelho na mensagem.
pub const TAMANHO_DO_CAMINHO: usize = 256;
/// Tamanho do identificador de barramento (`busid`) na mensagem.
pub const TAMANHO_DO_BUSID: usize = 32;
/// Tamanho da descrição de um aparelho, sem as interfaces.
pub const TAMANHO_DO_APARELHO: usize = 312;

/// Velocidade do aparelho, como o kernel Linux numera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Velocidade {
    /// USB 1.x, 1,5 Mb/s.
    Baixa = 1,
    /// USB 1.x, 12 Mb/s.
    Plena = 2,
    /// USB 2.0, 480 Mb/s.
    Alta = 3,
    /// USB 3.x.
    Super = 5,
}

/// Classe, subclasse e protocolo de uma interface, como vão na lista.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interface {
    /// `bInterfaceClass`.
    pub classe: u8,
    /// `bInterfaceSubClass`.
    pub subclasse: u8,
    /// `bInterfaceProtocol`.
    pub protocolo: u8,
}

/// Um aparelho oferecido pelo servidor, como o cliente o vê antes de
/// importar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aparelho {
    /// Caminho no sistema do servidor; só informativo.
    pub caminho: String,
    /// Identificador que o cliente usa para importar (ex.: `1-1`).
    pub busid: String,
    /// Número do barramento.
    pub barramento: u32,
    /// Número do aparelho no barramento.
    pub numero: u32,
    /// Velocidade.
    pub velocidade: Velocidade,
    /// `idVendor`.
    pub fornecedor: u16,
    /// `idProduct`.
    pub produto: u16,
    /// `bcdDevice`.
    pub versao: u16,
    /// `bDeviceClass`.
    pub classe: u8,
    /// `bDeviceSubClass`.
    pub subclasse: u8,
    /// `bDeviceProtocol`.
    pub protocolo: u8,
    /// `bConfigurationValue` da configuração em uso.
    pub configuracao: u8,
    /// `bNumConfigurations`.
    pub configuracoes: u8,
    /// Interfaces da configuração em uso.
    pub interfaces: Vec<Interface>,
}

impl Aparelho {
    /// O `devid` que o cliente põe em cada transferência: barramento nos 16
    /// bits altos e número nos baixos.
    #[must_use]
    pub fn devid(&self) -> u32 {
        (self.barramento << 16) | (self.numero & 0xFFFF)
    }

    /// Escreve a descrição de 312 bytes, sem as interfaces.
    fn escrever<W: Write + ?Sized>(&self, w: &mut W) -> io::Result<()> {
        w.write_all(&texto_fixo::<TAMANHO_DO_CAMINHO>(&self.caminho)?)?;
        w.write_all(&texto_fixo::<TAMANHO_DO_BUSID>(&self.busid)?)?;
        w.write_all(&self.barramento.to_be_bytes())?;
        w.write_all(&self.numero.to_be_bytes())?;
        w.write_all(&(self.velocidade as u32).to_be_bytes())?;
        w.write_all(&self.fornecedor.to_be_bytes())?;
        w.write_all(&self.produto.to_be_bytes())?;
        w.write_all(&self.versao.to_be_bytes())?;
        let interfaces = u8::try_from(self.interfaces.len())
            .map_err(|_| invalido("interfaces demais para um aparelho"))?;
        w.write_all(&[
            self.classe,
            self.subclasse,
            self.protocolo,
            self.configuracao,
            self.configuracoes,
            interfaces,
        ])
    }
}

/// Texto com zeros até `N` bytes, sempre com pelo menos um zero no fim.
fn texto_fixo<const N: usize>(texto: &str) -> io::Result<[u8; N]> {
    let bytes = texto.as_bytes();
    if bytes.len() >= N {
        return Err(invalido(format!(
            "texto com {} bytes; cabem {}",
            bytes.len(),
            N - 1
        )));
    }
    let mut fixo = [0u8; N];
    fixo[..bytes.len()].copy_from_slice(bytes);
    Ok(fixo)
}

/// O que o cliente pediu na fase de operação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pedido {
    /// A lista de aparelhos.
    Lista,
    /// Importar o aparelho com este `busid`.
    Importar(String),
}

/// Lê um pedido da fase de operação.
///
/// # Errors
///
/// Falha de leitura, ou versão ou código fora do protocolo.
pub fn ler_pedido<R: Read + ?Sized>(r: &mut R) -> io::Result<Pedido> {
    let versao = r.ler_u16()?;
    let codigo = r.ler_u16()?;
    let _situacao = r.ler_u32()?;
    if versao != VERSAO {
        return Err(invalido(format!(
            "versão 0x{versao:04X} do USB/IP; esperada 0x{VERSAO:04X}"
        )));
    }
    match codigo {
        OP_REQ_DEVLIST => Ok(Pedido::Lista),
        OP_REQ_IMPORT => {
            let busid = r.ler_bytes::<TAMANHO_DO_BUSID>()?;
            let fim = busid.iter().position(|&b| b == 0).unwrap_or(busid.len());
            let busid =
                std::str::from_utf8(&busid[..fim]).map_err(|_| invalido("busid fora do UTF-8"))?;
            Ok(Pedido::Importar(busid.to_owned()))
        }
        outro => Err(invalido(format!("operação 0x{outro:04X} desconhecida"))),
    }
}

fn escrever_cabecalho<W: Write + ?Sized>(w: &mut W, codigo: u16, situacao: u32) -> io::Result<()> {
    w.write_all(&VERSAO.to_be_bytes())?;
    w.write_all(&codigo.to_be_bytes())?;
    w.write_all(&situacao.to_be_bytes())
}

/// Responde à lista: cada aparelho seguido das suas interfaces (4 bytes
/// cada: classe, subclasse, protocolo e um zero).
///
/// # Errors
///
/// Falha de escrita, ou texto longo demais num aparelho.
pub fn escrever_lista<W: Write + ?Sized>(w: &mut W, aparelhos: &[Aparelho]) -> io::Result<()> {
    let mut mensagem = Vec::new();
    escrever_cabecalho(&mut mensagem, OP_REP_DEVLIST, 0)?;
    let quantos =
        u32::try_from(aparelhos.len()).map_err(|_| invalido("aparelhos demais na lista"))?;
    mensagem.extend_from_slice(&quantos.to_be_bytes());
    for aparelho in aparelhos {
        aparelho.escrever(&mut mensagem)?;
        for i in &aparelho.interfaces {
            mensagem.extend_from_slice(&[i.classe, i.subclasse, i.protocolo, 0]);
        }
    }
    w.write_all(&mensagem)
}

/// Responde à importação: com o aparelho, aceita; sem, recusada.
///
/// # Errors
///
/// Falha de escrita, ou texto longo demais no aparelho.
pub fn escrever_importacao<W: Write + ?Sized>(
    w: &mut W,
    aparelho: Option<&Aparelho>,
) -> io::Result<()> {
    let mut mensagem = Vec::new();
    match aparelho {
        Some(aparelho) => {
            escrever_cabecalho(&mut mensagem, OP_REP_IMPORT, 0)?;
            aparelho.escrever(&mut mensagem)?;
        }
        None => escrever_cabecalho(&mut mensagem, OP_REP_IMPORT, 1)?,
    }
    w.write_all(&mensagem)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn aparelho() -> Aparelho {
        Aparelho {
            caminho: "/ps5-revenge/dualsense".to_owned(),
            busid: "1-1".to_owned(),
            barramento: 1,
            numero: 2,
            velocidade: Velocidade::Alta,
            fornecedor: 0x054C,
            produto: 0x0CE6,
            versao: 0x0100,
            classe: 0,
            subclasse: 0,
            protocolo: 0,
            configuracao: 1,
            configuracoes: 1,
            interfaces: vec![
                Interface {
                    classe: 1,
                    subclasse: 1,
                    protocolo: 0,
                },
                Interface {
                    classe: 3,
                    subclasse: 0,
                    protocolo: 0,
                },
            ],
        }
    }

    #[test]
    fn le_o_pedido_de_lista_e_o_de_importacao() {
        let lista = [0x01, 0x11, 0x80, 0x05, 0, 0, 0, 0];
        assert_eq!(ler_pedido(&mut &lista[..]).unwrap(), Pedido::Lista);
        let mut importar = vec![0x01, 0x11, 0x80, 0x03, 0, 0, 0, 0];
        let mut busid = [0u8; 32];
        busid[..3].copy_from_slice(b"1-1");
        importar.extend_from_slice(&busid);
        assert_eq!(
            ler_pedido(&mut &importar[..]).unwrap(),
            Pedido::Importar("1-1".to_owned())
        );
    }

    #[test]
    fn recusa_versao_e_codigo_estranhos() {
        let versao = [0x01, 0x06, 0x80, 0x05, 0, 0, 0, 0];
        assert!(ler_pedido(&mut &versao[..]).is_err());
        let codigo = [0x01, 0x11, 0x80, 0x99, 0, 0, 0, 0];
        assert!(ler_pedido(&mut &codigo[..]).is_err());
        assert!(ler_pedido(&mut &[0x01, 0x11][..]).is_err());
    }

    #[test]
    fn a_importacao_aceita_leva_312_bytes_nos_lugares_certos() {
        let mut saida = Vec::new();
        escrever_importacao(&mut saida, Some(&aparelho())).unwrap();
        assert_eq!(saida.len(), 8 + TAMANHO_DO_APARELHO);
        assert_eq!(saida[..8], [0x01, 0x11, 0x00, 0x03, 0, 0, 0, 0]);
        let a = &saida[8..];
        assert_eq!(&a[..22], b"/ps5-revenge/dualsense");
        assert_eq!(a[22], 0);
        assert_eq!(&a[256..259], b"1-1");
        assert_eq!(a[288..292], [0, 0, 0, 1]);
        assert_eq!(a[292..296], [0, 0, 0, 2]);
        assert_eq!(a[296..300], [0, 0, 0, 3]);
        assert_eq!(a[300..306], [0x05, 0x4C, 0x0C, 0xE6, 0x01, 0x00]);
        assert_eq!(a[306..312], [0, 0, 0, 1, 1, 2]);
    }

    #[test]
    fn a_importacao_recusada_e_so_o_cabecalho_com_situacao() {
        let mut saida = Vec::new();
        escrever_importacao(&mut saida, None).unwrap();
        assert_eq!(saida, [0x01, 0x11, 0x00, 0x03, 0, 0, 0, 1]);
    }

    #[test]
    fn a_lista_traz_a_quantidade_e_as_interfaces() {
        let mut saida = Vec::new();
        escrever_lista(&mut saida, &[aparelho()]).unwrap();
        assert_eq!(saida.len(), 8 + 4 + TAMANHO_DO_APARELHO + 2 * 4);
        assert_eq!(
            saida[..12],
            [0x01, 0x11, 0x00, 0x05, 0, 0, 0, 0, 0, 0, 0, 1]
        );
        assert_eq!(saida[12 + 312..], [1, 1, 0, 0, 3, 0, 0, 0]);
    }

    #[test]
    fn devid_junta_barramento_e_numero() {
        assert_eq!(aparelho().devid(), 0x0001_0002);
    }

    #[test]
    fn texto_que_nao_cabe_e_recusado() {
        let mut longo = aparelho();
        longo.busid = "x".repeat(32);
        assert!(escrever_importacao(&mut Vec::new(), Some(&longo)).is_err());
    }
}
