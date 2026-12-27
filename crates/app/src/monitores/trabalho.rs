//! A thread dos monitores: junta o gesto, as cenas, a troca e o aviso por
//! cima do jogo.
//!
//! Ela existe à parte porque trocar de monitor leva até alguns segundos, e
//! nesse tempo o serviço do controle e o laço do residente não podem parar.
//! Tudo chega por uma fila só ([`Pedido`]): as teclas, do serviço; os pedidos
//! da tela, do residente; as respostas, do aviso. E sai por três lados: a
//! vibração e as luzes vão ao serviço ([`Comando`]), a [`Situacao`] vai ao
//! residente, e o que a pessoa vê por cima do jogo vai ao [`Telao`].
//!
//! Sem gesto, sem pergunta, com a tela fechada e a imagem na mesa, ela dorme.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::idioma::{com, t};
use crate::servico::Comando;

use super::cenas::{Cena, Cenas, Imagem, Lado};
use super::computador::Computador;
use super::gesto::{Destino, Gesto, SEGURAR, Teclas};
use super::mensagens::{
    Cartao, DaTela, Faixa, NaPergunta, NoAviso, Pergunta, Recado as NoAlto, Situacao,
};
use super::troca::{Maquina, Recado, Rede, Troca};
use super::{arquivo, volta};

/// Quanto segurar antes de a faixa aparecer. Quem só esbarrou na combinação
/// não vê nada.
const ANTES_DA_FAIXA: Duration = Duration::from_millis(300);
/// Quanto esperar depois da última mudança para gravar as cenas.
const ESPERA_PARA_GRAVAR: Duration = Duration::from_millis(500);
/// Por quanto tempo um recado fica no alto da tela.
const RECADO: Duration = Duration::from_millis(5500);
/// Com a tela dos monitores à vista, de quanto em quanto tempo se olha se
/// algo foi ligado ou desligado.
const INTERVALO_DA_OLHADA: Duration = Duration::from_secs(2);

/// O que chega à thread.
#[derive(Debug)]
pub enum Pedido {
    /// As teclas do gesto e da pergunta mudaram.
    Teclas(Teclas),
    /// A tela pediu.
    DaTela(DaTela),
    /// O aviso por cima do jogo foi clicado: ficar ou voltar.
    Responder(bool),
    /// O aplicativo vai fechar.
    Encerrar,
}

/// O que aparece por cima do jogo.
pub trait Telao: Send {
    /// Mostra isto no lugar do que houver. Com `de_novo`, numa janela nova: a
    /// imagem mudou de monitor, e a antiga ficou onde não se vê.
    fn mostrar(&mut self, aviso: &NoAviso, de_novo: bool);
    /// Tira o que houver.
    fn tirar(&mut self);
}

/// O que a thread usa do mundo. Trocável nos testes.
pub struct Pecas {
    /// O computador.
    pub maquina: Box<dyn Maquina>,
    /// O que devolve a imagem se este processo cair.
    pub rede: Box<dyn Rede>,
    /// O aviso por cima do jogo.
    pub telao: Box<dyn Telao>,
    /// Os pedidos ao serviço do controle.
    pub controle: Sender<Comando>,
    /// A situação, para a tela.
    pub publicar: Box<dyn Fn(Situacao) + Send>,
    /// A pasta das cenas. `None` na demonstração: nada é lido nem gravado.
    pub pasta: Option<PathBuf>,
}

/// A thread em execução.
pub struct Monitores {
    pedidos: Sender<Pedido>,
    linha: Option<JoinHandle<()>>,
}

impl Monitores {
    /// Começa a thread.
    ///
    /// # Errors
    ///
    /// O sistema não deixou criar a thread.
    pub fn iniciar(
        pedidos: Sender<Pedido>,
        recebidos: Receiver<Pedido>,
        pecas: Pecas,
    ) -> std::io::Result<Self> {
        let linha = thread::Builder::new()
            .name("monitores".to_owned())
            .spawn(move || Trabalho::novo(pecas).rodar(&recebidos))?;
        Ok(Self {
            pedidos,
            linha: Some(linha),
        })
    }

    /// Um pedido da tela.
    pub fn pedir(&self, pedido: DaTela) {
        let _ = self.pedidos.send(Pedido::DaTela(pedido));
    }

    /// Para a thread e espera: uma troca sem resposta é desfeita antes.
    pub fn encerrar(&mut self) {
        if let Some(linha) = self.linha.take() {
            let _ = self.pedidos.send(Pedido::Encerrar);
            let _ = linha.join();
        }
    }
}

