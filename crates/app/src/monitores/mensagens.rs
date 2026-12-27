//! O que o trabalho dos monitores ([`super::trabalho`]) diz à tela e ao aviso
//! por cima do jogo, e o que eles pedem de volta, no formato do canal
//! ([`crate::canal`]).
//!
//! As cenas vão no mesmo texto do arquivo delas. Ao aviso vão textos prontos:
//! ele só desenha, sem saber de cena, de idioma nem de monitor.

use crate::canal::{Erro, Escritor, Leitor};

use super::cenas::{Cenas, Imagem, Lado, Modo};
use super::computador::{Computador, Saida, Tela};

/// Tudo o que a tela mostra.
#[derive(Debug, Clone, PartialEq)]
pub struct Situacao {
    /// As cenas.
    pub cenas: Cenas,
    /// Os monitores e as saídas de som.
    pub computador: Computador,
    /// A cena de agora.
    pub agora: Option<u32>,
    /// Há uma pergunta aberta: o ✕ e o ○ do controle são dela.
    pub perguntando: bool,
    /// Já houve uma TV neste computador. Sem nunca ter visto uma, a tela não
    /// mostra as cenas que dependem dela.
    pub tv_vista: bool,
}

/// O que a tela pede.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DaTela {
    /// Ir para esta cena.
    Ir(u32),
    /// As cenas, como a pessoa as deixou.
    Guardar(Cenas),
    /// A tela dos monitores está à vista: vale acompanhar o que é ligado e
    /// desligado.
    Olhar(bool),
    /// Uma tecla do teclado, com a pergunta aberta e a janela em foco.
    NaPergunta(NaPergunta),
}

/// O que se faz na pergunta, pelo controle ou pelo teclado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NaPergunta {
    /// Leva o foco para ficar (`true`) ou para voltar (`false`).
    Focar(bool),
    /// Aperta o botão em foco.
    Escolher,
    /// Volta, esteja o foco onde estiver.
    Voltar,
}

/// O que o aviso por cima do jogo mostra. Um de cada vez.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoAviso {
    /// O gesto em andamento.
    Faixa(Faixa),
    /// A imagem chegou?
    Pergunta(Pergunta),
    /// Como acabou. Some sozinho.
    Recado(Recado),
}

/// A faixa do gesto, no pé da tela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Faixa {
    /// O que vai acontecer.
    pub titulo: String,
    /// Como desistir.
    pub cancelar: String,
    /// Quanto falta segurar, em milissegundos. `None`: segurar não leva a
    /// lugar nenhum.
    pub falta_ms: Option<u32>,
    /// Um cartão por lado do direcional que tem cena.
    pub cartoes: Vec<Cartao>,
}

/// Uma cena na faixa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cartao {
    /// O nome da cena.
    pub nome: String,
    /// Uma linha sobre ela.
    pub detalhe: String,
    /// O lado do direcional.
    pub lado: Lado,
    /// Onde ela põe a imagem.
    pub imagem: Imagem,
    /// Dá para ir a ela.
    pub da_para_ir: bool,
    /// É a que está sendo segurada.
    pub alvo: bool,
    /// Qual das cenas deste lado, contando do zero, e quantas há.
    pub vez: (u8, u8),
}

/// A pergunta, com a contagem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pergunta {
    /// "Ficar na cena Sofá?"
    pub titulo: String,
    /// O que acontece sem resposta.
    pub detalhe: String,
    /// O texto do botão que aceita a troca.
    pub ficar: String,
    /// O texto do que a cancela.
    pub voltar: String,
    /// Quanto falta, em milissegundos.
    pub falta_ms: u32,
    /// O foco está em ficar. Senão, está em voltar, onde ele nasce.
    pub foco_em_ficar: bool,
}

/// Um recado curto, no alto da tela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recado {
    /// O texto.
    pub texto: String,
    /// Deu certo.
    pub bom: bool,
}

