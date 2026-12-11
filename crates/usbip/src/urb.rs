//! Fase de transferências: pedidos de envio e de cancelamento, e as
//! respostas.
//!
//! Cada mensagem tem um cabeçalho de 48 bytes. Os 20 primeiros são comuns:
//! comando, número de sequência, `devid`, direção (0 saída, 1 entrada) e
//! número do endpoint. Os 28 seguintes dependem do comando. Depois vêm os
//! dados e, nas transferências isócronas, um descritor de 16 bytes por
//! pacote.

use std::io::{self, Read, Write};

use crate::{LerNumeros, invalido};

/// Pedido de envio de uma transferência.
pub const CMD_SUBMIT: u32 = 1;
/// Pedido de cancelamento de uma transferência.
pub const CMD_UNLINK: u32 = 2;
/// Resposta a um envio.
pub const RET_SUBMIT: u32 = 3;
/// Resposta a um cancelamento.
pub const RET_UNLINK: u32 = 4;

/// Tamanho do cabeçalho de toda mensagem desta fase.
pub const TAMANHO_DO_CABECALHO: usize = 48;
/// Tamanho do descritor de um pacote isócrono.
pub const TAMANHO_DO_PACOTE_ISO: usize = 16;

/// Situação de uma transferência cancelada (`-ECONNRESET` do Linux).
pub const CANCELADA: i32 = -104;
/// Situação de um endpoint que recusou o pedido (`-EPIPE`, "stall").
pub const RECUSADA: i32 = -32;

/// Maior transferência aceita. O DualSense não passa de alguns KB; o limite
/// só protege contra lixo na conexão.
const MAIOR_TRANSFERENCIA: u32 = 1 << 20;
/// Maior número de pacotes isócronos numa transferência.
const MAIS_PACOTES: u32 = 1024;
/// Valor de `number_of_packets` que diz "não é isócrona", além do zero.
const SEM_PACOTES: u32 = 0xFFFF_FFFF;

/// Para onde vão os dados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direcao {
    /// Do cliente para o aparelho (OUT).
    Saida,
    /// Do aparelho para o cliente (IN).
    Entrada,
}

/// Descritor de um pacote isócrono.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PacoteIso {
    /// Onde o pacote começa no buffer da transferência.
    pub deslocamento: u32,
    /// Tamanho pedido.
    pub tamanho: u32,
    /// Tamanho de fato transferido (na resposta).
    pub tamanho_real: u32,
    /// Situação do pacote (na resposta); zero é sucesso.
    pub situacao: i32,
}

/// Um pedido de envio (`CMD_SUBMIT`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envio {
    /// Número de sequência, repetido na resposta.
    pub sequencia: u32,
    /// Aparelho ([`crate::operacao::Aparelho::devid`]).
    pub devid: u32,
    /// Direção dos dados.
    pub direcao: Direcao,
    /// Número do endpoint, sem o bit de direção; 0 é o de controle.
    pub endpoint: u32,
    /// `transfer_flags` do Linux, repassados como vieram.
    pub bandeiras: u32,
    /// Tamanho do buffer: os dados que vêm (saída) ou o máximo pedido
    /// (entrada).
    pub tamanho: u32,
    /// Quadro inicial, nas isócronas.
    pub quadro_inicial: i32,
    /// Intervalo do endpoint.
    pub intervalo: i32,
    /// Pacote de configuração de 8 bytes; só vale no endpoint 0.
    pub setup: [u8; 8],
    /// Os dados, nas transferências de saída.
    pub dados: Vec<u8>,
    /// Os pacotes, se a transferência é isócrona.
    pub pacotes: Option<Vec<PacoteIso>>,
}

/// Uma mensagem do cliente nesta fase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Comando {
    /// Uma transferência.
    Envio(Envio),
    /// Cancelar a transferência com a sequência `alvo`.
    Cancelamento {
        /// Número de sequência deste pedido.
        sequencia: u32,
        /// Aparelho.
        devid: u32,
        /// Sequência da transferência a cancelar.
        alvo: u32,
    },
}

