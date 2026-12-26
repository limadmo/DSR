//! A troca de cena, do começo ao fim: guardar como tudo está, trocar,
//! perguntar se a imagem chegou, e voltar sozinha se ninguém responder.
//!
//! A ordem é o que garante a volta:
//!
//! 1. a [`Rede`] guarda o retrato de como tudo está. Se ela não consegue,
//!    nada é trocado;
//! 2. só então a imagem muda. O que muda não fica gravado no sistema: até a
//!    confirmação, reiniciar o computador já devolve o arranjo de antes;
//! 3. sem resposta em [`PERGUNTA`], ou se a TV some, o retrato volta;
//! 4. com a resposta, o arranjo é firmado no sistema e a rede é solta.
//!
//! Se o aplicativo cair entre 1 e 4, quem devolve é a rede
//! ([`super::volta`]).
//!
//! Aqui não há thread, relógio nem Windows: o tempo entra por parâmetro, e o
//! computador é uma [`Maquina`]. Por isso tudo se testa com o de mentira.

use std::time::{Duration, Instant};

use super::cenas::{Cena, Cenas, Imagem, MESA, Modo, Som};
use super::computador::{Computador, Plano, Saida};

/// Quanto tempo a pergunta espera pela resposta.
pub const PERGUNTA: Duration = Duration::from_secs(15);
/// Por quanto tempo, depois da troca, o HDR e o som ainda são acertados. A TV
/// leva alguns segundos para mostrar a saída de som dela, e o sistema às vezes
/// muda a saída por conta própria quando um aparelho aparece.
const ACERTO: Duration = Duration::from_secs(8);
/// De quanto em quanto tempo se confere o que falta acertar.
const INTERVALO_DO_ACERTO: Duration = Duration::from_millis(500);
/// De quanto em quanto tempo se confere se a TV em uso continua ligada.
const INTERVALO_DA_TV: Duration = Duration::from_secs(3);
/// Quanto a TV precisa ficar sumida para valer. Algumas somem por um instante
/// ao trocar de entrada ou de resolução.
const TV_SUMIDA: Duration = Duration::from_secs(5);
/// Vezes que se tenta o HDR antes de desistir.
const TENTATIVAS_DO_HDR: u8 = 4;

/// O computador, para ler e para mexer. O de verdade fica em
/// [`crate::sistema::monitores`]; o de mentira, em [`super::imaginaria`].
pub trait Maquina: Send {
    /// Como tudo está agora.
    fn olhar(&mut self) -> Result<Computador, String>;
    /// O retrato de como tudo está, para [`Maquina::voltar`].
    fn retrato(&mut self) -> Result<String, String>;
    /// Deixa com imagem só estes monitores.
    fn ligar(&mut self, telas: &[String], iguais: bool) -> Result<(), String>;
    /// Muda a resolução de um monitor com imagem.
    fn mudar_o_modo(&mut self, tela: &str, modo: Modo) -> Result<(), String>;
    /// Liga ou desliga o HDR de um monitor com imagem.
    fn mudar_o_hdr(&mut self, tela: &str, ligado: bool) -> Result<(), String>;
    /// Troca a saída de som.
    fn mudar_o_som(&mut self, saida: &str) -> Result<(), String>;
    /// Grava o arranjo de agora no sistema: ele passa a valer depois de
    /// reiniciar.
    fn firmar(&mut self) -> Result<(), String>;
    /// Põe tudo como no retrato. O erro é só o da imagem.
    fn voltar(&mut self, retrato: &str) -> Result<(), String>;
    /// Põe só o som como no retrato. A saída do monitor que acabou de voltar
    /// leva alguns segundos para aparecer, e por isso o som é pedido de novo
    /// depois da imagem.
    fn repor_o_som(&mut self, retrato: &str);
}

/// O que devolve a imagem se este processo cair no meio de uma troca.
pub trait Rede: Send {
    /// Passa a responder pela volta a este retrato.
    fn guardar(&mut self, retrato: &str) -> Result<(), String>;
    /// O aplicativo continua vivo: chamado de tempos em tempos.
    fn sinal_de_vida(&mut self);
    /// A troca acabou bem, ou já foi desfeita: não há mais a que voltar.
    fn soltar(&mut self);
}