struct Trabalho {
    troca: Troca,
    telao: Box<dyn Telao>,
    controle: Sender<Comando>,
    publicar: Box<dyn Fn(Situacao) + Send>,
    pasta: Option<PathBuf>,
    cenas: Cenas,
    /// As cenas já foram gravadas uma vez. Antes disso elas seguem o
    /// computador: a mesa começa com o som e o HDR que ela tem.
    guardadas: bool,
    gravar_em: Option<Instant>,
    gesto: Gesto,
    /// As teclas de antes, para ver o que acabou de ser apertado.
    teclas: Teclas,
    /// Quando mostrar a faixa do gesto que começou.
    faixa_em: Option<Instant>,
    /// A faixa está na tela.
    faixa: bool,
    /// Quando tirar o recado do alto.
    tirar_em: Option<Instant>,
    /// A contagem que o controle está mostrando.
    contagem: Option<Instant>,
    /// O foco da pergunta está em ficar. Ele nasce em voltar: um ✕ apertado
    /// sem querer desfaz a troca, e não a aceita (dono, 27/12/2026).
    foco_em_ficar: bool,
    /// A próxima olhada, com a tela dos monitores à vista.
    olhar_em: Option<Instant>,
    publicada: Option<Situacao>,
    /// Já houve uma TV neste computador.
    tv_vista: bool,
}

impl Trabalho {
    fn novo(pecas: Pecas) -> Self {
        let Pecas {
            mut maquina,
            rede,
            telao,
            controle,
            publicar,
            pasta,
        } = pecas;
        let agora = Instant::now();
        // Uma cópia anterior pode ter caído no meio de uma troca.
        let ficou = pasta
            .as_deref()
            .and_then(|pasta| volta::recuperar(pasta, maquina.as_mut()));
        let mut troca = Troca::nova(maquina, rede);
        if let Some(retrato) = ficou {
            troca.repor_o_som_aos_poucos(retrato, agora);
        }
        troca.olhar();
        let lidas = pasta.as_deref().and_then(arquivo::ler);
        let guardadas = lidas.is_some();
        let tv_vista = pasta.as_deref().is_some_and(arquivo::tv_vista);
        let cenas = lidas.unwrap_or_else(|| Cenas::padrao(&troca.computador().mesa_de_agora()));
        Self {
            troca,
            telao,
            controle,
            publicar,
            pasta,
            cenas,
            guardadas,
            gravar_em: None,
            gesto: Gesto::default(),
            teclas: Teclas::default(),
            faixa_em: None,
            faixa: false,
            tirar_em: None,
            contagem: None,
            foco_em_ficar: false,
            olhar_em: None,
            publicada: None,
            tv_vista,
        }
    }

