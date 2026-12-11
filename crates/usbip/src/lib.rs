//! Protocolo USB/IP, do lado de quem serve o aparelho.
//!
//! O USB/IP leva um aparelho USB por uma conexão TCP: o cliente (no Windows,
//! o usbip-win2) cria no sistema um aparelho USB que repassa cada
//! transferência ao servidor, e o servidor responde como o aparelho
//! responderia. O PS5-REVENGE usa isso para servir um DualSense de cabo
//! virtual na própria máquina (issues 15 e 33).
//!
//! A conversa tem duas fases na mesma conexão:
//!
//! 1. **Operação** ([`operacao`]): o cliente pede a lista de aparelhos ou
//!    importa um. Depois de uma importação aceita, a conexão passa à fase 2.
//! 2. **Transferências** ([`urb`]): o cliente manda pedidos de envio
//!    (`CMD_SUBMIT`) e de cancelamento (`CMD_UNLINK`); o servidor responde
//!    cada um (`RET_SUBMIT`, `RET_UNLINK`).
//!
//! Todos os números vão em ordem de rede (big-endian). Este crate só lê e
//! escreve as mensagens, sobre qualquer [`std::io::Read`] e
//! [`std::io::Write`]; quem abre o soquete e decide as respostas é quem usa.
//!
//! Fonte dos formatos: a documentação do protocolo no kernel Linux
//! (`Documentation/usb/usbip_protocol.rst`). Só os fatos foram usados.

pub mod operacao;
pub mod servidor;
pub mod urb;

/// Porta TCP padrão do USB/IP.
pub const PORTA_PADRAO: u16 = 3240;
/// Versão do protocolo nas mensagens de operação.
pub const VERSAO: u16 = 0x0111;

use std::io;

/// Erro de mensagem fora do formato: o cliente mandou algo que o protocolo
/// não prevê, ou grande demais para ser verdade.
pub(crate) fn invalido(motivo: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, motivo.into())
}

/// Leitura de números em ordem de rede.
pub(crate) trait LerNumeros: io::Read {
    fn ler_u16(&mut self) -> io::Result<u16> {
        let mut b = [0u8; 2];
        self.read_exact(&mut b)?;
        Ok(u16::from_be_bytes(b))
    }
    fn ler_u32(&mut self) -> io::Result<u32> {
        let mut b = [0u8; 4];
        self.read_exact(&mut b)?;
        Ok(u32::from_be_bytes(b))
    }
    fn ler_i32(&mut self) -> io::Result<i32> {
        let mut b = [0u8; 4];
        self.read_exact(&mut b)?;
        Ok(i32::from_be_bytes(b))
    }
    fn ler_bytes<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let mut b = [0u8; N];
        self.read_exact(&mut b)?;
        Ok(b)
    }
}

impl<R: io::Read + ?Sized> LerNumeros for R {}