/// Lê uma mensagem do cliente. `Ok(None)` quando a conexão fecha entre uma
/// mensagem e outra.
///
/// # Errors
///
/// Falha de leitura no meio de uma mensagem, ou mensagem fora do protocolo.
pub fn ler_comando<R: Read + ?Sized>(r: &mut R) -> io::Result<Option<Comando>> {
    let mut primeiro = [0u8; 4];
    match r.read(&mut primeiro[..1])? {
        0 => return Ok(None),
        _ => r.read_exact(&mut primeiro[1..])?,
    }
    let comando = u32::from_be_bytes(primeiro);
    let sequencia = r.ler_u32()?;
    let devid = r.ler_u32()?;
    let direcao = match r.ler_u32()? {
        0 => Direcao::Saida,
        1 => Direcao::Entrada,
        outra => return Err(invalido(format!("direção {outra} desconhecida"))),
    };
    let endpoint = r.ler_u32()?;
    match comando {
        CMD_SUBMIT => {
            let bandeiras = r.ler_u32()?;
            let tamanho = r.ler_u32()?;
            let quadro_inicial = r.ler_i32()?;
            let pacotes = r.ler_u32()?;
            let intervalo = r.ler_i32()?;
            let setup = r.ler_bytes::<8>()?;
            if tamanho > MAIOR_TRANSFERENCIA {
                return Err(invalido(format!("transferência de {tamanho} bytes")));
            }
            let dados = if direcao == Direcao::Saida {
                let mut dados = vec![0u8; tamanho as usize];
                r.read_exact(&mut dados)?;
                dados
            } else {
                Vec::new()
            };
            let pacotes = match pacotes {
                0 | SEM_PACOTES => None,
                n if n > MAIS_PACOTES => {
                    return Err(invalido(format!("{n} pacotes isócronos")));
                }
                n => Some(ler_pacotes(r, n)?),
            };
            Ok(Some(Comando::Envio(Envio {
                sequencia,
                devid,
                direcao,
                endpoint,
                bandeiras,
                tamanho,
                quadro_inicial,
                intervalo,
                setup,
                dados,
                pacotes,
            })))
        }
        CMD_UNLINK => {
            let alvo = r.ler_u32()?;
            let _resto = r.ler_bytes::<24>()?;
            Ok(Some(Comando::Cancelamento {
                sequencia,
                devid,
                alvo,
            }))
        }
        outro => Err(invalido(format!("comando {outro} desconhecido"))),
    }
}

fn ler_pacotes<R: Read + ?Sized>(r: &mut R, n: u32) -> io::Result<Vec<PacoteIso>> {
    (0..n)
        .map(|_| {
            Ok(PacoteIso {
                deslocamento: r.ler_u32()?,
                tamanho: r.ler_u32()?,
                tamanho_real: r.ler_u32()?,
                situacao: r.ler_i32()?,
            })
        })
        .collect()
}

/// A resposta a um envio (`RET_SUBMIT`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resposta {
    /// Sequência do envio respondido.
    pub sequencia: u32,
    /// Direção do envio respondido: só nas de entrada vão dados.
    pub direcao: Direcao,
    /// Situação; zero é sucesso ([`RECUSADA`], [`CANCELADA`]).
    pub situacao: i32,
    /// Bytes de fato transferidos. Na entrada, os dados que vão juntos.
    pub tamanho_real: u32,
    /// Quadro inicial, nas isócronas.
    pub quadro_inicial: i32,
    /// Os pacotes, se a transferência é isócrona, com o tamanho real e a
    /// situação de cada um.
    pub pacotes: Option<Vec<PacoteIso>>,
    /// Os dados, nas de entrada. Nas isócronas, os pacotes vão colados, na
    /// ordem, sem os buracos: quem recebe recoloca cada um no deslocamento.
    pub dados: Vec<u8>,
}

impl Resposta {
    /// Resposta de sucesso a um envio de entrada, com os dados.
    #[must_use]
    pub fn com_dados(envio: &Envio, dados: Vec<u8>) -> Self {
        Self {
            sequencia: envio.sequencia,
            direcao: envio.direcao,
            situacao: 0,
            tamanho_real: u32::try_from(dados.len()).unwrap_or(u32::MAX),
            quadro_inicial: 0,
            pacotes: None,
            dados,
        }
    }

