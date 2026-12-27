//! Canal entre o residente e a interface (issue 51).
//!
//! O aplicativo roda em dois processos do mesmo executável. O residente
//! ([`crate::residente`]) fica sempre ligado: fala com o controle, guarda os
//! ajustes e mora na bandeja, sem carregar nada de vídeo. A interface
//! ([`crate::interface`]) só existe enquanto a janela está aberta. Este
//! módulo é o que os dois têm em comum: as mensagens que trocam e o jeito de
//! pô-las num fluxo de bytes.
//!
//! O residente abre a interface como processo filho, e o canal são a entrada
//! e a saída padrão dela. Não há porta nem arquivo: só o residente, que a
//! abriu, fala com ela.
//!
//! Cada mensagem é um quadro: 4 bytes com o tamanho do corpo e depois o
//! corpo, cujo primeiro byte diz qual mensagem é. Os números vão em
//! little-endian. Os ajustes vão no mesmo texto do arquivo
//! ([`Guardados::para_texto`]) e o estado do controle vai como o relatório
//! por USB que o núcleo já sabe ler ([`Entrada::relatorio_usb`]): o canal não
//! inventa um segundo formato para nenhum dos dois.
//!
//! Os dois lados são sempre o mesmo executável. Mesmo assim a primeira
//! mensagem leva a [`VERSAO`] do canal: se o programa foi trocado no disco
//! com o residente rodando, a interface nova percebe e não tenta conversar.

use std::fmt;
use std::io::{self, ErrorKind, Read, Write};
use std::time::Duration;

use ds_nucleo::Transporte;
use ds_nucleo::entrada::{Entrada, TAMANHO_USB, interpretar};

use crate::controle_virtual::Situacao as SituacaoDoVirtual;
use crate::guardados::Guardados;
use crate::idioma::{com, t};
use crate::monitores::mensagens::{DaTela, Situacao};
use crate::sensores::{Leitura, Movimento};
use crate::servico::{Aparelho, Conexao, Estado, Mudanca, SituacaoDoSom};

/// Versão do canal. Muda quando uma mensagem muda de formato.
pub const VERSAO: u16 = 2;
/// Maior corpo aceito num quadro. As mensagens de verdade têm poucos
/// kilobytes; um tamanho acima disso é sinal de fluxo estragado.
const MAIOR_QUADRO: usize = 64 * 1024;
/// Os nomes de aparelho que o `ds-hid` dá, na ordem em que vão pelo canal.
const NOMES_DE_APARELHO: [&str; 2] = ["DualSense", "DualSense Edge"];

/// O que o residente diz à interface.
#[derive(Debug, Clone, PartialEq)]
pub enum ParaAInterface {
    /// A primeira mensagem: tudo de que a interface precisa para começar.
    Ola(Box<Ola>),
    /// O estado do serviço. Com `mudanca`, o serviço avisou que algo mudou;
    /// sem ela, é a resposta a um [`ParaOResidente::Quadro`].
    Estado {
        /// O que mudou, quando foi o serviço que avisou.
        mudanca: Option<Mudanca>,
        /// O estado inteiro.
        estado: Box<Estado>,
    },
    /// Problema ao gravar os ajustes, ou `None` quando a gravação voltou a
    /// dar certo.
    AvisoDosAjustes(Option<String>),
    /// Os monitores, as cenas e a cena de agora. Vem logo depois do
    /// [`ParaAInterface::Ola`] e a cada mudança, onde há o que trocar.
    Monitores(Box<Situacao>),
    /// Trazer a janela para a frente: pediram o aplicativo de novo.
    Mostrar,
    /// Fechar a janela: o aplicativo está encerrando.
    Fechar,
}

/// A primeira mensagem do residente.
#[derive(Debug, Clone, PartialEq)]
pub struct Ola {
    /// Os ajustes como estão agora.
    pub ajustes: Guardados,
    /// Problema ao ler ou gravar os ajustes.
    pub aviso_dos_ajustes: Option<String>,
    /// Problema ao preparar o começo com o sistema.
    pub aviso_do_inicio: Option<String>,
    /// Por que o ícone da bandeja não apareceu. Sem ícone, fechar a janela
    /// encerra o aplicativo.
    pub aviso_da_bandeja: Option<String>,
    /// O estado do serviço neste instante. Os ajustes acima já levam em
    /// conta todos os apertos do botão de mudo contados nele.
    pub estado: Estado,
}

