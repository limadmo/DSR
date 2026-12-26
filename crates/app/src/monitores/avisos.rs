//! O aviso por cima do jogo, do lado do residente: abre o processo que o
//! desenha ([`crate::interface::aviso`]) e conversa com ele.
//!
//! É outro processo, do mesmo executável, pelo mesmo motivo da janela: o
//! residente não carrega nada de vídeo. Ele nasce quando há o que mostrar e
//! acaba quando a fila para ele fecha.

use std::io::{BufReader, Read};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread;

use crate::canal;

use super::mensagens::NoAviso;
use super::trabalho::{Pedido, Telao};

/// Argumento do processo do aviso.
pub const MODO_AVISO: &str = "--aviso";
/// O byte com que o aviso conta que a pessoa clicou em ficar.
pub const FICAR: u8 = b's';
/// E em voltar.
pub const VOLTAR: u8 = b'n';
/// Mensagens que podem esperar na fila. Se o aviso travar, as outras se
/// perdem, e a troca segue.
const FILA: usize = 32;

/// O aviso, num processo à parte.
pub struct EmOutroProcesso {
    pedidos: Sender<Pedido>,
    fila: Option<SyncSender<Vec<u8>>>,
}

impl EmOutroProcesso {
    /// Nenhum aviso ainda. Os cliques nele viram pedidos.
    pub const fn novo(pedidos: Sender<Pedido>) -> Self {
        Self {
            pedidos,
            fila: None,
        }
    }

    fn abrir(&self) -> std::io::Result<SyncSender<Vec<u8>>> {
        let mut filho = Command::new(std::env::current_exe()?)
            .arg(MODO_AVISO)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let (Some(entrada), Some(saida)) = (filho.stdin.take(), filho.stdout.take()) else {
            let _ = filho.kill();
            return Err(std::io::Error::other("sem canal"));
        };
        let (fila, a_escrever) = mpsc::sync_channel(FILA);
        thread::Builder::new()
            .name("para o aviso".to_owned())
            .spawn(move || escrever(entrada, &a_escrever))?;
        let pedidos = self.pedidos.clone();
        thread::Builder::new()
            .name("do aviso".to_owned())
            .spawn(move || {
                ler(saida, &pedidos);
                let _ = filho.wait();
            })?;
        Ok(fila)
    }
}

/// Escreve o que chega pela fila, até ela ou o aviso fechar.
fn escrever(mut entrada: ChildStdin, fila: &Receiver<Vec<u8>>) {
    for corpo in fila {
        if canal::escrever(&mut entrada, &corpo).is_err() {
            return;
        }
    }
}

/// Lê os cliques, até o aviso fechar.
fn ler(saida: impl Read, pedidos: &Sender<Pedido>) {
    for byte in BufReader::new(saida).bytes() {
        let ficar = match byte {
            Ok(FICAR) => true,
            Ok(VOLTAR) => false,
            Ok(_) => continue,
            Err(_) => return,
        };
        if pedidos.send(Pedido::Responder(ficar)).is_err() {
            return;
        }
    }
}

impl Telao for EmOutroProcesso {
    fn mostrar(&mut self, aviso: &NoAviso, de_novo: bool) {
        if de_novo {
            self.tirar();
        }
        let corpo = aviso.para_bytes();
        // O processo de antes pode ter caído: aí abre outro.
        if let Some(fila) = &self.fila
            && fila.try_send(corpo.clone()).is_ok()
        {
            return;
        }
        match self.abrir() {
            Ok(fila) => {
                let _ = fila.try_send(corpo);
                self.fila = Some(fila);
            }
            Err(erro) => eprintln!("dsr: o aviso dos monitores não abriu: {erro}"),
        }
    }

    fn tirar(&mut self) {
        // Sem a fila, a entrada do aviso fecha, e ele acaba.
        self.fila = None;
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn os_cliques_viram_respostas_e_o_resto_e_ignorado() {
        let (pedidos, recebidos) = mpsc::channel();
        ler([FICAR, b'?', VOLTAR].as_slice(), &pedidos);
        drop(pedidos);
        let respostas: Vec<bool> = recebidos
            .iter()
            .map(|pedido| match pedido {
                Pedido::Responder(ficar) => ficar,
                outro => panic!("{outro:?}"),
            })
            .collect();
        assert_eq!(respostas, [true, false]);
    }
}