    /// Resposta de sucesso a um envio de saída: tudo foi aceito.
    #[must_use]
    pub fn aceita(envio: &Envio) -> Self {
        Self {
            sequencia: envio.sequencia,
            direcao: envio.direcao,
            situacao: 0,
            tamanho_real: if envio.direcao == Direcao::Saida {
                envio.tamanho
            } else {
                0
            },
            quadro_inicial: 0,
            pacotes: None,
            dados: Vec::new(),
        }
    }

    /// Resposta de recusa ("stall"), sem dados.
    #[must_use]
    pub fn recusada(envio: &Envio) -> Self {
        Self {
            situacao: RECUSADA,
            tamanho_real: 0,
            ..Self::aceita(envio)
        }
    }
}

fn escrever_comum<W: Write + ?Sized>(w: &mut W, comando: u32, sequencia: u32) -> io::Result<()> {
    w.write_all(&comando.to_be_bytes())?;
    w.write_all(&sequencia.to_be_bytes())?;
    // devid, direção e endpoint vão zerados nas respostas.
    w.write_all(&[0u8; 12])
}

/// Escreve a resposta a um envio.
///
/// # Errors
///
/// Falha de escrita, ou dados que não batem com o tamanho real.
pub fn escrever_resposta<W: Write + ?Sized>(w: &mut W, resposta: &Resposta) -> io::Result<()> {
    let entrada = resposta.direcao == Direcao::Entrada;
    if entrada && resposta.dados.len() != resposta.tamanho_real as usize {
        return Err(invalido(
            "os dados da resposta não batem com o tamanho real",
        ));
    }
    let mut mensagem = Vec::with_capacity(TAMANHO_DO_CABECALHO + resposta.dados.len());
    escrever_comum(&mut mensagem, RET_SUBMIT, resposta.sequencia)?;
    mensagem.extend_from_slice(&resposta.situacao.to_be_bytes());
    mensagem.extend_from_slice(&resposta.tamanho_real.to_be_bytes());
    mensagem.extend_from_slice(&resposta.quadro_inicial.to_be_bytes());
    let (pacotes, erros) = match &resposta.pacotes {
        Some(p) => (
            u32::try_from(p.len()).map_err(|_| invalido("pacotes demais"))?,
            p.iter().filter(|p| p.situacao != 0).count(),
        ),
        None => (SEM_PACOTES, 0),
    };
    mensagem.extend_from_slice(&pacotes.to_be_bytes());
    mensagem.extend_from_slice(&u32::try_from(erros).unwrap_or(u32::MAX).to_be_bytes());
    mensagem.extend_from_slice(&[0u8; 8]);
    if entrada {
        mensagem.extend_from_slice(&resposta.dados);
    }
    for p in resposta.pacotes.iter().flatten() {
        mensagem.extend_from_slice(&p.deslocamento.to_be_bytes());
        mensagem.extend_from_slice(&p.tamanho.to_be_bytes());
        mensagem.extend_from_slice(&p.tamanho_real.to_be_bytes());
        mensagem.extend_from_slice(&p.situacao.to_be_bytes());
    }
    w.write_all(&mensagem)
}