/// Tudo o que a pessoa escolheu, como está na tela, e até onde a interface
/// tinha acompanhado o controle ao montar isso.
///
/// O botão de mudo do controle troca o mudo sem passar pela interface, e uma
/// queda desliga o medidor de voz. O residente e a interface acompanham os
/// dois pelos contadores do estado, cada um no seu tempo. Com os contadores
/// junto, o residente sabe se o que chegou foi montado antes de um aperto ou
/// de uma queda que ele já contou, e não desfaz o que o controle fez.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Escolhido {
    /// Os ajustes que ficam guardados.
    pub ajustes: Guardados,
    /// O medidor de voz, que não fica guardado.
    pub medidor_de_voz: bool,
    /// Apertos do botão de mudo já contados em `ajustes`.
    pub apertos_do_mudo: u32,
    /// Quedas com o medidor ligado já contadas em `medidor_de_voz`.
    pub quedas_com_o_medidor: u32,
}

/// O que a interface diz ao residente.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParaOResidente {
    /// Tudo o que a pessoa escolheu, como está agora na tela. O residente
    /// aplica no controle e guarda.
    Aplicar(Escolhido),
    /// Vibração de teste.
    Vibrar {
        /// Motor esquerdo, de 0 a 255.
        esquerdo: u8,
        /// Motor direito, de 0 a 255.
        direito: u8,
        /// Quanto tempo vibra.
        duracao: Duration,
    },
    /// Zerar os sensores com o controle parado.
    ZerarSensores,
    /// A janela desenhou um quadro: se o estado mudou desde o último que
    /// foi, mande o novo. É assim que as páginas ao vivo se atualizam, sem o
    /// residente precisar saber o que a tela mostra. Quem responde é a
    /// thread que lê a interface, sem acordar o laço do residente.
    Quadro,
    /// A janela está à vista (`true`) ou minimizada (`false`). Minimizada,
    /// as teclas do controle não valem um aviso.
    AVista(bool),
    /// Um pedido da tela dos monitores.
    Monitores(DaTela),
    /// Encerrar o aplicativo inteiro, e não só a janela.
    Encerrar,
}

/// Por que uma mensagem não foi entendida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Erro {
    /// O corpo acabou antes da mensagem.
    Curta,
    /// Sobraram bytes depois da mensagem.
    Sobra,
    /// O primeiro byte não é de nenhuma mensagem conhecida.
    Desconhecida(u8),
    /// Um campo veio com um valor que não existe.
    Invalida(&'static str),
    /// O outro lado fala outra versão do canal.
    OutraVersao(u16),
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let t = t();
        match self {
            Self::Curta => f.write_str(t.erro_msg_curta),
            Self::Sobra => f.write_str(t.erro_msg_sobra),
            Self::Desconhecida(tipo) => f.write_str(&com(t.erro_msg_desconhecida, &[tipo])),
            Self::Invalida(campo) => f.write_str(&com(t.erro_msg_invalida, &[campo])),
            Self::OutraVersao(versao) => f.write_str(&com(t.erro_outra_versao, &[versao, &VERSAO])),
        }
    }
}

impl std::error::Error for Erro {}

impl From<Erro> for io::Error {
    fn from(erro: Erro) -> Self {
        Self::new(ErrorKind::InvalidData, erro)
    }
}

/// Escreve um quadro inteiro, de uma vez, e o empurra para o outro lado.
///
/// # Errors
///
/// O outro lado fechou, ou o corpo passa do tamanho aceito.
pub fn escrever(saida: &mut impl Write, corpo: &[u8]) -> io::Result<()> {
    let tamanho = u32::try_from(corpo.len())
        .ok()
        .filter(|_| corpo.len() <= MAIOR_QUADRO)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "mensagem grande demais"))?;
    let mut quadro = Vec::with_capacity(4 + corpo.len());
    quadro.extend_from_slice(&tamanho.to_le_bytes());
    quadro.extend_from_slice(corpo);
    saida.write_all(&quadro)?;
    saida.flush()
}

/// Lê o próximo quadro. `None` quando o outro lado fechou entre dois quadros.
///
/// # Errors
///
/// O fluxo acabou no meio de um quadro, ou o tamanho não faz sentido.
pub fn ler(entrada: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut tamanho = [0u8; 4];
    let mut lidos = 0;
    while let Some(falta) = tamanho.get_mut(lidos..).filter(|falta| !falta.is_empty()) {
        match entrada.read(falta) {
            Ok(0) if lidos == 0 => return Ok(None),
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => lidos += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    let tamanho = usize::try_from(u32::from_le_bytes(tamanho)).unwrap_or(usize::MAX);
    if tamanho > MAIOR_QUADRO {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "tamanho de mensagem sem sentido",
        ));
    }
    let mut corpo = vec![0u8; tamanho];
    entrada.read_exact(&mut corpo)?;
    Ok(Some(corpo))
}