/// Como acabou um pedido, para contar à pessoa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recado {
    /// A imagem mudou, e falta confirmar.
    Perguntando(u32),
    /// A cena está valendo.
    NaCena(u32),
    /// Já estava tudo como a cena pede.
    JaEstava(u32),
    /// Pediram para voltar. A cena de antes, se era uma.
    DeVolta(Option<u32>),
    /// Os 15 segundos acabaram, e a imagem voltou.
    SemResposta {
        /// A cena que não foi confirmada.
        cena: u32,
        /// A imagem tinha ido só para a TV.
        na_tv: bool,
    },
    /// A TV sumiu, e a imagem voltou para a mesa.
    TvSumiu,
    /// A cena usa a TV, e ela não está ligada.
    SemTv(u32),
    /// O sistema não aceitou, e nada mudou.
    Recusou(u32),
    /// A imagem mudou, mas a saída de som da cena não apareceu.
    SomFicou(u32),
}

impl Recado {
    /// Quantas vezes o controle vibra: uma quando deu certo, duas quando a
    /// imagem voltou ou não trocou.
    pub const fn pulsos(self) -> u8 {
        match self {
            Self::Perguntando(_) | Self::NaCena(_) | Self::JaEstava(_) => 1,
            Self::DeVolta(_)
            | Self::SemResposta { .. }
            | Self::TvSumiu
            | Self::SemTv(_)
            | Self::Recusou(_) => 2,
            Self::SomFicou(_) => 0,
        }
    }
}

/// A pergunta aberta: a imagem chegou?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pergunta {
    /// A cena que espera a resposta.
    pub cena: u32,
    /// A cena para onde se volta, se era uma.
    pub origem: Option<u32>,
    /// Quando a imagem volta sozinha.
    pub ate: Instant,
}

/// Uma troca ainda não confirmada.
#[derive(Debug)]
struct Aberta {
    pergunta: Pergunta,
    /// Como tudo estava antes dela.
    retrato: String,
}

/// O que ainda se confere depois da troca.
#[derive(Debug)]
struct Acerto {
    cena: u32,
    /// `None`: não mexer.
    hdr: Option<bool>,
    tentativas_do_hdr: u8,
    som: Alvo,
    proximo: Instant,
    ate: Instant,
}

/// A saída de som que deve ficar em uso.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Alvo {
    /// Tanto faz.
    Nenhum,
    /// A da TV, quando aparecer.
    DaTv,
    /// Esta.
    Esta(String),
    /// Esta, mas só porque já era: se ela sumiu, tudo bem.
    AMesma(String),
    /// A deste retrato: a imagem voltou.
    DoRetrato(String),
}

/// Quem troca.
pub struct Troca {
    maquina: Box<dyn Maquina>,
    rede: Box<dyn Rede>,
    computador: Computador,
    /// A última cena a que se foi.
    ultima: Option<u32>,
    aberta: Option<Aberta>,
    acerto: Option<Acerto>,
    proxima_da_tv: Option<Instant>,
    tv_sumida_desde: Option<Instant>,
}

impl Troca {
    /// Começa parada, sem mexer em nada.
    pub fn nova(maquina: Box<dyn Maquina>, rede: Box<dyn Rede>) -> Self {
        Self {
            maquina,
            rede,
            computador: Computador::default(),
            ultima: None,
            aberta: None,
            acerto: None,
            proxima_da_tv: None,
            tv_sumida_desde: None,
        }
    }

    /// Olha de novo os monitores e as saídas de som. Se o sistema não
    /// responde, fica o que se sabia.
    pub fn olhar(&mut self) {
        let Ok(mut computador) = self.maquina.olhar() else {
            return;
        };
        // De um monitor sem imagem o sistema não diz as resoluções: vale o
        // que se viu dele antes.
        for tela in computador.telas.iter_mut().filter(|t| t.modos.is_empty()) {
            if let Some(antes) = self.computador.telas.iter_mut().find(|t| t.id == tela.id) {
                tela.modos = std::mem::take(&mut antes.modos);
            }
        }
        self.computador = computador;
    }

    /// O computador, como na última olhada.
    pub const fn computador(&self) -> &Computador {
        &self.computador
    }

    /// A cena de agora.
    pub fn agora(&self, cenas: &Cenas) -> Option<u32> {
        self.computador.cena_de_agora(cenas, self.ultima)
    }

    /// A pergunta aberta.
    pub fn pergunta(&self) -> Option<Pergunta> {
        self.aberta.as_ref().map(|aberta| aberta.pergunta)
    }