const LADOS: [Lado; 4] = Lado::TODOS;
const IMAGENS: [Imagem; 4] = Imagem::TODAS;

fn por_na_lista<T: PartialEq>(e: &mut Escritor, lista: &[T], valor: &T) {
    let posicao = lista.iter().position(|este| este == valor).unwrap_or(0);
    e.u8(u8::try_from(posicao).unwrap_or(0));
}

fn ler_da_lista<T: Copy>(l: &mut Leitor<'_>, lista: &[T], nome: &'static str) -> Result<T, Erro> {
    lista
        .get(usize::from(l.u8()?))
        .copied()
        .ok_or(Erro::Invalida(nome))
}

fn por_opcional(e: &mut Escritor, valor: Option<u32>) {
    e.booleano(valor.is_some());
    e.u32(valor.unwrap_or(0));
}

fn ler_opcional(l: &mut Leitor<'_>) -> Result<Option<u32>, Erro> {
    let tem = l.booleano()?;
    let valor = l.u32()?;
    Ok(tem.then_some(valor))
}

fn por_quantos(e: &mut Escritor, quantos: usize) {
    e.u16(u16::try_from(quantos).unwrap_or(u16::MAX));
}

fn ler_varios<T>(
    l: &mut Leitor<'_>,
    mut um: impl FnMut(&mut Leitor<'_>) -> Result<T, Erro>,
) -> Result<Vec<T>, Erro> {
    let quantos = l.u16()?;
    (0..quantos).map(|_| um(l)).collect()
}

fn por_modo(e: &mut Escritor, modo: Modo) {
    e.u32(modo.largura);
    e.u32(modo.altura);
    e.u32(modo.hz);
}

fn ler_modo(l: &mut Leitor<'_>) -> Result<Modo, Erro> {
    Ok(Modo {
        largura: l.u32()?,
        altura: l.u32()?,
        hz: l.u32()?,
    })
}

fn por_cenas(e: &mut Escritor, cenas: &Cenas) {
    e.texto(&cenas.para_texto());
}

fn ler_cenas(l: &mut Leitor<'_>) -> Result<Cenas, Erro> {
    Cenas::de_texto(l.texto()?).ok_or(Erro::Invalida("cenas"))
}

fn por_tela(e: &mut Escritor, tela: &Tela) {
    e.texto(&tela.id);
    e.texto(&tela.nome);
    por_opcional(e, tela.polegadas);
    e.booleano(tela.interna);
    e.booleano(tela.ativa);
    e.booleano(tela.espelhada);
    e.booleano(tela.modo.is_some());
    if let Some(modo) = tela.modo {
        por_modo(e, modo);
    }
    por_quantos(e, tela.modos.len());
    for modo in &tela.modos {
        por_modo(e, *modo);
    }
    e.u8(match tela.hdr {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    });
}

fn ler_tela(l: &mut Leitor<'_>) -> Result<Tela, Erro> {
    Ok(Tela {
        id: l.texto()?.to_owned(),
        nome: l.texto()?.to_owned(),
        polegadas: ler_opcional(l)?,
        interna: l.booleano()?,
        ativa: l.booleano()?,
        espelhada: l.booleano()?,
        modo: if l.booleano()? {
            Some(ler_modo(l)?)
        } else {
            None
        },
        modos: ler_varios(l, ler_modo)?,
        hdr: match l.u8()? {
            0 => None,
            1 => Some(false),
            2 => Some(true),
            _ => return Err(Erro::Invalida("HDR")),
        },
    })
}

impl Situacao {
    pub(crate) fn escrever(&self, e: &mut Escritor) {
        por_cenas(e, &self.cenas);
        por_quantos(e, self.computador.telas.len());
        for tela in &self.computador.telas {
            por_tela(e, tela);
        }
        por_quantos(e, self.computador.saidas.len());
        for saida in &self.computador.saidas {
            e.texto(&saida.id);
            e.texto(&saida.nome);
            e.texto_opcional(saida.do_monitor.as_deref());
        }
        e.texto_opcional(self.computador.saida_em_uso.as_deref());
        por_opcional(e, self.agora);
        e.booleano(self.perguntando);
        e.booleano(self.tv_vista);
    }

    pub(crate) fn ler(l: &mut Leitor<'_>) -> Result<Self, Erro> {
        Ok(Self {
            cenas: ler_cenas(l)?,
            computador: Computador {
                telas: ler_varios(l, ler_tela)?,
                saidas: ler_varios(l, |l| {
                    Ok(Saida {
                        id: l.texto()?.to_owned(),
                        nome: l.texto()?.to_owned(),
                        do_monitor: l.texto_opcional()?,
                    })
                })?,
                saida_em_uso: l.texto_opcional()?,
            },
            agora: ler_opcional(l)?,
            perguntando: l.booleano()?,
            tv_vista: l.booleano()?,
        })
    }
}

impl DaTela {
    pub(crate) fn escrever(&self, e: &mut Escritor) {
        match self {
            Self::Ir(id) => {
                e.u8(1);
                e.u32(*id);
            }
            Self::Guardar(cenas) => {
                e.u8(2);
                por_cenas(e, cenas);
            }
            Self::Olhar(olhar) => {
                e.u8(3);
                e.booleano(*olhar);
            }
            Self::NaPergunta(tecla) => {
                e.u8(4);
                e.u8(match tecla {
                    NaPergunta::Voltar => 0,
                    NaPergunta::Escolher => 1,
                    NaPergunta::Focar(false) => 2,
                    NaPergunta::Focar(true) => 3,
                });
            }
        }
    }

    pub(crate) fn ler(l: &mut Leitor<'_>) -> Result<Self, Erro> {
        match l.u8()? {
            1 => Ok(Self::Ir(l.u32()?)),
            2 => Ok(Self::Guardar(ler_cenas(l)?)),
            3 => Ok(Self::Olhar(l.booleano()?)),
            4 => Ok(Self::NaPergunta(match l.u8()? {
                0 => NaPergunta::Voltar,
                1 => NaPergunta::Escolher,
                2 => NaPergunta::Focar(false),
                3 => NaPergunta::Focar(true),
                _ => return Err(Erro::Invalida("tecla da pergunta")),
            })),
            _ => Err(Erro::Invalida("pedido dos monitores")),
        }
    }
}

impl NoAviso {
    /// O corpo do quadro desta mensagem.
    pub fn para_bytes(&self) -> Vec<u8> {
        let mut e = Escritor::default();
        match self {
            Self::Faixa(faixa) => {
                e.u8(1);
                e.texto(&faixa.titulo);
                e.texto(&faixa.cancelar);
                por_opcional(&mut e, faixa.falta_ms);
                por_quantos(&mut e, faixa.cartoes.len());
                for cartao in &faixa.cartoes {
                    e.texto(&cartao.nome);
                    e.texto(&cartao.detalhe);
                    por_na_lista(&mut e, &LADOS, &cartao.lado);
                    por_na_lista(&mut e, &IMAGENS, &cartao.imagem);
                    e.booleano(cartao.da_para_ir);
                    e.booleano(cartao.alvo);
                    e.u8(cartao.vez.0);
                    e.u8(cartao.vez.1);
                }
            }
            Self::Pergunta(pergunta) => {
                e.u8(2);
                e.texto(&pergunta.titulo);
                e.texto(&pergunta.detalhe);
                e.texto(&pergunta.ficar);
                e.texto(&pergunta.voltar);
                e.u32(pergunta.falta_ms);
                e.booleano(pergunta.foco_em_ficar);
            }
            Self::Recado(recado) => {
                e.u8(3);
                e.texto(&recado.texto);
                e.booleano(recado.bom);
            }
        }
        e.corpo()
    }

    /// A mensagem de um corpo de quadro.
    ///
    /// # Errors
    ///
    /// O corpo não é uma mensagem para o aviso.
    pub fn de_bytes(corpo: &[u8]) -> Result<Self, Erro> {
        let mut l = Leitor::de(corpo);
        let mensagem = match l.u8()? {
            1 => Self::Faixa(Faixa {
                titulo: l.texto()?.to_owned(),
                cancelar: l.texto()?.to_owned(),
                falta_ms: ler_opcional(&mut l)?,
                cartoes: ler_varios(&mut l, |l| {
                    Ok(Cartao {
                        nome: l.texto()?.to_owned(),
                        detalhe: l.texto()?.to_owned(),
                        lado: ler_da_lista(l, &LADOS, "lado")?,
                        imagem: ler_da_lista(l, &IMAGENS, "imagem")?,
                        da_para_ir: l.booleano()?,
                        alvo: l.booleano()?,
                        vez: (l.u8()?, l.u8()?),
                    })
                })?,
            }),
            2 => Self::Pergunta(Pergunta {
                titulo: l.texto()?.to_owned(),
                detalhe: l.texto()?.to_owned(),
                ficar: l.texto()?.to_owned(),
                voltar: l.texto()?.to_owned(),
                falta_ms: l.u32()?,
                foco_em_ficar: l.booleano()?,
            }),
            3 => Self::Recado(Recado {
                texto: l.texto()?.to_owned(),
                bom: l.booleano()?,
            }),
            outro => return Err(Erro::Desconhecida(outro)),
        };
        l.fim()?;
        Ok(mensagem)
    }
}

#[cfg(test)]
pub mod testes {
    use super::*;
    use crate::monitores::cenas::MESA;
    use crate::monitores::computador::testes::mesa_e_tv;

    /// Uma situação com tudo preenchido.
    pub fn situacao() -> Situacao {
        let computador = mesa_e_tv();
        let mut cenas = Cenas::padrao(&computador.mesa_de_agora());
        cenas.nova(MESA);
        Situacao {
            cenas,
            computador,
            agora: Some(MESA),
            perguntando: true,
            tv_vista: true,
        }
    }

    #[test]
    fn o_que_vai_ao_aviso_volta_igual_e_o_estragado_e_recusado() {
        let mensagens = [
            NoAviso::Faixa(Faixa {
                titulo: "Continue segurando".to_owned(),
                cancelar: "solte".to_owned(),
                falta_ms: Some(1700),
                cartoes: vec![Cartao {
                    nome: "Sofá".to_owned(),
                    detalhe: "4K, 120 Hz".to_owned(),
                    lado: Lado::Direita,
                    imagem: Imagem::Igual,
                    da_para_ir: true,
                    alvo: true,
                    vez: (1, 3),
                }],
            }),
            NoAviso::Faixa(Faixa {
                titulo: String::new(),
                cancelar: String::new(),
                falta_ms: None,
                cartoes: Vec::new(),
            }),
            NoAviso::Pergunta(Pergunta {
                titulo: "Ficar?".to_owned(),
                detalhe: "volta".to_owned(),
                ficar: "Ficar".to_owned(),
                voltar: "Voltar".to_owned(),
                falta_ms: 15_000,
                foco_em_ficar: true,
            }),
            NoAviso::Recado(Recado {
                texto: "Imagem na cena Sofá".to_owned(),
                bom: true,
            }),
        ];
        for mensagem in mensagens {
            let bytes = mensagem.para_bytes();
            assert_eq!(NoAviso::de_bytes(&bytes), Ok(mensagem));
            assert!(NoAviso::de_bytes(&bytes[..bytes.len() - 1]).is_err());
        }
        assert_eq!(NoAviso::de_bytes(&[9]), Err(Erro::Desconhecida(9)));
    }
}