    fn rodar(mut self, recebidos: &Receiver<Pedido>) {
        self.publicar_se_mudou();
        loop {
            let pedido = match self.acordar_em() {
                None => recebidos.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(quando) => {
                    recebidos.recv_timeout(quando.saturating_duration_since(Instant::now()))
                }
            };
            let agora = Instant::now();
            match pedido {
                Ok(Pedido::Encerrar) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(pedido) => self.atender(pedido, agora),
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.passar_o_tempo(Instant::now());
        }
        self.encerrar();
    }

    /// Quando acordar sem ninguém pedir. `None`: dormir até o próximo pedido.
    fn acordar_em(&self) -> Option<Instant> {
        [
            self.troca.acordar_em(),
            self.gesto.segurando().map(|(_, ate)| ate),
            self.faixa_em,
            self.tirar_em,
            self.gravar_em,
            self.olhar_em,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn atender(&mut self, pedido: Pedido, agora: Instant) {
        match pedido {
            Pedido::Teclas(teclas) => self.teclas(teclas, agora),
            Pedido::Responder(ficar) => self.responder(ficar, agora),
            Pedido::DaTela(DaTela::Ir(id)) => self.ir(id, agora),
            Pedido::DaTela(DaTela::Guardar(cenas)) => {
                if cenas != self.cenas {
                    self.cenas = cenas;
                    self.guardadas = true;
                    self.gravar_em = Some(agora + ESPERA_PARA_GRAVAR);
                }
            }
            Pedido::DaTela(DaTela::Olhar(olhar)) => self.olhar_em = olhar.then_some(agora),
            Pedido::DaTela(DaTela::NaPergunta(tecla)) => self.na_pergunta(tecla, agora),
            Pedido::Encerrar => {}
        }
        self.publicar_se_mudou();
    }

    /// Faz o que já está na hora.
    fn passar_o_tempo(&mut self, agora: Instant) {
        let na_hora = |quando: Option<Instant>| quando.is_some_and(|quando| agora >= quando);
        if let Some(destino) = self.gesto.completou(agora) {
            self.faixa_em = None;
            match self.cena_de(destino).map(|cena| cena.id) {
                Some(id) => self.ir(id, agora),
                None => {
                    self.vibrar(2);
                    self.faixa = false;
                    self.no_alto(t().nada_neste_lado.to_owned(), false, false, agora);
                }
            }
        }
        if na_hora(self.faixa_em) {
            self.faixa_em = None;
            self.faixa = true;
            self.mostrar_a_faixa(agora);
        }
        if na_hora(self.tirar_em) {
            self.tirar_em = None;
            self.telao.tirar();
        }
        if na_hora(self.troca.acordar_em())
            && let Some(recado) = self.troca.passar_o_tempo(&self.cenas, agora)
        {
            self.contar(recado, agora);
        }
        if na_hora(self.olhar_em) {
            self.olhar();
            self.olhar_em = Some(agora + INTERVALO_DA_OLHADA);
        }
        if na_hora(self.gravar_em) {
            self.gravar();
        }
        self.acertar_a_contagem();
        self.publicar_se_mudou();
    }

    fn teclas(&mut self, teclas: Teclas, agora: Instant) {
        let antes = std::mem::replace(&mut self.teclas, teclas);
        if self.troca.pergunta().is_some() {
            // Só o aperto que começou com a pergunta na tela é resposta.
            if teclas.circulo && !antes.circulo {
                return self.na_pergunta(NaPergunta::Voltar, agora);
            }
            if teclas.xis && !antes.xis {
                return self.na_pergunta(NaPergunta::Escolher, agora);
            }
            if let Some(ficar) = teclas.para_ficar
                && antes.para_ficar != teclas.para_ficar
            {
                self.na_pergunta(NaPergunta::Focar(ficar), agora);
            }
        }
        let segurava = self.gesto.segurando().map(|(destino, _)| destino);
        let cenas = &self.cenas;
        self.gesto
            .teclas(teclas, agora, |lado| cenas.do_lado(lado).count());
        let segura = self.gesto.segurando().map(|(destino, _)| destino);
        if !teclas.ombros {
            self.faixa_em = None;
            if std::mem::take(&mut self.faixa) {
                if self.troca.pergunta().is_some() {
                    self.mostrar_a_pergunta(false, agora);
                } else {
                    self.no_alto(t().nada_mudou.to_owned(), false, false, agora);
                }
            }
            return;
        }
        if segura == segurava {
            return;
        }
        if self.faixa {
            self.mostrar_a_faixa(agora);
        } else if segura.is_none() {
            self.faixa_em = None;
        } else if self.faixa_em.is_none() {
            // A faixa mostra a resolução e se a TV está ligada: olha agora.
            self.olhar();
            self.faixa_em = Some(agora + ANTES_DA_FAIXA);
        }
    }

    fn cena_de(&self, destino: Destino) -> Option<&Cena> {
        self.cenas.do_lado(destino.lado).nth(destino.vez)
    }

    fn olhar(&mut self) {
        self.troca.olhar();
        if !self.guardadas {
            let computador = self.troca.computador();
            // Fora da mesa, o som e o HDR de agora não são os dela.
            if computador.cena_de_agora(&self.cenas, None) == Some(super::cenas::MESA) {
                self.cenas = Cenas::padrao(&computador.mesa_de_agora());
            }
        }
    }

    fn ir(&mut self, id: u32, agora: Instant) {
        if !self.guardadas {
            // A partir daqui a mesa pode não estar mais como a cena diz.
            self.olhar();
            self.guardadas = true;
            self.gravar();
        }
        if let Some(recado) = self.troca.ir(&self.cenas, id, agora) {
            self.contar(recado, Instant::now());
        }
    }

    /// O que o controle ou o teclado fez com a pergunta aberta.
    fn na_pergunta(&mut self, tecla: NaPergunta, agora: Instant) {
        match tecla {
            NaPergunta::Voltar => self.responder(false, agora),
            NaPergunta::Escolher => self.responder(self.foco_em_ficar, agora),
            NaPergunta::Focar(ficar) => {
                if self.foco_em_ficar != ficar && self.troca.pergunta().is_some() {
                    self.foco_em_ficar = ficar;
                    self.mostrar_a_pergunta(false, agora);
                }
            }
        }
    }

    fn responder(&mut self, ficar: bool, agora: Instant) {
        if let Some(recado) = self.troca.responder(ficar, &self.cenas, agora) {
            self.contar(recado, agora);
        }
    }

    /// Conta à pessoa como acabou: no controle e por cima do jogo.
    fn contar(&mut self, recado: Recado, agora: Instant) {
        self.faixa = false;
        self.faixa_em = None;
        self.vibrar(recado.pulsos());
        self.acertar_a_contagem();
        if matches!(recado, Recado::Perguntando(_)) {
            self.foco_em_ficar = false;
            self.mostrar_a_pergunta(true, agora);
            return;
        }
        let mudou_de_monitor = matches!(
            recado,
            Recado::NaCena(_) | Recado::DeVolta(_) | Recado::SemResposta { .. } | Recado::TvSumiu
        );
        let bom = recado.pulsos() == 1;
        self.no_alto(self.texto_de(recado), bom, mudou_de_monitor, agora);
    }

    fn nome(&self, id: u32) -> String {
        self.cenas
            .cena(id)
            .map(|cena| cena.nome.texto())
            .unwrap_or_default()
    }

    fn texto_de(&self, recado: Recado) -> String {
        let t = t();
        match recado {
            Recado::Perguntando(id) => com(t.ficar_na_cena, &[&self.nome(id)]),
            Recado::NaCena(id) => com(t.imagem_na_cena, &[&self.nome(id)]),
            Recado::JaEstava(id) => com(t.ja_na_cena, &[&self.nome(id)]),
            Recado::DeVolta(Some(id)) => com(t.de_volta_na_cena, &[&self.nome(id)]),
            Recado::DeVolta(None) => t.de_volta.to_owned(),
            Recado::SemResposta { cena, na_tv: true } => {
                com(t.sem_resposta_na_tv, &[&self.nome(cena)])
            }
            Recado::SemResposta { na_tv: false, .. } => t.sem_resposta.to_owned(),
            Recado::TvSumiu => t.tv_sumiu.to_owned(),
            Recado::SemTv(_) => t.tv_nao_encontrada.to_owned(),
            Recado::Recusou(id) => com(t.troca_recusada, &[&self.nome(id)]),
            Recado::SomFicou(id) => com(t.som_ficou, &[&self.nome(id)]),
        }
    }

    fn vibrar(&self, pulsos: u8) {
        if pulsos > 0 {
            let _ = self.controle.send(Comando::Pulsos(pulsos));
        }
    }

    /// O controle conta junto: as luzes apagam uma a uma.
    fn acertar_a_contagem(&mut self) {
        let contagem = self.troca.pergunta().map(|pergunta| pergunta.ate);
        if contagem != self.contagem {
            self.contagem = contagem;
            let _ = self.controle.send(Comando::Contagem(contagem));
        }
    }

    /// Um recado no alto da tela, que some sozinho.
    fn no_alto(&mut self, texto: String, bom: bool, de_novo: bool, agora: Instant) {
        self.tirar_em = Some(agora + RECADO);
        self.telao
            .mostrar(&NoAviso::Recado(NoAlto { texto, bom }), de_novo);
    }

    fn mostrar_a_pergunta(&mut self, de_novo: bool, agora: Instant) {
        let Some(pergunta) = self.troca.pergunta() else {
            return;
        };
        self.tirar_em = None;
        let t = t();
        let volta = match pergunta.origem {
            Some(origem) => com(t.sem_resposta_volta_para, &[&self.nome(origem)]),
            None => t.sem_resposta_volta.to_owned(),
        };
        let na_tv = self
            .cenas
            .cena(pergunta.cena)
            .is_some_and(|cena| cena.imagem == Imagem::Tv);
        let chegou = if na_tv {
            t.imagem_chegou
        } else {
            t.imagem_mudou
        };
        self.telao.mostrar(
            &NoAviso::Pergunta(Pergunta {
                titulo: com(t.ficar_na_cena, &[&self.nome(pergunta.cena)]),
                detalhe: format!("{chegou} {volta}"),
                ficar: t.ficar_aqui.to_owned(),
                voltar: t.voltar_agora.to_owned(),
                falta_ms: em_ms(pergunta.ate, agora),
                foco_em_ficar: self.foco_em_ficar,
            }),
            de_novo,
        );
    }

    fn mostrar_a_faixa(&mut self, agora: Instant) {
        self.tirar_em = None;
        let t = t();
        let computador = self.troca.computador();
        let atual = self.troca.agora(&self.cenas);
        let segurando = self.gesto.segurando();
        let alvo = segurando.map(|(destino, _)| destino);
        let (titulo, da_para_ir) = match alvo {
            None => (t.escolha_no_direcional.to_owned(), false),
            Some(destino) => match self.cena_de(destino) {
                None => (t.nada_neste_lado.to_owned(), false),
                Some(cena) if computador.falta_a_tv(cena) => {
                    (t.tv_nao_encontrada.to_owned(), false)
                }
                Some(cena) if atual == Some(cena.id) => {
                    (com(t.ja_na_cena, &[&cena.nome.texto()]), true)
                }
                Some(cena) => (com(t.continue_segurando, &[&cena.nome.texto()]), true),
            },
        };
        let cartoes = Lado::DA_FAIXA
            .into_iter()
            .filter_map(|lado| {
                let quantas = self.cenas.do_lado(lado).count();
                let e_o_alvo = alvo.is_some_and(|destino| destino.lado == lado);
                let vez = alvo.filter(|_| e_o_alvo).map_or(0, |destino| destino.vez);
                let cena = self.cenas.do_lado(lado).nth(vez)?;
                Some(Cartao {
                    nome: cena.nome.texto(),
                    detalhe: detalhe(computador, cena, atual),
                    lado,
                    imagem: cena.imagem,
                    da_para_ir: !computador.falta_a_tv(cena),
                    alvo: e_o_alvo,
                    vez: (
                        u8::try_from(vez).unwrap_or(u8::MAX),
                        u8::try_from(quantas).unwrap_or(u8::MAX),
                    ),
                })
            })
            .collect();
        let faixa = Faixa {
            titulo,
            cancelar: t.soltar_cancela.to_owned(),
            falta_ms: segurando
                .filter(|_| da_para_ir)
                .map(|(_, ate)| em_ms(ate, agora)),
            cartoes,
        };
        self.telao.mostrar(&NoAviso::Faixa(faixa), false);
    }

    fn publicar_se_mudou(&mut self) {
        if !self.tv_vista && self.troca.computador().tv().is_some() {
            self.tv_vista = true;
            if let Some(pasta) = &self.pasta {
                arquivo::marcar_a_tv(pasta);
            }
        }
        let situacao = Situacao {
            cenas: self.cenas.clone(),
            computador: self.troca.computador().clone(),
            agora: self.troca.agora(&self.cenas),
            perguntando: self.troca.pergunta().is_some(),
            tv_vista: self.tv_vista,
        };
        if self.publicada.as_ref() != Some(&situacao) {
            (self.publicar)(situacao.clone());
            self.publicada = Some(situacao);
        }
    }

    fn gravar(&mut self) {
        self.gravar_em = None;
        if let Some(pasta) = &self.pasta
            && let Err(erro) = arquivo::gravar(pasta, &self.cenas)
        {
            eprintln!("dsr: as cenas não ficaram guardadas: {erro}");
        }
    }

    fn encerrar(&mut self) {
        self.troca.encerrar(&self.cenas, Instant::now());
        self.acertar_a_contagem();
        self.telao.tirar();
        if self.gravar_em.is_some() {
            self.gravar();
        }
    }
}

/// Uma linha sobre a cena: se é a de agora, o que falta, ou a resolução.
pub fn detalhe(computador: &Computador, cena: &Cena, atual: Option<u32>) -> String {
    let t = t();
    if atual == Some(cena.id) {
        return t.cena_de_agora.to_owned();
    }
    if computador.falta_a_tv(cena) {
        return t.tv_nao_encontrada.to_owned();
    }
    match (cena.imagem, cena.modo) {
        (Imagem::LadoALado, _) => t.lado_a_lado.to_owned(),
        (Imagem::Igual, _) => t.imagem_igual.to_owned(),
        (_, Some(modo)) => modo.nome(),
        (Imagem::Tv, None) => t.so_na_tv.to_owned(),
        (Imagem::Mesa, None) => t.so_na_mesa.to_owned(),
    }
}

fn em_ms(ate: Instant, agora: Instant) -> u32 {
    u32::try_from(ate.saturating_duration_since(agora).as_millis()).unwrap_or(u32::MAX)
}

/// A faixa enche junto com o gesto: quanto já foi segurado, de 0 a 1.
pub fn andamento(falta: Duration) -> f32 {
    1.0 - (falta.as_secs_f32() / SEGURAR.as_secs_f32()).clamp(0.0, 1.0)
}

#[cfg(test)]
mod testes {
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::monitores::cenas::{MESA, SaidaEscolhida, Som};
    use crate::monitores::imaginaria::{Imaginaria, Mundo, SemRede};
    use crate::monitores::troca::PERGUNTA;
    use crate::sistema::testes::Pasta;

    const SOFA: u32 = 3;

    type Mostrados = Arc<Mutex<Vec<(NoAviso, bool)>>>;

    struct TelaoDeTeste(Mostrados);

    impl Telao for TelaoDeTeste {
        fn mostrar(&mut self, aviso: &NoAviso, de_novo: bool) {
            self.0
                .lock()
                .expect("avisos")
                .push((aviso.clone(), de_novo));
        }

        fn tirar(&mut self) {}
    }

    struct Bancada {
        trabalho: Trabalho,
        mostrados: Mostrados,
        comandos: Receiver<Comando>,
        publicadas: Receiver<Situacao>,
        mundo: Arc<Mutex<Mundo>>,
        zero: Instant,
    }

    const fn gesto(lado: Option<Lado>) -> Teclas {
        Teclas {
            ombros: true,
            lado,
            diagonal: false,
            xis: false,
            circulo: false,
            para_ficar: None,
        }
    }

    const SOLTAS: Teclas = Teclas {
        ombros: false,
        ..gesto(None)
    };
    const XIS: Teclas = Teclas {
        xis: true,
        ..SOLTAS
    };
    const PARA_FICAR: Teclas = Teclas {
        para_ficar: Some(true),
        ..SOLTAS
    };

    impl Bancada {
        fn nova(pasta: Option<PathBuf>) -> Self {
            let maquina = Imaginaria::nova();
            let mundo = maquina.mundo();
            let mostrados = Mostrados::default();
            let (controle, comandos) = mpsc::channel();
            let (situacoes, publicadas) = mpsc::channel();
            let trabalho = Trabalho::novo(Pecas {
                maquina: Box::new(maquina),
                rede: Box::new(SemRede),
                telao: Box::new(TelaoDeTeste(Arc::clone(&mostrados))),
                controle,
                publicar: Box::new(move |situacao| {
                    let _ = situacoes.send(situacao);
                }),
                pasta,
            });
            Self {
                trabalho,
                mostrados,
                comandos,
                publicadas,
                mundo,
                zero: Instant::now(),
            }
        }

        fn em(&self, ms: u64) -> Instant {
            self.zero + Duration::from_millis(ms)
        }

        fn teclas(&mut self, teclas: Teclas, ms: u64) {
            let agora = self.em(ms);
            self.trabalho.atender(Pedido::Teclas(teclas), agora);
        }

        fn ate(&mut self, ms: u64) {
            let fim = self.em(ms);
            while let Some(quando) = self.trabalho.acordar_em().filter(|q| *q <= fim) {
                self.trabalho.passar_o_tempo(quando);
            }
        }

        fn mostrados(&self) -> Vec<(NoAviso, bool)> {
            std::mem::take(&mut *self.mostrados.lock().expect("avisos"))
        }

        /// O último aviso, em poucas palavras.
        fn ultimo(&self) -> String {
            match self.mostrados().pop() {
                Some((NoAviso::Faixa(f), _)) => format!("faixa: {}", f.titulo),
                Some((NoAviso::Pergunta(p), _)) => format!("pergunta: {}", p.titulo),
                Some((NoAviso::Recado(r), _)) => format!("recado: {}", r.texto),
                None => "nada".to_owned(),
            }
        }

        fn comandos(&self) -> Vec<Comando> {
            self.comandos.try_iter().collect()
        }

        fn acesas(&self) -> Vec<String> {
            let mundo = self.mundo.lock().expect("mundo");
            let telas = mundo.computador.telas.iter();
            telas.filter(|t| t.ativa).map(|t| t.id.clone()).collect()
        }

        /// O gesto inteiro para um lado, começando em `ms`.
        fn ir_para(&mut self, lado: Lado, ms: u64) {
            self.teclas(gesto(Some(lado)), ms);
            self.ate(ms + 2000);
            self.teclas(SOLTAS, ms + 2000);
        }
    }

    #[test]
    fn o_gesto_mostra_a_faixa_troca_e_pergunta() {
        let mut b = Bancada::nova(None);
        b.teclas(gesto(Some(Lado::Direita)), 0);
        assert_eq!(b.ultimo(), "nada", "quem só esbarrou não vê nada");
        b.ate(300);
        let (faixa, _) = b.mostrados().pop().expect("a faixa");
        let NoAviso::Faixa(faixa) = faixa else {
            panic!("{faixa:?}");
        };
        assert_eq!(faixa.falta_ms, Some(1700));
        let nomes: Vec<&str> = faixa.cartoes.iter().map(|c| c.nome.as_str()).collect();
        assert_eq!(nomes, ["Mesa", "Os dois", "Sofá"]);
        assert!(faixa.cartoes[2].alvo && faixa.cartoes[2].da_para_ir);
        b.ate(1999);
        assert_eq!(b.acesas(), ["mesa"]);
        b.ate(2000);
        assert_eq!(b.acesas(), ["tv"]);
        let (pergunta, de_novo) = b.mostrados().pop().expect("a pergunta");
        assert!(de_novo, "a janela antiga ficou no monitor apagado");
        assert!(matches!(pergunta, NoAviso::Pergunta(p) if p.titulo.contains("Sofá")));
        let comandos = b.comandos();
        assert_eq!(comandos[0], Comando::Pulsos(1));
        assert!(matches!(comandos[1], Comando::Contagem(Some(_))));
        // Soltar o gesto não responde nada.
        b.teclas(SOLTAS, 2100);
        assert_eq!(b.ultimo(), "nada");
        b.teclas(PARA_FICAR, 3000);
        b.teclas(SOLTAS, 3100);
        b.teclas(XIS, 4000);
        assert!(b.ultimo().contains("Imagem na cena Sofá"));
        assert_eq!(b.comandos(), [Comando::Pulsos(1), Comando::Contagem(None)]);
        b.ate(60_000);
        assert_eq!(b.acesas(), ["tv"]);
    }

    #[test]
    fn o_foco_da_pergunta_nasce_em_voltar_e_o_xis_aperta_o_que_esta_em_foco() {
        let foco = |b: &mut Bancada| match b.mostrados().pop() {
            Some((NoAviso::Pergunta(pergunta), _)) => pergunta.foco_em_ficar,
            outro => panic!("{outro:?}"),
        };
        let mut b = Bancada::nova(None);
        b.ir_para(Lado::Direita, 0);
        assert!(!foco(&mut b));
        // Sem mexer no foco, ✕ cancela a troca.
        b.teclas(XIS, 5000);
        assert_eq!(b.acesas(), ["mesa"]);
        b.teclas(SOLTAS, 5100);

        // O foco levado para ficar segue lá, e a pergunta nova recomeça em
        // voltar.
        b.ir_para(Lado::Direita, 10_000);
        b.mostrados();
        b.teclas(PARA_FICAR, 13_000);
        assert!(foco(&mut b));
        b.teclas(SOLTAS, 13_100);
        assert!(
            b.mostrados().is_empty(),
            "soltar o direcional não o devolve"
        );
        b.trabalho.atender(
            Pedido::DaTela(DaTela::NaPergunta(NaPergunta::Voltar)),
            b.em(14_000),
        );
        assert_eq!(b.acesas(), ["mesa"], "voltar não olha o foco");
        b.ir_para(Lado::Direita, 20_000);
        assert!(!foco(&mut b));

        // Pelo teclado é a mesma pergunta.
        for tecla in [NaPergunta::Focar(true), NaPergunta::Escolher] {
            let quando = b.em(23_000);
            b.trabalho
                .atender(Pedido::DaTela(DaTela::NaPergunta(tecla)), quando);
        }
        assert!(b.trabalho.troca.pergunta().is_none());
        assert_eq!(b.acesas(), ["tv"]);
        // Sem pergunta aberta, uma tecla atrasada não faz nada.
        let quando = b.em(24_000);
        for tecla in [
            NaPergunta::Focar(false),
            NaPergunta::Escolher,
            NaPergunta::Voltar,
        ] {
            b.trabalho
                .atender(Pedido::DaTela(DaTela::NaPergunta(tecla)), quando);
        }
        assert_eq!(b.acesas(), ["tv"]);
    }

    #[test]
    fn o_xis_que_ja_estava_apertado_nao_responde_e_o_circulo_volta() {
        let mut b = Bancada::nova(None);
        let com_xis = Teclas {
            xis: true,
            ..gesto(Some(Lado::Direita))
        };
        b.teclas(com_xis, 0);
        b.ate(2000);
        b.teclas(com_xis, 2100);
        assert_eq!(b.acesas(), ["tv"]);
        assert!(b.trabalho.troca.pergunta().is_some());
        b.teclas(
            Teclas {
                circulo: true,
                ..SOLTAS
            },
            3000,
        );
        assert_eq!(b.acesas(), ["mesa"]);
        assert!(b.ultimo().contains("de volta na cena Mesa"));
        assert!(b.comandos().contains(&Comando::Pulsos(2)));
    }

    #[test]
    fn soltar_antes_nao_muda_nada() {
        let mut b = Bancada::nova(None);
        b.teclas(gesto(Some(Lado::Direita)), 0);
        b.ate(1500);
        b.teclas(SOLTAS, 1500);
        assert_eq!(b.ultimo(), format!("recado: {}", t().nada_mudou));
        b.ate(9000);
        assert_eq!(b.acesas(), ["mesa"]);
        assert_eq!(b.comandos(), []);
        assert_eq!(b.trabalho.acordar_em(), None, "volta a dormir");
        // Um esbarrão não mostra nem a faixa nem o recado.
        b.teclas(gesto(Some(Lado::Direita)), 10_000);
        b.teclas(SOLTAS, 10_200);
        b.ate(20_000);
        assert_eq!(b.ultimo(), "nada");
    }

    #[test]
    fn sem_resposta_a_imagem_volta_sozinha() {
        let mut b = Bancada::nova(None);
        b.ir_para(Lado::Direita, 0);
        let quase = 2000 + u64::try_from(PERGUNTA.as_millis()).expect("cabe");
        b.ate(quase - 1);
        assert_eq!(b.acesas(), ["tv"]);
        // A troca marca a hora com o relógio de verdade logo depois de mexer
        // nos monitores: sobra um instante.
        b.ate(quase + 1000);
        assert_eq!(b.acesas(), ["mesa"]);
        assert!(b.ultimo().contains("a imagem voltou"));
    }

    #[test]
    fn o_gesto_alcanca_a_segunda_cena_do_mesmo_lado() {
        let mut b = Bancada::nova(None);
        let mut cenas = b.trabalho.cenas.clone();
        let filme = cenas.nova(SOFA).expect("cabe");
        cenas.mudar(filme, |c| {
            c.lado = Lado::Direita;
            c.imagem = Imagem::Igual;
            c.confirmar = false;
        });
        let agora = b.em(0);
        b.trabalho
            .atender(Pedido::DaTela(DaTela::Guardar(cenas)), agora);
        b.teclas(gesto(Some(Lado::Direita)), 0);
        b.ate(400);
        assert_eq!(
            b.ultimo(),
            "faixa: Continue segurando para ir para a cena Sofá"
        );
        b.teclas(gesto(None), 500);
        b.teclas(gesto(Some(Lado::Direita)), 600);
        let (aviso, _) = b.mostrados().pop().expect("a faixa");
        let NoAviso::Faixa(faixa) = aviso else {
            panic!("{aviso:?}");
        };
        let cartao = faixa.cartoes.iter().find(|c| c.alvo).expect("o alvo");
        assert_eq!((cartao.nome.as_str(), cartao.vez), ("Filme", (1, 2)));
        b.ate(2600);
        assert_eq!(b.acesas(), ["mesa", "tv"]);
    }

    #[test]
    fn lado_sem_cena_e_tv_desligada_avisam_e_vibram_duas_vezes() {
        let mut b = Bancada::nova(None);
        b.ir_para(Lado::Baixo, 0);
        assert_eq!(b.ultimo(), format!("recado: {}", t().nada_neste_lado));
        assert_eq!(b.comandos(), [Comando::Pulsos(2)]);
        b.mundo.lock().expect("mundo").computador.telas.truncate(1);
        b.ir_para(Lado::Direita, 5000);
        assert_eq!(b.ultimo(), format!("recado: {}", t().tv_nao_encontrada));
        assert_eq!(b.comandos(), [Comando::Pulsos(2)]);
        assert_eq!(b.acesas(), ["mesa"]);
    }

    #[test]
    fn as_cenas_so_ficam_guardadas_quando_alguem_mexe_ou_usa() {
        let pasta = Pasta::nova("cenas");
        let mut b = Bancada::nova(Some(pasta.0.clone()));
        // Antes disso, a mesa segue o som que o computador tem.
        b.mundo
            .lock()
            .expect("mundo")
            .computador
            .saida_em_uso
            .replace("som da mesa".to_owned());
        let agora = b.em(0);
        b.trabalho
            .atender(Pedido::DaTela(DaTela::Olhar(true)), agora);
        b.trabalho.passar_o_tempo(agora);
        let som = |b: &Bancada| b.trabalho.cenas.cena(MESA).expect("a mesa").som.clone();
        let da_mesa = SaidaEscolhida::nova("som da mesa", "Monitor (HDMI)");
        assert_eq!(som(&b), Som::Saida(da_mesa));
        assert_eq!(arquivo::ler(&pasta.0), None);

        let mut cenas = b.trabalho.cenas.clone();
        cenas.mudar(SOFA, |c| c.hdr = false);
        b.trabalho
            .atender(Pedido::DaTela(DaTela::Guardar(cenas.clone())), agora);
        b.ate(600);
        assert_eq!(arquivo::ler(&pasta.0), Some(cenas.clone()));
        // Reaberto, vale o que ficou guardado.
        let outra = Bancada::nova(Some(pasta.0.clone()));
        assert_eq!(outra.trabalho.cenas, cenas);
    }

    #[test]
    fn a_situacao_so_e_publicada_quando_muda() {
        let mut b = Bancada::nova(None);
        b.trabalho.publicar_se_mudou();
        assert_eq!(b.publicadas.try_iter().count(), 1);
        let agora = b.em(0);
        b.trabalho
            .atender(Pedido::DaTela(DaTela::Olhar(true)), agora);
        b.ate(10_000);
        assert_eq!(b.publicadas.try_iter().count(), 0);
        b.mundo.lock().expect("mundo").computador.telas.truncate(1);
        b.ate(12_000);
        let situacao = b.publicadas.try_iter().last().expect("mudou");
        assert_eq!(situacao.computador.telas.len(), 1);
        let agora = b.em(12_000);
        b.trabalho
            .atender(Pedido::DaTela(DaTela::Olhar(false)), agora);
        assert_eq!(b.trabalho.acordar_em(), None);
    }

    #[test]
    fn a_thread_para_e_desfaz_a_troca_sem_resposta() {
        let maquina = Imaginaria::nova();
        let mundo = maquina.mundo();
        let (pedidos, recebidos) = mpsc::channel();
        let (controle, _comandos) = mpsc::channel();
        let mut monitores = Monitores::iniciar(
            pedidos,
            recebidos,
            Pecas {
                maquina: Box::new(maquina),
                rede: Box::new(SemRede),
                telao: Box::new(TelaoDeTeste(Mostrados::default())),
                controle,
                publicar: Box::new(|_| {}),
                pasta: None,
            },
        )
        .expect("thread");
        monitores.pedir(DaTela::Ir(SOFA));
        monitores.encerrar();
        let mundo = mundo.lock().expect("mundo");
        assert_eq!(mundo.ligadas, 1, "chegou a trocar");
        assert!(mundo.computador.telas[0].ativa, "e voltou");
    }
}