// Primeiro byte de cada mensagem do residente.
const OLA: u8 = 1;
const ESTADO: u8 = 2;
const AVISO_DOS_AJUSTES: u8 = 3;
const MOSTRAR: u8 = 4;
const FECHAR: u8 = 5;
const MONITORES: u8 = 6;

// Primeiro byte de cada mensagem da interface.
const APLICAR: u8 = 1;
const VIBRAR: u8 = 2;
const ZERAR_SENSORES: u8 = 3;
const QUADRO: u8 = 4;
const A_VISTA: u8 = 5;
const ENCERRAR: u8 = 6;
const DOS_MONITORES: u8 = 7;

impl ParaAInterface {
    /// O corpo do quadro desta mensagem.
    pub fn para_bytes(&self) -> Vec<u8> {
        let mut e = Escritor::default();
        match self {
            Self::Ola(ola) => {
                e.u8(OLA);
                e.u16(VERSAO);
                e.texto(&ola.ajustes.para_texto());
                e.texto_opcional(ola.aviso_dos_ajustes.as_deref());
                e.texto_opcional(ola.aviso_do_inicio.as_deref());
                e.texto_opcional(ola.aviso_da_bandeja.as_deref());
                e.estado(&ola.estado);
            }
            Self::Estado { mudanca, estado } => {
                e.u8(ESTADO);
                e.u8(match mudanca {
                    None => 0,
                    Some(Mudanca::Teclas) => 1,
                    Some(Mudanca::Situacao) => 2,
                });
                e.estado(estado);
            }
            Self::AvisoDosAjustes(aviso) => {
                e.u8(AVISO_DOS_AJUSTES);
                e.texto_opcional(aviso.as_deref());
            }
            Self::Monitores(situacao) => {
                e.u8(MONITORES);
                situacao.escrever(&mut e);
            }
            Self::Mostrar => e.u8(MOSTRAR),
            Self::Fechar => e.u8(FECHAR),
        }
        e.0
    }

    /// A mensagem de um corpo de quadro.
    ///
    /// # Errors
    ///
    /// O corpo não é uma mensagem do residente nesta versão do canal.
    pub fn de_bytes(corpo: &[u8]) -> Result<Self, Erro> {
        let mut l = Leitor(corpo);
        let mensagem = match l.u8()? {
            OLA => {
                // A versão vem antes de tudo: o resto só vale se for a mesma.
                let versao = l.u16()?;
                if versao != VERSAO {
                    return Err(Erro::OutraVersao(versao));
                }
                Self::Ola(Box::new(Ola {
                    ajustes: Guardados::de_texto(l.texto()?),
                    aviso_dos_ajustes: l.texto_opcional()?,
                    aviso_do_inicio: l.texto_opcional()?,
                    aviso_da_bandeja: l.texto_opcional()?,
                    estado: l.estado()?,
                }))
            }
            ESTADO => Self::Estado {
                mudanca: match l.u8()? {
                    0 => None,
                    1 => Some(Mudanca::Teclas),
                    2 => Some(Mudanca::Situacao),
                    _ => return Err(Erro::Invalida("mudança")),
                },
                estado: Box::new(l.estado()?),
            },
            AVISO_DOS_AJUSTES => Self::AvisoDosAjustes(l.texto_opcional()?),
            MONITORES => Self::Monitores(Box::new(Situacao::ler(&mut l)?)),
            MOSTRAR => Self::Mostrar,
            FECHAR => Self::Fechar,
            outro => return Err(Erro::Desconhecida(outro)),
        };
        l.fim()?;
        Ok(mensagem)
    }
}

impl ParaOResidente {
    /// O corpo do quadro desta mensagem.
    pub fn para_bytes(&self) -> Vec<u8> {
        let mut e = Escritor::default();
        match self {
            Self::Aplicar(escolhido) => {
                e.u8(APLICAR);
                e.booleano(escolhido.medidor_de_voz);
                e.u32(escolhido.apertos_do_mudo);
                e.u32(escolhido.quedas_com_o_medidor);
                e.texto(&escolhido.ajustes.para_texto());
            }
            Self::Vibrar {
                esquerdo,
                direito,
                duracao,
            } => {
                e.u8(VIBRAR);
                e.u8(*esquerdo);
                e.u8(*direito);
                e.u32(u32::try_from(duracao.as_millis()).unwrap_or(u32::MAX));
            }
            Self::ZerarSensores => e.u8(ZERAR_SENSORES),
            Self::Quadro => e.u8(QUADRO),
            Self::AVista(a_vista) => {
                e.u8(A_VISTA);
                e.booleano(*a_vista);
            }
            Self::Monitores(pedido) => {
                e.u8(DOS_MONITORES);
                pedido.escrever(&mut e);
            }
            Self::Encerrar => e.u8(ENCERRAR),
        }
        e.0
    }

