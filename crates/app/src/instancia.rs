//! Uma cópia só do aplicativo por vez.
//!
//! A primeira cópia escuta numa porta do próprio computador (127.0.0.1, sem
//! acesso de fora). Se a pessoa abrir o aplicativo de novo, a cópia nova
//! encontra a primeira, pede que ela mostre a janela e termina; com `--sair`,
//! pede que ela encerre. Assim nunca há duas cópias brigando pelo controle, e
//! abrir o aplicativo pelo atalho traz a janela de volta da bandeja.
//!
//! Para não confundir com outro programa que use a mesma porta, a primeira
//! cópia se apresenta com uma saudação. Sem a saudação certa, a cópia nova
//! segue sozinha.

use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

use crate::bandeja::Pedido;

/// Porta em que a primeira cópia escuta.
const PORTA: u16 = 38_451;
/// Primeira linha que a primeira cópia manda a quem chega.
const SAUDACAO: &str = "PS5-REVENGE 1";
/// Quanto esperar pela outra cópia antes de desistir.
const ESPERA: Duration = Duration::from_millis(400);

/// Entrega o pedido a uma cópia já aberta. Devolve `true` se ela atendeu.
pub fn avisar_a_aberta(pedido: Pedido) -> bool {
    avisar_em(PORTA, pedido)
}

/// Começa a escutar a porta. `None` se ela já estiver ocupada.
pub fn escutar() -> Option<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, PORTA)).ok()
}

/// Atende, numa thread, as cópias que abrirem depois: cada pedido vai para
/// `entregar`.
///
/// # Errors
///
/// O sistema não deixou criar a thread.
pub fn atender(escuta: TcpListener, entregar: impl Fn(Pedido) + Send + 'static) -> io::Result<()> {
    thread::Builder::new()
        .name("instancia".to_owned())
        .spawn(move || {
            for conexao in escuta.incoming().flatten() {
                if let Some(pedido) = atender_uma(conexao) {
                    entregar(pedido);
                }
            }
        })?;
    Ok(())
}

fn avisar_em(porta: u16, pedido: Pedido) -> bool {
    let endereco = SocketAddr::from((Ipv4Addr::LOCALHOST, porta));
    let Ok(mut conexao) = TcpStream::connect_timeout(&endereco, ESPERA) else {
        return false;
    };
    if conexao.set_read_timeout(Some(ESPERA)).is_err()
        || conexao.set_write_timeout(Some(ESPERA)).is_err()
    {
        return false;
    }
    let Ok(leitura) = conexao.try_clone() else {
        return false;
    };
    let mut saudacao = String::new();
    if BufReader::new(leitura).read_line(&mut saudacao).is_err() || saudacao.trim_end() != SAUDACAO
    {
        return false;
    }
    writeln!(conexao, "{}", pedido.palavra()).is_ok() && conexao.flush().is_ok()
}

fn atender_uma(mut conexao: TcpStream) -> Option<Pedido> {
    conexao.set_read_timeout(Some(ESPERA)).ok()?;
    conexao.set_write_timeout(Some(ESPERA)).ok()?;
    writeln!(conexao, "{SAUDACAO}").ok()?;
    conexao.flush().ok()?;
    let mut linha = String::new();
    BufReader::new(conexao).read_line(&mut linha).ok()?;
    Pedido::da_palavra(linha.trim())
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::mpsc;

    fn porta_livre() -> (TcpListener, u16) {
        let escuta = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("porta livre");
        let porta = escuta.local_addr().expect("endereço").port();
        (escuta, porta)
    }

    #[test]
    fn a_copia_nova_entrega_o_pedido_a_aberta() {
        let (escuta, porta) = porta_livre();
        let (envio, recebidos) = mpsc::channel();
        atender(escuta, move |pedido| {
            let _ = envio.send(pedido);
        })
        .expect("thread");
        for pedido in [Pedido::Abrir, Pedido::Sair] {
            assert!(avisar_em(porta, pedido));
            assert_eq!(recebidos.recv_timeout(Duration::from_secs(2)), Ok(pedido));
        }
    }

    #[test]
    fn sem_copia_aberta_ninguem_atende() {
        let (escuta, porta) = porta_livre();
        drop(escuta);
        assert!(!avisar_em(porta, Pedido::Abrir));
    }

    #[test]
    fn outro_programa_na_porta_nao_conta_como_copia() {
        let (escuta, porta) = porta_livre();
        thread::spawn(move || {
            if let Ok((mut conexao, _)) = escuta.accept() {
                let _ = writeln!(conexao, "HTTP/1.1 400 Bad Request");
            }
        });
        assert!(!avisar_em(porta, Pedido::Abrir));
    }
}