    /// Quando chamar [`Troca::passar_o_tempo`], se há o que esperar.
    pub fn acordar_em(&self) -> Option<Instant> {
        [
            self.aberta.as_ref().map(|aberta| aberta.pergunta.ate),
            self.acerto.as_ref().map(|acerto| acerto.proximo),
            self.proxima_da_tv,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Vai para uma cena.
    pub fn ir(&mut self, cenas: &Cenas, id: u32, agora: Instant) -> Option<Recado> {
        // Com a pergunta aberta, pedir a cena de onde se veio é dizer "volte".
        if let Some(pergunta) = self.pergunta() {
            if pergunta.origem == Some(id) {
                return self.responder(false, cenas, agora);
            }
            if pergunta.cena == id {
                return self.responder(true, cenas, agora);
            }
        }
        let cena = cenas.cena(id)?.clone();
        self.olhar();
        let recado = self.trocar(cenas, &cena, agora);
        self.vigiar_a_tv(cenas, agora);
        Some(recado)
    }

    fn trocar(&mut self, cenas: &Cenas, cena: &Cena, agora: Instant) -> Recado {
        let Some(plano) = self.computador.plano(cena) else {
            return Recado::SemTv(cena.id);
        };
        if self.aberta.is_none() && self.computador.esta_na(cena) {
            self.ultima = Some(cena.id);
            return Recado::JaEstava(cena.id);
        }
        let origem = match &self.aberta {
            Some(aberta) => aberta.pergunta.origem,
            None => self.agora(cenas),
        };
        // Com uma troca já aberta, o retrato é o de antes dela: é para lá que
        // se volta, e a rede já o tem.
        let retrato = match &self.aberta {
            Some(aberta) => aberta.retrato.clone(),
            None => {
                let guardado = self
                    .maquina
                    .retrato()
                    .and_then(|retrato| self.rede.guardar(&retrato).map(|()| retrato));
                match guardado {
                    Ok(retrato) => retrato,
                    Err(erro) => {
                        eprintln!("dsr: a troca de monitores não começou: {erro}");
                        self.rede.soltar();
                        return Recado::Recusou(cena.id);
                    }
                }
            }
        };
        let som_de_antes = self.computador.saida_em_uso.clone();
        let comeco = Instant::now();
        let muda_a_imagem = self.computador.muda_a_imagem(cena, &plano);
        if let Err(erro) = self.por(&plano, muda_a_imagem) {
            eprintln!("dsr: o sistema não aceitou a troca de monitores: {erro}");
            self.desfazer(cenas, retrato, agora);
            return Recado::Recusou(cena.id);
        }
        // Mudar os monitores leva até alguns segundos, e esse tempo não sai
        // dos 15 da resposta.
        let agora = agora + Duration::from_secs(comeco.elapsed().as_secs_f32().round() as u64);
        self.acerto = Some(Acerto {
            cena: cena.id,
            hdr: Some(plano.hdr),
            tentativas_do_hdr: TENTATIVAS_DO_HDR,
            som: match plano.som {
                Som::DaTv => Alvo::DaTv,
                Som::Saida(saida) => Alvo::Esta(saida.id),
                Som::Continua => som_de_antes.map_or(Alvo::Nenhum, Alvo::AMesma),
            },

            proximo: agora,
            ate: agora + ACERTO,
        });
        self.ultima = Some(cena.id);
        self.acertar(agora);
        if cena.confirmar && muda_a_imagem {
            self.aberta = Some(Aberta {
                pergunta: Pergunta {
                    cena: cena.id,
                    origem,
                    ate: agora + PERGUNTA,
                },
                retrato,
            });
            return Recado::Perguntando(cena.id);
        }
        self.concluir();
        Recado::NaCena(cena.id)
    }

    /// Põe a imagem e a resolução do plano.
    fn por(&mut self, plano: &Plano, muda_a_imagem: bool) -> Result<(), String> {
        if !muda_a_imagem {
            return Ok(());
        }
        self.maquina.ligar(&plano.telas, plano.iguais)?;
        if let Some((tela, modo)) = &plano.modo
            && let Err(erro) = self.maquina.mudar_o_modo(tela, *modo)
        {
            // A imagem está no lugar certo: a resolução que o monitor não
            // aceita não vale desfazer tudo.
            eprintln!("dsr: a resolução da cena não valeu: {erro}");
        }
        Ok(())
    }

    /// A troca valeu: fica gravada no sistema, e não há mais a que voltar.
    fn concluir(&mut self) {
        self.aberta = None;
        if let Err(erro) = self.maquina.firmar() {
            eprintln!("dsr: o arranjo dos monitores não ficou gravado: {erro}");
        }
        self.rede.soltar();
    }

    /// Volta ao retrato. Se nem ele vale mais, a imagem vai para a mesa.
    fn desfazer(&mut self, cenas: &Cenas, retrato: String, agora: Instant) {
        self.aberta = None;
        self.ultima = None;
        if let Err(erro) = self.maquina.voltar(&retrato) {
            eprintln!("dsr: o arranjo de antes não voltou: {erro}");
            self.olhar();
            if let Some(plano) = cenas
                .cena(MESA)
                .and_then(|mesa| self.computador.plano(mesa))
            {
                let _ = self.maquina.ligar(&plano.telas, false);
            }
        }
        self.rede.soltar();
        self.repor_o_som_aos_poucos(retrato, agora);
        self.olhar();
    }

    /// Uma troca que a cópia anterior do aplicativo deixou no meio já foi
    /// desfeita; falta o som, que só volta quando a saída dele aparece.
    pub fn repor_o_som_aos_poucos(&mut self, retrato: String, agora: Instant) {
        self.acerto = Some(Acerto {
            cena: MESA,
            hdr: None,
            tentativas_do_hdr: 0,
            som: Alvo::DoRetrato(retrato),
            proximo: agora + INTERVALO_DO_ACERTO,
            ate: agora + ACERTO,
        });
    }

    /// A pessoa respondeu à pergunta: ficar ou voltar.
    pub fn responder(&mut self, ficar: bool, cenas: &Cenas, agora: Instant) -> Option<Recado> {
        let Aberta { pergunta, retrato } = self.aberta.take()?;
        let recado = if ficar {
            self.concluir();
            Recado::NaCena(pergunta.cena)
        } else {
            self.desfazer(cenas, retrato, agora);
            self.ultima = pergunta.origem;
            Recado::DeVolta(pergunta.origem)
        };
        self.vigiar_a_tv(cenas, agora);
        Some(recado)
    }

    /// Faz o que já está na hora: a volta sem resposta, o HDR e o som que
    /// faltam e a conferência da TV.
    pub fn passar_o_tempo(&mut self, cenas: &Cenas, agora: Instant) -> Option<Recado> {
        if self.aberta.is_some() {
            self.rede.sinal_de_vida();
        }
        if let Some(pergunta) = self.pergunta()
            && agora >= pergunta.ate
        {
            self.responder(false, cenas, agora);
            return Some(Recado::SemResposta {
                cena: pergunta.cena,
                na_tv: cenas
                    .cena(pergunta.cena)
                    .is_some_and(|cena| cena.imagem == Imagem::Tv),
            });
        }
        if self.acerto.as_ref().is_some_and(|a| agora >= a.proximo) {
            if let Some(recado) = self.acertar(agora) {
                return Some(recado);
            }
        }
        if self.proxima_da_tv.is_some_and(|quando| agora >= quando) {
            self.olhar();
            let recado = self.conferir_a_tv(cenas, agora);
            self.vigiar_a_tv(cenas, agora);
            return recado;
        }
        None
    }

    /// Acerta o HDR e o som que ainda não estão como a cena pede.
    fn acertar(&mut self, agora: Instant) -> Option<Recado> {
        // Logo depois de ligar os monitores o que se sabia já não vale.
        self.olhar();
        let mut acerto = self.acerto.take()?;
        if let Some(quer) = acerto.hdr {
            let acesas = self.computador.telas.iter().filter(|tela| tela.ativa);
            for tela in acesas.filter(|tela| tela.hdr.is_some_and(|hdr| hdr != quer)) {
                if acerto.tentativas_do_hdr > 0 {
                    acerto.tentativas_do_hdr -= 1;
                    let _ = self.maquina.mudar_o_hdr(&tela.id, quer);
                }
            }
        }
        if let Alvo::DoRetrato(retrato) = &acerto.som {
            self.maquina.repor_o_som(retrato);
        }
        let em_uso = self.computador.saida_em_uso.as_deref();
        let alvo: Option<&Saida> = match &acerto.som {
            Alvo::Nenhum | Alvo::DoRetrato(_) => None,
            Alvo::DaTv => self.computador.saida_da_tv(),
            Alvo::Esta(id) | Alvo::AMesma(id) => {
                self.computador.saidas.iter().find(|s| s.id == *id)
            }
        };
        let certo = match alvo {
            // Sem a TV, o recado é o de que ela sumiu.
            None => match acerto.som {
                Alvo::Nenhum | Alvo::AMesma(_) | Alvo::DoRetrato(_) => true,
                Alvo::DaTv => self.computador.tv().is_none(),
                Alvo::Esta(_) => false,
            },
            Some(saida) if em_uso == Some(saida.id.as_str()) => true,
            Some(saida) => self.maquina.mudar_o_som(&saida.id).is_ok(),
        };
        if agora >= acerto.ate {
            return (!certo).then_some(Recado::SomFicou(acerto.cena));
        }
        acerto.proximo = agora + INTERVALO_DO_ACERTO;
        self.acerto = Some(acerto);
        None
    }

    /// Com a imagem na TV, alguém tem de notar se ela some. Na mesa não há o
    /// que vigiar, e o aplicativo dorme.
    fn vigiar_a_tv(&mut self, cenas: &Cenas, agora: Instant) {
        let usa = self
            .ultima
            .and_then(|id| cenas.cena(id))
            .is_some_and(|cena| cena.imagem.usa_a_tv());
        self.proxima_da_tv = usa.then(|| agora + INTERVALO_DA_TV);
        if !usa {
            self.tv_sumida_desde = None;
        }
    }

    fn conferir_a_tv(&mut self, cenas: &Cenas, agora: Instant) -> Option<Recado> {
        if self.computador.tv().is_some() {
            self.tv_sumida_desde = None;
            return None;
        }
        let desde = *self.tv_sumida_desde.get_or_insert(agora);
        if agora.saturating_duration_since(desde) < TV_SUMIDA {
            return None;
        }
        self.tv_sumida_desde = None;
        if let Some(aberta) = self.aberta.take() {
            self.desfazer(cenas, aberta.retrato, agora);
        }
        let mesa = cenas.cena(MESA)?.clone();
        self.trocar(cenas, &mesa, agora);
        Some(Recado::TvSumiu)
    }

    /// O aplicativo vai fechar: uma troca sem resposta é desfeita antes.
    pub fn encerrar(&mut self, cenas: &Cenas, agora: Instant) {
        if let Some(aberta) = self.aberta.take() {
            self.desfazer(cenas, aberta.retrato, agora);
        }
    }
}

#[cfg(test)]
mod testes {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::monitores::cenas::SaidaEscolhida;
    use crate::monitores::computador::testes::modo;
    use crate::monitores::imaginaria::{Imaginaria, Mundo};

    const SOFA: u32 = 3;
    const OS_DOIS: u32 = 2;

    #[derive(Default)]
    struct RedeDeTeste {
        feitos: Arc<Mutex<Vec<&'static str>>>,
        falha: bool,
    }

    impl Rede for RedeDeTeste {
        fn guardar(&mut self, retrato: &str) -> Result<(), String> {
            assert!(!retrato.is_empty());
            self.feitos.lock().expect("lista").push("guardar");
            if self.falha {
                Err("disco cheio".to_owned())
            } else {
                Ok(())
            }
        }

        fn sinal_de_vida(&mut self) {}

        fn soltar(&mut self) {
            self.feitos.lock().expect("lista").push("soltar");
        }
    }

    struct Bancada {
        troca: Troca,
        mundo: Arc<Mutex<Mundo>>,
        rede: Arc<Mutex<Vec<&'static str>>>,
        cenas: Cenas,
        zero: Instant,
    }

    impl Bancada {
        fn nova() -> Self {
            Self::com_a_rede(false)
        }

        fn com_a_rede(falha: bool) -> Self {
            let maquina = Imaginaria::nova();
            let mundo = maquina.mundo();
            let rede = RedeDeTeste {
                falha,
                ..RedeDeTeste::default()
            };
            let feitos = Arc::clone(&rede.feitos);
            let mut troca = Troca::nova(Box::new(maquina), Box::new(rede));
            troca.olhar();
            Self {
                cenas: Cenas::padrao(&troca.computador().mesa_de_agora()),
                troca,
                mundo,
                rede: feitos,
                zero: Instant::now(),
            }
        }

        fn mundo<T>(&self, f: impl FnOnce(&mut Mundo) -> T) -> T {
            f(&mut self.mundo.lock().expect("mundo"))
        }

        /// As telas com imagem, o som em uso e o HDR, como o computador está.
        fn como_esta(&self) -> (Vec<String>, String, bool) {
            self.mundo(|m| {
                let acesas: Vec<_> = m.computador.telas.iter().filter(|t| t.ativa).collect();
                (
                    acesas.iter().map(|t| t.id.clone()).collect(),
                    m.computador.saida_em_uso.clone().unwrap_or_default(),
                    acesas.iter().any(|t| t.hdr == Some(true)),
                )
            })
        }

        fn ir(&mut self, id: u32, segundos: u64) -> Option<Recado> {
            self.troca.ir(&self.cenas, id, self.em(segundos))
        }

        fn em(&self, segundos: u64) -> Instant {
            self.zero + Duration::from_secs(segundos)
        }

        /// Deixa o tempo passar até `segundos`, acordando só quando a troca
        /// pede, e devolve os recados.
        fn ate(&mut self, segundos: u64) -> Vec<Recado> {
            let fim = self.em(segundos);
            let mut recados = Vec::new();
            while let Some(quando) = self.troca.acordar_em().filter(|q| *q <= fim) {
                recados.extend(self.troca.passar_o_tempo(&self.cenas, quando));
            }
            recados
        }

        fn rede(&self) -> Vec<&'static str> {
            std::mem::take(&mut *self.rede.lock().expect("lista"))
        }
    }

    fn certo(telas: &[&str], som: &str, hdr: bool) -> (Vec<String>, String, bool) {
        (
            telas.iter().map(|t| (*t).to_owned()).collect(),
            som.to_owned(),
            hdr,
        )
    }

    #[test]
    fn ir_ao_sofa_muda_imagem_hdr_e_som_e_pergunta() {
        let mut b = Bancada::nova();
        let antes = b.como_esta();
        assert_eq!(b.ir(SOFA, 0), Some(Recado::Perguntando(SOFA)));
        let pergunta = b.troca.pergunta().expect("a pergunta");
        assert_eq!(
            (pergunta.origem, pergunta.ate),
            (Some(MESA), b.zero + PERGUNTA)
        );
        // O som da TV só aparece alguns segundos depois da imagem.
        assert_eq!(b.como_esta(), certo(&["tv"], &antes.1, true));
        b.mundo(Mundo::mostrar_o_som_da_tv);
        assert_eq!(b.ate(3), []);
        assert_eq!(b.como_esta(), certo(&["tv"], "som da tv", true));
        // Nada gravado no sistema até a resposta.
        assert!(!b.mundo(|m| m.firmado));
        assert_eq!(b.rede(), ["guardar"]);
        assert_eq!(
            b.troca.responder(true, &b.cenas, b.em(4)),
            Some(Recado::NaCena(SOFA))
        );
        assert!(b.mundo(|m| m.firmado));
        assert_eq!(b.rede(), ["soltar"]);
        assert_eq!(b.ate(20), []);
        assert_eq!(b.troca.agora(&b.cenas), Some(SOFA));
    }

    #[test]
    fn sem_resposta_tudo_volta_como_estava() {
        let mut b = Bancada::nova();
        b.mundo(|m| m.computador.telas[0].modo = Some(modo(1920, 1080, 60)));
        let antes = b.mundo(|m| m.computador.clone());
        b.ir(SOFA, 0);
        b.mundo(Mundo::mostrar_o_som_da_tv);
        assert_eq!(b.ate(14), []);
        assert_eq!(
            b.ate(15),
            [Recado::SemResposta {
                cena: SOFA,
                na_tv: true
            }]
        );
        let depois = b.mundo(|m| m.computador.clone());
        assert_eq!(depois.telas, antes.telas);
        assert_eq!(depois.saida_em_uso, antes.saida_em_uso);
        assert!(!b.mundo(|m| m.firmado));
        assert_eq!(b.rede(), ["guardar", "soltar"]);
        assert_eq!(b.troca.pergunta(), None);
        b.ate(40);
        assert_eq!(b.troca.acordar_em(), None, "na mesa, o aplicativo dorme");
    }

    #[test]
    fn responder_nao_volta_na_hora() {
        let mut b = Bancada::nova();
        let antes = b.como_esta();
        b.ir(SOFA, 0);
        assert_eq!(
            b.troca.responder(false, &b.cenas, b.em(2)),
            Some(Recado::DeVolta(Some(MESA)))
        );
        assert_eq!(b.como_esta(), antes);
        // Uma resposta atrasada não faz nada.
        assert_eq!(b.troca.responder(true, &b.cenas, b.em(3)), None);
    }

    #[test]
    fn com_a_pergunta_aberta_pedir_a_mesa_volta_e_outra_cena_mantem_a_origem() {
        let mut b = Bancada::nova();
        let antes = b.como_esta();
        b.ir(SOFA, 0);
        assert_eq!(b.ir(MESA, 1), Some(Recado::DeVolta(Some(MESA))));
        assert_eq!(b.como_esta(), antes);

        let filme = b.cenas.nova(SOFA).expect("cabe");
        b.cenas.mudar(filme, |c| c.imagem = Imagem::Igual);
        b.ir(SOFA, 2);
        assert_eq!(b.ir(filme, 5), Some(Recado::Perguntando(filme)));
        let pergunta = b.troca.pergunta().expect("a pergunta");
        assert_eq!(pergunta.origem, Some(MESA));
        assert_eq!(pergunta.ate, b.em(5) + PERGUNTA);
        b.ate(30);
        assert_eq!(b.como_esta(), antes);
    }

    #[test]
    fn a_esquerda_vai_para_a_mesa_mesmo_vindo_de_outra_cena() {
        let mut b = Bancada::nova();
        b.ir(OS_DOIS, 0);
        b.ir(SOFA, 1);
        assert_eq!(b.ir(MESA, 2), Some(Recado::NaCena(MESA)));
        assert_eq!(b.como_esta().0, ["mesa"]);
        assert_eq!(b.troca.pergunta(), None);
    }

    #[test]
    fn cena_sem_pergunta_vale_na_hora() {
        let mut b = Bancada::nova();
        assert_eq!(b.ir(OS_DOIS, 0), Some(Recado::NaCena(OS_DOIS)));
        assert_eq!(b.como_esta().0, ["mesa", "tv"]);
        assert_eq!(b.rede(), ["guardar", "soltar"]);
        assert!(b.mundo(|m| m.firmado));
        assert_eq!(b.ir(OS_DOIS, 9), Some(Recado::JaEstava(OS_DOIS)));
        assert_eq!(b.rede(), [""; 0]);
    }

    #[test]
    fn mudar_so_o_som_nao_pisca_a_tela_nem_pergunta() {
        let mut b = Bancada::nova();
        let id = b.cenas.nova(MESA).expect("cabe");
        b.cenas.mudar(id, |c| {
            c.som = Som::Saida(SaidaEscolhida::nova("som da mesa", ""));
            c.confirmar = true;
        });
        assert_eq!(b.ir(id, 0), Some(Recado::NaCena(id)));
        assert_eq!(b.como_esta().1, "som da mesa");
        assert_eq!(b.mundo(|m| m.ligadas), 0);
        // E cada cena guarda o som dela: voltar para a mesa volta o som.
        assert_eq!(b.ir(MESA, 20), Some(Recado::NaCena(MESA)));
        assert_eq!(b.como_esta().1, "fone");
        assert_eq!(b.troca.agora(&b.cenas), Some(MESA));
    }

    #[test]
    fn a_resolucao_da_cena_vale_e_a_que_o_monitor_recusa_nao_desfaz_a_troca() {
        let mut b = Bancada::nova();
        b.cenas.mudar(SOFA, |c| {
            c.modo = Some(modo(3840, 2160, 60));
            c.confirmar = false;
        });
        b.ir(SOFA, 0);
        assert_eq!(
            b.mundo(|m| m.computador.telas[1].modo),
            Some(modo(3840, 2160, 60))
        );
        b.ir(MESA, 20);
        b.cenas.mudar(SOFA, |c| c.modo = Some(modo(7680, 4320, 60)));
        assert_eq!(b.ir(SOFA, 40), Some(Recado::NaCena(SOFA)));
        assert_eq!(b.como_esta().0, ["tv"]);
    }

    #[test]
    fn sem_a_tv_nada_muda() {
        let mut b = Bancada::nova();
        b.mundo(|m| m.computador.telas.truncate(1));
        let antes = b.como_esta();
        assert_eq!(b.ir(SOFA, 0), Some(Recado::SemTv(SOFA)));
        assert_eq!(b.como_esta(), antes);
        assert_eq!(b.rede(), [""; 0]);
    }

    #[test]
    fn se_nao_da_para_guardar_a_volta_nada_muda() {
        let mut b = Bancada::com_a_rede(true);
        let antes = b.como_esta();
        assert_eq!(b.ir(SOFA, 0), Some(Recado::Recusou(SOFA)));
        assert_eq!(b.como_esta(), antes);
        assert_eq!(b.mundo(|m| m.ligadas), 0);
    }

    #[test]
    fn se_o_sistema_recusa_a_imagem_volta_e_a_rede_e_solta() {
        let mut b = Bancada::nova();
        let antes = b.como_esta();
        b.mundo(|m| m.recusar_a_troca = true);
        assert_eq!(b.ir(SOFA, 0), Some(Recado::Recusou(SOFA)));
        assert_eq!(b.como_esta(), antes);
        assert_eq!(b.rede(), ["guardar", "soltar"]);
        assert_eq!(b.ate(20), []);
        assert_eq!(b.troca.acordar_em(), None);
    }

    #[test]
    fn se_o_retrato_nao_volta_a_imagem_vai_para_a_mesa() {
        let mut b = Bancada::nova();
        b.ir(OS_DOIS, 0);
        b.ir(SOFA, 10);
        b.mundo(|m| m.recusar_a_volta = true);
        b.troca.responder(false, &b.cenas, b.em(11));
        assert_eq!(b.como_esta().0, ["mesa"]);
    }

    #[test]
    fn a_tv_que_some_devolve_a_imagem_a_mesa() {
        for confirmada in [false, true] {
            let mut b = Bancada::nova();
            b.ir(SOFA, 0);
            if confirmada {
                b.troca.responder(true, &b.cenas, b.em(1));
            }
            b.mundo(|m| m.computador.telas.truncate(1));
            // Um piscar da TV não conta.
            assert_eq!(b.ate(5), []);
            assert_eq!(b.ate(12), [Recado::TvSumiu], "{confirmada}");
            assert_eq!(b.como_esta().0, ["mesa"]);
            assert_eq!(b.troca.pergunta(), None);
            b.ate(60);
            assert_eq!(b.troca.acordar_em(), None);
        }
    }

    #[test]
    fn se_a_saida_da_cena_nao_aparece_a_pessoa_fica_sabendo() {
        let mut b = Bancada::nova();
        b.ir(SOFA, 0);
        b.troca.responder(true, &b.cenas, b.em(1));
        assert_eq!(b.ate(9), [Recado::SomFicou(SOFA)]);
        assert_eq!(b.como_esta().1, "fone");
    }

    #[test]
    fn continua_onde_esta_resiste_ao_sistema_que_muda_a_saida_sozinho() {
        let mut b = Bancada::nova();
        b.ir(OS_DOIS, 0);
        b.mundo(|m| {
            m.mostrar_o_som_da_tv();
            m.computador.saida_em_uso = Some("som da tv".to_owned());
        });
        assert_eq!(b.ate(9), []);
        assert_eq!(b.como_esta().1, "fone");
    }

    #[test]
    fn fechar_o_aplicativo_com_a_pergunta_aberta_volta_antes() {
        let mut b = Bancada::nova();
        let antes = b.como_esta();
        b.ir(SOFA, 0);
        b.troca.encerrar(&b.cenas, b.em(9));
        assert_eq!(b.como_esta(), antes);
        assert_eq!(b.rede(), ["guardar", "soltar"]);
        // Sem pergunta, fechar não mexe em nada.
        b.ir(OS_DOIS, 1);
        b.troca.encerrar(&b.cenas, b.em(9));
        assert_eq!(b.como_esta().0, ["mesa", "tv"]);
    }

    #[test]
    fn uma_vibracao_quando_deu_certo_e_duas_quando_voltou() {
        assert_eq!(Recado::NaCena(1).pulsos(), 1);
        assert_eq!(Recado::Perguntando(1).pulsos(), 1);
        assert_eq!(Recado::DeVolta(None).pulsos(), 2);
        assert_eq!(Recado::SemTv(1).pulsos(), 2);
        assert_eq!(Recado::SomFicou(1).pulsos(), 0);
    }
}