    /// A mensagem de um corpo de quadro.
    ///
    /// # Errors
    ///
    /// O corpo não é uma mensagem da interface.
    pub fn de_bytes(corpo: &[u8]) -> Result<Self, Erro> {
        let mut l = Leitor(corpo);
        let mensagem = match l.u8()? {
            APLICAR => {
                let medidor_de_voz = l.booleano()?;
                let apertos_do_mudo = l.u32()?;
                let quedas_com_o_medidor = l.u32()?;
                Self::Aplicar(Escolhido {
                    ajustes: Guardados::de_texto(l.texto()?),
                    medidor_de_voz,
                    apertos_do_mudo,
                    quedas_com_o_medidor,
                })
            }
            VIBRAR => Self::Vibrar {
                esquerdo: l.u8()?,
                direito: l.u8()?,
                duracao: Duration::from_millis(u64::from(l.u32()?)),
            },
            ZERAR_SENSORES => Self::ZerarSensores,
            QUADRO => Self::Quadro,
            A_VISTA => Self::AVista(l.booleano()?),
            DOS_MONITORES => Self::Monitores(DaTela::ler(&mut l)?),
            ENCERRAR => Self::Encerrar,
            outro => return Err(Erro::Desconhecida(outro)),
        };
        l.fim()?;
        Ok(mensagem)
    }
}

/// Monta o corpo de uma mensagem, campo a campo.
#[derive(Default)]
pub(crate) struct Escritor(Vec<u8>);

impl Escritor {
    /// O corpo, pronto.
    pub(crate) fn corpo(self) -> Vec<u8> {
        self.0
    }

    pub(crate) fn u8(&mut self, valor: u8) {
        self.0.push(valor);
    }

    pub(crate) fn booleano(&mut self, valor: bool) {
        self.u8(u8::from(valor));
    }

    pub(crate) fn u16(&mut self, valor: u16) {
        self.0.extend_from_slice(&valor.to_le_bytes());
    }

    pub(crate) fn u32(&mut self, valor: u32) {
        self.0.extend_from_slice(&valor.to_le_bytes());
    }

    fn f32(&mut self, valor: f32) {
        self.0.extend_from_slice(&valor.to_le_bytes());
    }

    /// Texto com o tamanho na frente. O que passar de 65 535 bytes é cortado
    /// num limite de letra; nenhum texto do aplicativo chega perto disso.
    pub(crate) fn texto(&mut self, texto: &str) {
        let mut fim = texto.len().min(usize::from(u16::MAX));
        while !texto.is_char_boundary(fim) {
            fim -= 1;
        }
        let texto = texto.get(..fim).unwrap_or_default();
        self.u16(u16::try_from(texto.len()).unwrap_or(u16::MAX));
        self.0.extend_from_slice(texto.as_bytes());
    }

    pub(crate) fn texto_opcional(&mut self, texto: Option<&str>) {
        self.booleano(texto.is_some());
        if let Some(texto) = texto {
            self.texto(texto);
        }
    }

