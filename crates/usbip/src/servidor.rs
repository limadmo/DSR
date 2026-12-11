//! Servidor USB/IP de um aparelho virtual só.
//!
//! O servidor aceita conexões, responde à lista e à importação e, depois,
//! repassa cada transferência ao [`AparelhoVirtual`]. Transferências que o
//! aparelho ainda não pode responder (uma interrupção de entrada sem estado
//! novo, um pacote isócrono antes da hora) ficam pendentes e são oferecidas
//! de novo a cada volta, até serem respondidas ou canceladas.

use std::collections::VecDeque;
use std::io::{self, BufReader, BufWriter, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use crate::operacao::{self, Aparelho, Pedido};
use crate::urb::{self, Comando, Envio, Resposta};

/// De quanto em quanto tempo as pendentes são oferecidas de novo, no máximo.
/// O USB de alta velocidade conta o tempo em microquadros de 125 µs; 1 ms é
/// o quadro do USB de velocidade plena e o intervalo mais curto do HID.
pub const VOLTA: Duration = Duration::from_millis(1);

/// O aparelho do outro lado: responde às transferências.
pub trait AparelhoVirtual {
    /// Como o aparelho aparece na lista e na importação.
    fn aparelho(&self) -> Aparelho;

    /// Uma transferência nova. `Some` responde agora; `None` deixa pendente,
    /// e ela volta em [`AparelhoVirtual::pendente`].
    fn envio(&mut self, envio: &Envio) -> Option<Resposta>;

    /// Uma transferência que ficou pendente, oferecida de novo. `Some`
    /// responde; `None` continua esperando.
    fn pendente(&mut self, envio: &Envio) -> Option<Resposta>;

    /// A conexão acabou (o cliente desanexou ou caiu).
    fn desconectado(&mut self) {}
}

/// Atende conexões, uma de cada vez, até `continuar` dizer que não.
///
/// # Errors
///
/// Só a falha do próprio soquete de escuta. Falhas de uma conexão encerram
/// aquela conexão e o servidor espera a próxima.
pub fn servir<A: AparelhoVirtual>(
    escuta: &TcpListener,
    aparelho: &mut A,
    mut continuar: impl FnMut() -> bool,
) -> io::Result<()> {
    while continuar() {
        let (conexao, _) = escuta.accept()?;
        // Uma conexão que falha não derruba o servidor.
        let _ = atender(conexao, aparelho, &mut continuar);
        aparelho.desconectado();
    }
    Ok(())
}

/// Atende uma conexão inteira: operação e, se importou, transferências. A
/// conexão é fechada quando `continuar` diz que não (é consultado a cada
/// volta, ~1 ms); com o `--once` do usbip-win2, isso desanexa o aparelho.
///
/// # Errors
///
/// Falha de leitura ou escrita, ou mensagem fora do protocolo.
pub fn atender<A: AparelhoVirtual>(
    conexao: TcpStream,
    aparelho: &mut A,
    continuar: &mut dyn FnMut() -> bool,
) -> io::Result<()> {
    conexao.set_nodelay(true)?;
    let mut leitor = BufReader::new(conexao.try_clone()?);
    let mut escritor = BufWriter::new(conexao.try_clone()?);
    let oferecido = aparelho.aparelho();
    match operacao::ler_pedido(&mut leitor)? {
        Pedido::Lista => {
            operacao::escrever_lista(&mut escritor, std::slice::from_ref(&oferecido))?;
            return escritor.flush();
        }
        Pedido::Importar(busid) if busid == oferecido.busid => {
            operacao::escrever_importacao(&mut escritor, Some(&oferecido))?;
            escritor.flush()?;
        }
        Pedido::Importar(_) => {
            operacao::escrever_importacao(&mut escritor, None)?;
            return escritor.flush();
        }
    }
    transferir(leitor, escritor, aparelho, continuar)
}

/// A fase de transferências. Uma linha de execução só lê; esta responde.
fn transferir<A: AparelhoVirtual>(
    mut leitor: BufReader<TcpStream>,
    mut escritor: BufWriter<TcpStream>,
    aparelho: &mut A,
    continuar: &mut dyn FnMut() -> bool,
) -> io::Result<()> {
    let (envia, recebe) = mpsc::channel();
    let leitura = thread::spawn(move || {
        loop {
            let lido = urb::ler_comando(&mut leitor);
            let fim = !matches!(lido, Ok(Some(_)));
            if envia.send(lido).is_err() || fim {
                break;
            }
        }
    });
    let mut pendentes: VecDeque<Envio> = VecDeque::new();
    let resultado = loop {
        if !continuar() {
            break Ok(());
        }
        let comando = match recebe.recv_timeout(VOLTA) {
            Ok(Ok(Some(comando))) => Some(comando),
            Ok(Ok(None)) | Err(RecvTimeoutError::Disconnected) => break Ok(()),
            Ok(Err(e)) => break Err(e),
            Err(RecvTimeoutError::Timeout) => None,
        };
        if let Err(e) = atender_comando(comando, &mut pendentes, aparelho, &mut escritor) {
            break Err(e);
        }
    };
    // Fecha o soquete para a leitura acabar, se ainda estiver esperando.
    let _ = escritor.get_ref().shutdown(std::net::Shutdown::Both);
    let _ = leitura.join();
    resultado
}

/// Trata o comando que chegou (se chegou) e oferece as pendentes de novo.
fn atender_comando<A: AparelhoVirtual, W: Write>(
    comando: Option<Comando>,
    pendentes: &mut VecDeque<Envio>,
    aparelho: &mut A,
    escritor: &mut W,
) -> io::Result<()> {
    match comando {
        Some(Comando::Envio(envio)) => match aparelho.envio(&envio) {
            Some(resposta) => urb::escrever_resposta(escritor, &resposta)?,
            None => pendentes.push_back(envio),
        },
        Some(Comando::Cancelamento {
            sequencia, alvo, ..
        }) => {
            let antes = pendentes.len();
            pendentes.retain(|p| p.sequencia != alvo);
            urb::escrever_cancelamento(escritor, sequencia, pendentes.len() < antes)?;
        }
        None => {}
    }
    // Na ordem de chegada, para cada endpoint responder na ordem pedida.
    let mut i = 0;
    while let Some(envio) = pendentes.get(i) {
        match aparelho.pendente(envio) {
            Some(resposta) => {
                urb::escrever_resposta(escritor, &resposta)?;
                pendentes.remove(i);
            }
            None => i += 1,
        }
    }
    escritor.flush()
}

#[cfg(test)]
mod testes {
    use std::io::Read;
    use std::net::Ipv4Addr;

    use super::*;
    use crate::operacao::{Interface, Velocidade};
    use crate::urb::Direcao;

    /// Aparelho de teste: o endpoint 0 responde 4 bytes; o 1 de entrada só
    /// responde depois de `liberar`.
    struct Teste {
        liberado: bool,
        desconectou: bool,
    }

    impl AparelhoVirtual for Teste {
        fn aparelho(&self) -> Aparelho {
            Aparelho {
                caminho: "/teste".to_owned(),
                busid: "1-1".to_owned(),
                barramento: 1,
                numero: 1,
                velocidade: Velocidade::Plena,
                fornecedor: 0x1234,
                produto: 0x5678,
                versao: 0x0100,
                classe: 0,
                subclasse: 0,
                protocolo: 0,
                configuracao: 1,
                configuracoes: 1,
                interfaces: vec![Interface {
                    classe: 3,
                    subclasse: 0,
                    protocolo: 0,
                }],
            }
        }

        fn envio(&mut self, envio: &Envio) -> Option<Resposta> {
            if envio.endpoint == 0 {
                return Some(Resposta::com_dados(envio, vec![1, 2, 3, 4]));
            }
            if envio.direcao == Direcao::Saida {
                // O primeiro byte libera a entrada.
                self.liberado = envio.dados.first() == Some(&1);
                return Some(Resposta::aceita(envio));
            }
            None
        }

        fn pendente(&mut self, envio: &Envio) -> Option<Resposta> {
            self.liberado
                .then(|| Resposta::com_dados(envio, vec![9; 2]))
        }

        fn desconectado(&mut self) {
            self.desconectou = true;
        }
    }

    fn submit(seq: u32, direcao: u32, endpoint: u32, dados: &[u8]) -> Vec<u8> {
        let tamanho = if direcao == 0 { dados.len() as u32 } else { 64 };
        let mut m = Vec::new();
        for campo in [
            urb::CMD_SUBMIT,
            seq,
            0x0001_0001,
            direcao,
            endpoint,
            0,
            tamanho,
            0,
            0,
            0,
        ] {
            m.extend_from_slice(&campo.to_be_bytes());
        }
        m.extend_from_slice(&[0; 8]);
        m.extend_from_slice(dados);
        m
    }

    fn resposta(c: &mut TcpStream, dados: usize) -> (u32, u32, i32, Vec<u8>) {
        let mut cabecalho = [0u8; 48];
        c.read_exact(&mut cabecalho).unwrap();
        let campo = |i: usize| u32::from_be_bytes(cabecalho[i..i + 4].try_into().unwrap());
        let mut corpo = vec![0u8; dados];
        c.read_exact(&mut corpo).unwrap();
        (campo(0), campo(4), campo(20) as i32, corpo)
    }

    #[test]
    fn importa_responde_segura_a_pendente_e_cancela() {
        let escuta = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let endereco = escuta.local_addr().unwrap();
        let servidor = thread::spawn(move || {
            let mut aparelho = Teste {
                liberado: false,
                desconectou: false,
            };
            let (conexao, _) = escuta.accept().unwrap();
            atender(conexao, &mut aparelho, &mut || true).unwrap();
            aparelho.desconectado();
            aparelho.desconectou
        });

        let mut c = TcpStream::connect(endereco).unwrap();
        let mut importar = vec![0x01, 0x11, 0x80, 0x03, 0, 0, 0, 0];
        let mut busid = [0u8; 32];
        busid[..3].copy_from_slice(b"1-1");
        importar.extend_from_slice(&busid);
        c.write_all(&importar).unwrap();
        let mut aceita = [0u8; 8 + 312];
        c.read_exact(&mut aceita).unwrap();
        assert_eq!(aceita[..8], [0x01, 0x11, 0x00, 0x03, 0, 0, 0, 0]);
        assert_eq!(aceita[8 + 300..8 + 304], [0x12, 0x34, 0x56, 0x78]);

        // Controle: responde na hora.
        c.write_all(&submit(1, 1, 0, &[])).unwrap();
        assert_eq!(
            resposta(&mut c, 4),
            (urb::RET_SUBMIT, 1, 0, vec![1, 2, 3, 4])
        );

        // Entrada no endpoint 1: fica pendente; um cancelamento a tira.
        c.write_all(&submit(2, 1, 1, &[])).unwrap();
        let mut cancelar = Vec::new();
        for campo in [urb::CMD_UNLINK, 3, 0x0001_0001, 0, 0, 2] {
            cancelar.extend_from_slice(&campo.to_be_bytes());
        }
        cancelar.extend_from_slice(&[0; 24]);
        c.write_all(&cancelar).unwrap();
        let (comando, seq, situacao, _) = resposta(&mut c, 0);
        assert_eq!(
            (comando, seq, situacao),
            (urb::RET_UNLINK, 3, urb::CANCELADA)
        );

        // Outra entrada pendente, liberada por uma saída: chegam as duas
        // respostas, a da saída primeiro.
        c.write_all(&submit(4, 1, 1, &[])).unwrap();
        c.write_all(&submit(5, 0, 1, &[1])).unwrap();
        assert_eq!(resposta(&mut c, 0), (urb::RET_SUBMIT, 5, 0, vec![]));
        assert_eq!(resposta(&mut c, 2), (urb::RET_SUBMIT, 4, 0, vec![9, 9]));

        drop(c);
        assert!(servidor.join().unwrap());
    }

    #[test]
    fn a_lista_responde_e_fecha_e_busid_errado_e_recusado() {
        let escuta = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let endereco = escuta.local_addr().unwrap();
        let servidor = thread::spawn(move || {
            let mut aparelho = Teste {
                liberado: false,
                desconectou: false,
            };
            let mut vezes = 0;
            servir(&escuta, &mut aparelho, || {
                vezes += 1;
                vezes <= 2
            })
            .unwrap();
        });

        let mut c = TcpStream::connect(endereco).unwrap();
        c.write_all(&[0x01, 0x11, 0x80, 0x05, 0, 0, 0, 0]).unwrap();
        let mut lista = Vec::new();
        c.read_to_end(&mut lista).unwrap();
        assert_eq!(lista.len(), 8 + 4 + 312 + 4);
        assert_eq!(lista[8..12], [0, 0, 0, 1]);

        let mut c = TcpStream::connect(endereco).unwrap();
        let mut importar = vec![0x01, 0x11, 0x80, 0x03, 0, 0, 0, 0];
        importar.extend_from_slice(&[b'9'; 1]);
        importar.extend_from_slice(&[0; 31]);
        c.write_all(&importar).unwrap();
        let mut recusa = Vec::new();
        c.read_to_end(&mut recusa).unwrap();
        assert_eq!(recusa, [0x01, 0x11, 0x00, 0x03, 0, 0, 0, 1]);
        servidor.join().unwrap();
    }
}