/// Escreve a resposta a um cancelamento. `cancelou` diz se a transferência
/// ainda estava pendente e foi cancelada; se já tinha sido respondida, a
/// situação vai zero.
///
/// # Errors
///
/// Falha de escrita.
pub fn escrever_cancelamento<W: Write + ?Sized>(
    w: &mut W,
    sequencia: u32,
    cancelou: bool,
) -> io::Result<()> {
    let mut mensagem = Vec::with_capacity(TAMANHO_DO_CABECALHO);
    escrever_comum(&mut mensagem, RET_UNLINK, sequencia)?;
    let situacao = if cancelou { CANCELADA } else { 0 };
    mensagem.extend_from_slice(&situacao.to_be_bytes());
    mensagem.extend_from_slice(&[0u8; 24]);
    w.write_all(&mensagem)
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Cabeçalho de `CMD_SUBMIT` montado à mão, campo a campo.
    fn submit(direcao: u32, endpoint: u32, tamanho: u32, pacotes: u32, setup: [u8; 8]) -> Vec<u8> {
        let mut m = Vec::new();
        for campo in [
            CMD_SUBMIT,
            7,
            0x0001_0002,
            direcao,
            endpoint,
            0x200,
            tamanho,
            0,
            pacotes,
            4,
        ] {
            m.extend_from_slice(&campo.to_be_bytes());
        }
        m.extend_from_slice(&setup);
        assert_eq!(m.len(), TAMANHO_DO_CABECALHO);
        m
    }

    #[test]
    fn le_um_pedido_de_controle_de_entrada() {
        // GET_DESCRIPTOR do aparelho, 18 bytes.
        let setup = [0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x12, 0x00];
        let m = submit(1, 0, 18, 0, setup);
        let Some(Comando::Envio(e)) = ler_comando(&mut &m[..]).unwrap() else {
            panic!("não leu o envio");
        };
        assert_eq!(e.sequencia, 7);
        assert_eq!(e.devid, 0x0001_0002);
        assert_eq!(e.direcao, Direcao::Entrada);
        assert_eq!(e.endpoint, 0);
        assert_eq!(e.bandeiras, 0x200);
        assert_eq!(e.tamanho, 18);
        assert_eq!(e.intervalo, 4);
        assert_eq!(e.setup, setup);
        assert!(e.dados.is_empty());
        assert_eq!(e.pacotes, None);
    }

    #[test]
    fn le_os_dados_e_os_pacotes_de_uma_isocrona_de_saida() {
        let mut m = submit(0, 1, 6, 2, [0; 8]);
        m.extend_from_slice(&[1, 2, 3, 4, 5, 6]);
        for campo in [0u32, 3, 0, 0, 3, 3, 0, 0] {
            m.extend_from_slice(&campo.to_be_bytes());
        }
        let Some(Comando::Envio(e)) = ler_comando(&mut &m[..]).unwrap() else {
            panic!("não leu o envio");
        };
        assert_eq!(e.direcao, Direcao::Saida);
        assert_eq!(e.dados, [1, 2, 3, 4, 5, 6]);
        let pacotes = e.pacotes.unwrap();
        assert_eq!(pacotes.len(), 2);
        assert_eq!(pacotes[1].deslocamento, 3);
        assert_eq!(pacotes[1].tamanho, 3);
    }

    #[test]
    fn sem_pacotes_vale_zero_ou_todos_os_bits() {
        for valor in [0, 0xFFFF_FFFF] {
            let m = submit(1, 4, 64, valor, [0; 8]);
            let Some(Comando::Envio(e)) = ler_comando(&mut &m[..]).unwrap() else {
                panic!("não leu o envio");
            };
            assert_eq!(e.pacotes, None);
        }
    }

    #[test]
    fn le_o_cancelamento_e_o_fim_da_conexao() {
        let mut m = Vec::new();
        for campo in [CMD_UNLINK, 9, 0x0001_0002, 0, 0, 7] {
            m.extend_from_slice(&campo.to_be_bytes());
        }
        m.extend_from_slice(&[0; 24]);
        assert_eq!(
            ler_comando(&mut &m[..]).unwrap(),
            Some(Comando::Cancelamento {
                sequencia: 9,
                devid: 0x0001_0002,
                alvo: 7
            })
        );
        assert_eq!(ler_comando(&mut &[][..]).unwrap(), None);
    }

    #[test]
    fn recusa_lixo_e_mensagem_cortada() {
        let mut m = submit(1, 0, 8, 0, [0; 8]);
        m[3] = 9;
        assert!(ler_comando(&mut &m[..]).is_err());
        let mut d = submit(1, 0, 8, 0, [0; 8]);
        d[15] = 5;
        assert!(ler_comando(&mut &d[..]).is_err());
        let grande = submit(1, 0, MAIOR_TRANSFERENCIA + 1, 0, [0; 8]);
        assert!(ler_comando(&mut &grande[..]).is_err());
        let cortada = submit(0, 2, 10, 0, [0; 8]);
        assert!(ler_comando(&mut &cortada[..]).is_err());
    }

    #[test]
    fn a_resposta_de_entrada_leva_os_dados_depois_do_cabecalho() {
        let m = submit(1, 0, 18, 0, [0; 8]);
        let Some(Comando::Envio(e)) = ler_comando(&mut &m[..]).unwrap() else {
            panic!("não leu o envio");
        };
        let mut saida = Vec::new();
        escrever_resposta(&mut saida, &Resposta::com_dados(&e, vec![0xAA; 18])).unwrap();
        assert_eq!(saida.len(), TAMANHO_DO_CABECALHO + 18);
        assert_eq!(saida[..8], [0, 0, 0, 3, 0, 0, 0, 7]);
        assert_eq!(saida[8..20], [0; 12]);
        assert_eq!(saida[20..24], [0, 0, 0, 0]);
        assert_eq!(saida[24..28], [0, 0, 0, 18]);
        assert_eq!(saida[32..36], [0xFF; 4]);
        assert_eq!(saida[48..], [0xAA; 18]);
    }

    #[test]
    fn a_resposta_de_saida_nao_leva_dados_e_a_recusa_leva_epipe() {
        let mut m = submit(0, 3, 4, 0, [0; 8]);
        m.extend_from_slice(&[9; 4]);
        let Some(Comando::Envio(e)) = ler_comando(&mut &m[..]).unwrap() else {
            panic!("não leu o envio");
        };
        let mut saida = Vec::new();
        escrever_resposta(&mut saida, &Resposta::aceita(&e)).unwrap();
        assert_eq!(saida.len(), TAMANHO_DO_CABECALHO);
        assert_eq!(saida[24..28], [0, 0, 0, 4]);
        let mut recusa = Vec::new();
        escrever_resposta(&mut recusa, &Resposta::recusada(&e)).unwrap();
        assert_eq!(recusa[20..24], RECUSADA.to_be_bytes());
        assert_eq!(recusa[24..28], [0; 4]);
    }

    #[test]
    fn a_isocrona_de_entrada_leva_os_dados_colados_e_os_descritores() {
        let resposta = Resposta {
            sequencia: 1,
            direcao: Direcao::Entrada,
            situacao: 0,
            tamanho_real: 5,
            quadro_inicial: 100,
            pacotes: Some(vec![
                PacoteIso {
                    deslocamento: 0,
                    tamanho: 4,
                    tamanho_real: 2,
                    situacao: 0,
                },
                PacoteIso {
                    deslocamento: 4,
                    tamanho: 4,
                    tamanho_real: 3,
                    situacao: -18,
                },
            ]),
            dados: vec![1, 2, 3, 4, 5],
        };
        let mut saida = Vec::new();
        escrever_resposta(&mut saida, &resposta).unwrap();
        assert_eq!(
            saida.len(),
            TAMANHO_DO_CABECALHO + 5 + 2 * TAMANHO_DO_PACOTE_ISO
        );
        assert_eq!(saida[28..32], 100i32.to_be_bytes());
        assert_eq!(saida[32..36], [0, 0, 0, 2]);
        // Um pacote com erro.
        assert_eq!(saida[36..40], [0, 0, 0, 1]);
        assert_eq!(saida[48..53], [1, 2, 3, 4, 5]);
        assert_eq!(saida[53 + 16..53 + 20], [0, 0, 0, 4]);
        assert_eq!(saida[53 + 28..53 + 32], (-18i32).to_be_bytes());
    }

    #[test]
    fn dados_que_nao_batem_com_o_tamanho_sao_recusados() {
        let resposta = Resposta {
            sequencia: 1,
            direcao: Direcao::Entrada,
            situacao: 0,
            tamanho_real: 4,
            quadro_inicial: 0,
            pacotes: None,
            dados: vec![1],
        };
        assert!(escrever_resposta(&mut Vec::new(), &resposta).is_err());
    }

    #[test]
    fn o_cancelamento_responde_econnreset_ou_zero() {
        let mut saida = Vec::new();
        escrever_cancelamento(&mut saida, 9, true).unwrap();
        assert_eq!(saida.len(), TAMANHO_DO_CABECALHO);
        assert_eq!(saida[..8], [0, 0, 0, 4, 0, 0, 0, 9]);
        assert_eq!(saida[20..24], CANCELADA.to_be_bytes());
        let mut tarde = Vec::new();
        escrever_cancelamento(&mut tarde, 9, false).unwrap();
        assert_eq!(tarde[20..24], [0; 4]);
    }
}