    fn estado(&mut self, estado: &Estado) {
        match &estado.conexao {
            Conexao::Procurando => self.u8(0),
            Conexao::Conectado(aparelho) => {
                self.u8(1);
                let nome = NOMES_DE_APARELHO
                    .iter()
                    .position(|nome| *nome == aparelho.nome)
                    .unwrap_or(0);
                self.u8(u8::try_from(nome).unwrap_or(0));
                self.transporte(aparelho.transporte);
                self.booleano(aparelho.firmware.is_some());
                self.u32(aparelho.firmware.unwrap_or(0));
                self.booleano(aparelho.calibrado);
                self.booleano(aparelho.imaginario);
            }
            Conexao::SemHid(motivo) => {
                self.u8(2);
                self.texto(motivo);
            }
        }
        self.booleano(estado.entrada.is_some());
        if let Some(entrada) = &estado.entrada {
            self.transporte(entrada.transporte);
            // O contador vai de 0 a 15; 255 é "não tem".
            self.u8(entrada.contador_do_bluetooth.unwrap_or(u8::MAX));
            self.0.extend_from_slice(&entrada.relatorio_usb());
        }
        self.u32(estado.relatorios_por_segundo);
        self.texto_opcional(estado.ultimo_erro.as_deref());
        self.texto_opcional(estado.aviso_do_mouse.as_deref());
        self.booleano(estado.movimento.is_some());
        if let Some(movimento) = &estado.movimento {
            let numeros = movimento
                .leitura
                .giro
                .into_iter()
                .chain(movimento.leitura.aceleracao)
                .chain(movimento.inclinacao);
            for numero in numeros {
                self.f32(numero);
            }
            self.booleano(movimento.zerando);
        }
        self.u32(estado.apertos_do_mudo);
        match &estado.som_do_pc {
            SituacaoDoSom::Desligado => self.u8(0),
            SituacaoDoSom::Silencio => self.u8(1),
            SituacaoDoSom::Tocando => self.u8(2),
            SituacaoDoSom::Falhou(motivo) => {
                self.u8(3);
                self.texto(motivo);
            }
        }
        self.booleano(estado.voz.is_some());
        self.f32(estado.voz.unwrap_or(0.0));
        self.u32(estado.quedas_com_o_medidor);
        match &estado.controle_para_jogos {
            SituacaoDoVirtual::Desligado => self.u8(0),
            SituacaoDoVirtual::Ligando => self.u8(1),
            SituacaoDoVirtual::Ligado(None) => self.u8(2),
            SituacaoDoVirtual::Ligado(Some(lugar)) => {
                self.u8(3);
                self.u8(*lugar);
            }
            SituacaoDoVirtual::Falhou(motivo) => {
                self.u8(4);
                self.texto(motivo);
            }
        }
    }

    fn transporte(&mut self, transporte: Transporte) {
        self.u8(match transporte {
            Transporte::Usb => 0,
            Transporte::Bluetooth => 1,
        });
    }
}

/// Lê o corpo de uma mensagem, campo a campo, na ordem do [`Escritor`].
pub(crate) struct Leitor<'a>(&'a [u8]);

impl<'a> Leitor<'a> {
    pub(crate) const fn de(corpo: &'a [u8]) -> Self {
        Self(corpo)
    }

    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], Erro> {
        let (inicio, resto) = self.0.split_first_chunk::<N>().ok_or(Erro::Curta)?;
        self.0 = resto;
        Ok(*inicio)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, Erro> {
        self.bytes::<1>().map(|[valor]| valor)
    }

    pub(crate) fn booleano(&mut self) -> Result<bool, Erro> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Erro::Invalida("sim ou não")),
        }
    }

    pub(crate) fn u16(&mut self) -> Result<u16, Erro> {
        self.bytes().map(u16::from_le_bytes)
    }

    pub(crate) fn u32(&mut self) -> Result<u32, Erro> {
        self.bytes().map(u32::from_le_bytes)
    }

    fn f32(&mut self) -> Result<f32, Erro> {
        self.bytes().map(f32::from_le_bytes)
    }

    pub(crate) fn texto(&mut self) -> Result<&'a str, Erro> {
        let tamanho = usize::from(self.u16()?);
        let (texto, resto) = self.0.split_at_checked(tamanho).ok_or(Erro::Curta)?;
        self.0 = resto;
        std::str::from_utf8(texto).map_err(|_| Erro::Invalida("texto"))
    }

    pub(crate) fn texto_opcional(&mut self) -> Result<Option<String>, Erro> {
        if self.booleano()? {
            Ok(Some(self.texto()?.to_owned()))
        } else {
            Ok(None)
        }
    }

    fn transporte(&mut self) -> Result<Transporte, Erro> {
        match self.u8()? {
            0 => Ok(Transporte::Usb),
            1 => Ok(Transporte::Bluetooth),
            _ => Err(Erro::Invalida("transporte")),
        }
    }

    fn estado(&mut self) -> Result<Estado, Erro> {
        let conexao = match self.u8()? {
            0 => Conexao::Procurando,
            1 => {
                let nome = usize::from(self.u8()?);
                let transporte = self.transporte()?;
                let tem_firmware = self.booleano()?;
                let firmware = self.u32()?;
                Conexao::Conectado(Aparelho {
                    nome: NOMES_DE_APARELHO
                        .get(nome)
                        .ok_or(Erro::Invalida("nome do aparelho"))?,
                    transporte,
                    firmware: tem_firmware.then_some(firmware),
                    calibrado: self.booleano()?,
                    imaginario: self.booleano()?,
                })
            }
            2 => Conexao::SemHid(self.texto()?.to_owned()),
            _ => return Err(Erro::Invalida("conexão")),
        };
        let entrada = if self.booleano()? {
            let transporte = self.transporte()?;
            let contador = self.u8()?;
            let relatorio = self.bytes::<TAMANHO_USB>()?;
            let lida = interpretar(&relatorio).map_err(|_| Erro::Invalida("estado do controle"))?;
            Some(Entrada {
                transporte,
                contador_do_bluetooth: (contador != u8::MAX).then_some(contador),
                ..lida
            })
        } else {
            None
        };
        let relatorios_por_segundo = self.u32()?;
        let ultimo_erro = self.texto_opcional()?;
        let aviso_do_mouse = self.texto_opcional()?;
        let movimento = if self.booleano()? {
            Some(Movimento {
                leitura: Leitura {
                    giro: [self.f32()?, self.f32()?, self.f32()?],
                    aceleracao: [self.f32()?, self.f32()?, self.f32()?],
                },
                inclinacao: [self.f32()?, self.f32()?],
                zerando: self.booleano()?,
            })
        } else {
            None
        };
        let apertos_do_mudo = self.u32()?;
        let som_do_pc = match self.u8()? {
            0 => SituacaoDoSom::Desligado,
            1 => SituacaoDoSom::Silencio,
            2 => SituacaoDoSom::Tocando,
            3 => SituacaoDoSom::Falhou(self.texto()?.to_owned()),
            _ => return Err(Erro::Invalida("som do PC")),
        };
        let tem_voz = self.booleano()?;
        let voz = self.f32()?;
        let quedas_com_o_medidor = self.u32()?;
        let controle_para_jogos = match self.u8()? {
            0 => SituacaoDoVirtual::Desligado,
            1 => SituacaoDoVirtual::Ligando,
            2 => SituacaoDoVirtual::Ligado(None),
            3 => SituacaoDoVirtual::Ligado(Some(self.u8()?)),
            4 => SituacaoDoVirtual::Falhou(self.texto()?.to_owned()),
            _ => return Err(Erro::Invalida("controle para jogos")),
        };
        Ok(Estado {
            conexao,
            entrada,
            relatorios_por_segundo,
            ultimo_erro,
            aviso_do_mouse,
            movimento,
            apertos_do_mudo,
            som_do_pc,
            voz: tem_voz.then_some(voz),
            quedas_com_o_medidor,
            controle_para_jogos,
        })
    }

    /// A mensagem acabou junto com o corpo.
    pub(crate) fn fim(&self) -> Result<(), Erro> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Erro::Sobra)
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::controle_virtual::ParaJogos;
    use crate::demonstracao;
    use crate::monitores::mensagens::NaPergunta;
    use crate::monitores::mensagens::testes::situacao;
    use crate::tema::Tema;

    /// Um estado com todos os campos preenchidos e fora do padrão.
    fn estado_cheio() -> Estado {
        let lida = interpretar(&demonstracao::relatorio(3.7)).expect("relatório válido");
        Estado {
            conexao: Conexao::Conectado(Aparelho {
                nome: "DualSense Edge",
                transporte: Transporte::Bluetooth,
                firmware: Some(0x0123_4567),
                calibrado: true,
                imaginario: false,
            }),
            entrada: Some(Entrada {
                transporte: Transporte::Bluetooth,
                contador_do_bluetooth: Some(11),
                ..lida
            }),
            relatorios_por_segundo: 250,
            ultimo_erro: Some("o controle não respondeu".to_owned()),
            aviso_do_mouse: Some("o sistema recusou o ponteiro".to_owned()),
            movimento: Some(Movimento {
                leitura: Leitura {
                    giro: [1.5, -2.25, 300.0],
                    aceleracao: [0.01, 0.98, -0.2],
                },
                inclinacao: [0.3, -0.7],
                zerando: true,
            }),
            apertos_do_mudo: 7,
            som_do_pc: SituacaoDoSom::Falhou("sem saída de som".to_owned()),
            voz: Some(0.42),
            quedas_com_o_medidor: 2,
            controle_para_jogos: SituacaoDoVirtual::Ligado(Some(3)),
        }
    }

    fn ajustes_mexidos() -> Guardados {
        let mut ajustes = Guardados {
            tema: Tema::Ps5,
            leds_de_jogador: 0b1_0101,
            microfone_no_mudo: true,
            para_jogos: ParaJogos::Xbox360,
            mouse_ligado: true,
            ..Guardados::default()
        };
        ajustes.luz.brilho = 37;
        ajustes.som_do_pc.ligado = true;
        ajustes
    }

    fn do_residente() -> Vec<ParaAInterface> {
        let mut estados = vec![Estado::default(), estado_cheio()];
        estados.push(Estado {
            conexao: Conexao::SemHid("o HID do sistema não iniciou".to_owned()),
            controle_para_jogos: SituacaoDoVirtual::Falhou("falta o usbip".to_owned()),
            som_do_pc: SituacaoDoSom::Tocando,
            ..Estado::default()
        });
        let mut mensagens = vec![
            ParaAInterface::Ola(Box::new(Ola {
                ajustes: ajustes_mexidos(),
                aviso_dos_ajustes: Some("não deu para ler os ajustes".to_owned()),
                aviso_do_inicio: Some("o registro recusou".to_owned()),
                aviso_da_bandeja: None,
                estado: estado_cheio(),
            })),
            ParaAInterface::AvisoDosAjustes(None),
            ParaAInterface::AvisoDosAjustes(Some("disco cheio".to_owned())),
            ParaAInterface::Monitores(Box::new(situacao())),
            ParaAInterface::Mostrar,
            ParaAInterface::Fechar,
        ];
        for estado in estados {
            for mudanca in [None, Some(Mudanca::Teclas), Some(Mudanca::Situacao)] {
                mensagens.push(ParaAInterface::Estado {
                    mudanca,
                    estado: Box::new(estado.clone()),
                });
            }
        }
        mensagens
    }

    fn da_interface() -> Vec<ParaOResidente> {
        vec![
            ParaOResidente::Aplicar(Escolhido {
                ajustes: ajustes_mexidos(),
                medidor_de_voz: true,
                apertos_do_mudo: 7,
                quedas_com_o_medidor: u32::MAX,
            }),
            ParaOResidente::Aplicar(Escolhido {
                ajustes: Guardados::default(),
                medidor_de_voz: false,
                apertos_do_mudo: 0,
                quedas_com_o_medidor: 0,
            }),
            ParaOResidente::Vibrar {
                esquerdo: 200,
                direito: 15,
                duracao: Duration::from_millis(350),
            },
            ParaOResidente::ZerarSensores,
            ParaOResidente::Quadro,
            ParaOResidente::AVista(true),
            ParaOResidente::AVista(false),
            ParaOResidente::Monitores(DaTela::Ir(3)),
            ParaOResidente::Monitores(DaTela::Guardar(situacao().cenas)),
            ParaOResidente::Monitores(DaTela::Olhar(true)),
            ParaOResidente::Monitores(DaTela::NaPergunta(NaPergunta::Voltar)),
            ParaOResidente::Monitores(DaTela::NaPergunta(NaPergunta::Escolher)),
            ParaOResidente::Monitores(DaTela::NaPergunta(NaPergunta::Focar(false))),
            ParaOResidente::Monitores(DaTela::NaPergunta(NaPergunta::Focar(true))),
            ParaOResidente::Encerrar,
        ]
    }

    #[test]
    fn cada_mensagem_do_residente_volta_igual() {
        for mensagem in do_residente() {
            assert_eq!(
                ParaAInterface::de_bytes(&mensagem.para_bytes()),
                Ok(mensagem)
            );
        }
    }

    #[test]
    fn cada_mensagem_da_interface_volta_igual() {
        for mensagem in da_interface() {
            assert_eq!(
                ParaOResidente::de_bytes(&mensagem.para_bytes()),
                Ok(mensagem)
            );
        }
    }

    #[test]
    fn os_nomes_de_aparelho_do_hid_passam_pelo_canal() {
        for nome in ["DualSense", "DualSense Edge"] {
            let estado = Estado {
                conexao: Conexao::Conectado(Aparelho {
                    nome,
                    transporte: Transporte::Usb,
                    firmware: None,
                    calibrado: false,
                    imaginario: true,
                }),
                ..Estado::default()
            };
            let mut e = Escritor::default();
            e.estado(&estado);
            assert_eq!(Leitor(&e.0).estado(), Ok(estado));
        }
    }

    #[test]
    fn mensagem_cortada_ou_com_sobra_e_recusada_sem_panico() {
        for mensagem in do_residente() {
            let bytes = mensagem.para_bytes();
            for fim in 0..bytes.len() {
                assert!(ParaAInterface::de_bytes(&bytes[..fim]).is_err(), "{fim}");
            }
            let mut com_sobra = bytes;
            com_sobra.push(0);
            assert_eq!(ParaAInterface::de_bytes(&com_sobra), Err(Erro::Sobra));
        }
        for mensagem in da_interface() {
            let bytes = mensagem.para_bytes();
            for fim in 0..bytes.len() {
                assert!(ParaOResidente::de_bytes(&bytes[..fim]).is_err(), "{fim}");
            }
        }
    }

    #[test]
    fn lixo_no_lugar_da_mensagem_e_recusado_sem_panico() {
        assert_eq!(ParaAInterface::de_bytes(&[]), Err(Erro::Curta));
        assert_eq!(ParaAInterface::de_bytes(&[99]), Err(Erro::Desconhecida(99)));
        assert_eq!(ParaOResidente::de_bytes(&[0]), Err(Erro::Desconhecida(0)));
        // Um fluxo de bytes qualquer: o que importa é não entrar em pânico.
        let mut semente = 0x9E37_79B9_u32;
        for tamanho in 0..400 {
            let lixo: Vec<u8> = (0..tamanho)
                .map(|_| {
                    semente = semente.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (semente >> 24) as u8
                })
                .collect();
            let _ = ParaAInterface::de_bytes(&lixo);
            let _ = ParaOResidente::de_bytes(&lixo);
        }
    }

    #[test]
    fn a_interface_de_outra_versao_percebe_no_ola() {
        let mut bytes = ParaAInterface::Ola(Box::new(Ola {
            ajustes: Guardados::default(),
            aviso_dos_ajustes: None,
            aviso_do_inicio: None,
            aviso_da_bandeja: None,
            estado: Estado::default(),
        }))
        .para_bytes();
        // A versão são os dois bytes depois do tipo. O resto pode ter
        // qualquer formato: não chega a ser lido.
        bytes[1..3].copy_from_slice(&(VERSAO + 1).to_le_bytes());
        bytes.truncate(3);
        assert_eq!(
            ParaAInterface::de_bytes(&bytes),
            Err(Erro::OutraVersao(VERSAO + 1))
        );
    }

    #[test]
    fn os_quadros_vao_e_voltam_por_um_fluxo() {
        let mut fluxo = Vec::new();
        let mensagens = da_interface();
        for mensagem in &mensagens {
            escrever(&mut fluxo, &mensagem.para_bytes()).expect("escrever");
        }
        let mut leitura = fluxo.as_slice();
        for mensagem in &mensagens {
            let corpo = ler(&mut leitura).expect("ler").expect("quadro");
            assert_eq!(ParaOResidente::de_bytes(&corpo), Ok(mensagem.clone()));
        }
        // No fim do fluxo, entre dois quadros: o outro lado fechou.
        assert!(ler(&mut leitura).expect("fim limpo").is_none());
    }

    /// Entrega um byte por leitura, como um cano pode fazer.
    struct AosPoucos<'a>(&'a [u8]);

    impl Read for AosPoucos<'_> {
        fn read(&mut self, destino: &mut [u8]) -> io::Result<usize> {
            let (Some((byte, resto)), Some(lugar)) = (self.0.split_first(), destino.first_mut())
            else {
                return Ok(0);
            };
            *lugar = *byte;
            self.0 = resto;
            Ok(1)
        }
    }

    #[test]
    fn o_quadro_que_chega_aos_poucos_e_lido_inteiro() {
        let mut fluxo = Vec::new();
        let corpo = ParaAInterface::Mostrar.para_bytes();
        escrever(&mut fluxo, &corpo).expect("escrever");
        escrever(&mut fluxo, &[]).expect("escrever o vazio");
        let mut leitura = AosPoucos(&fluxo);
        assert_eq!(ler(&mut leitura).expect("ler"), Some(corpo));
        assert_eq!(ler(&mut leitura).expect("ler"), Some(Vec::new()));
        assert_eq!(ler(&mut leitura).expect("fim"), None);
    }

    #[test]
    fn fluxo_cortado_no_meio_do_quadro_e_erro() {
        let mut fluxo = Vec::new();
        escrever(&mut fluxo, &ParaAInterface::Fechar.para_bytes()).expect("escrever");
        // Cortado no meio do tamanho e no meio do corpo.
        for fim in [2, 4] {
            let erro = ler(&mut &fluxo[..fim]).expect_err("cortado");
            assert_eq!(erro.kind(), ErrorKind::UnexpectedEof);
        }
        // Um tamanho absurdo não vira uma alocação absurda.
        let absurdo = u32::MAX.to_le_bytes();
        let erro = ler(&mut absurdo.as_slice()).expect_err("absurdo");
        assert_eq!(erro.kind(), ErrorKind::InvalidData);
        assert!(escrever(&mut Vec::new(), &vec![0; MAIOR_QUADRO + 1]).is_err());
    }
}
