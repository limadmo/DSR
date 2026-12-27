//! A ligação da interface com o residente (issue 51).
//!
//! A interface é um processo filho do residente, e o canal são a entrada e a
//! saída padrão dela ([`crate::canal`]). Uma thread lê o que o residente
//! manda: o estado do serviço fica guardado, pronto para a janela ler a cada
//! quadro, e o resto vira [`Recado`] para a janela atender. O que a janela
//! manda sai na hora, da thread dela.
//!
//! A thread de leitura é quem acorda a janela: um estado que o serviço avisou
//! vale um quadro conforme [`super::quadro_do_aviso`], e um recado vale
//! sempre. A resposta a um [`ParaOResidente::Quadro`] não acorda ninguém,
//! porque foi um quadro que a pediu.

use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use eframe::egui;

use crate::canal::{self, Ola, ParaAInterface, ParaOResidente};
use crate::idioma::{com, t};
use crate::monitores::mensagens::Situacao;
use crate::servico::Estado;

/// Quanto esperar pela primeira mensagem do residente. Ele a manda assim que
/// abre a interface; sem ela, este processo não foi aberto por um residente.
const ESPERA_PELO_OLA: Duration = Duration::from_secs(5);

/// A janela de agora. Ela pode ser refeita ([`super::refazer`]).
type Janela = Arc<Mutex<Option<egui::Context>>>;

/// O que o residente pede à janela.
#[derive(Debug, Clone, PartialEq)]
pub enum Recado {
    /// Vir para a frente.
    Mostrar,
    /// Fechar: o aplicativo está encerrando, ou o residente sumiu.
    Fechar,
    /// Problema ao gravar os ajustes, ou `None` quando voltou a dar certo.
    AvisoDosAjustes(Option<String>),
    /// Os monitores, as cenas ou a cena de agora mudaram.
    Monitores(Box<Situacao>),
}

/// A ligação com o residente.
pub struct Ligacao {
    /// O estado mais recente que o residente mandou.
    estado: Arc<Mutex<Estado>>,
    /// Por onde as mensagens saem.
    saida: Mutex<Box<dyn Write + Send>>,
    recados: Receiver<Recado>,
    /// A janela, para a thread de leitura acordá-la. Só existe depois que o
    /// eframe a cria.
    janela: Janela,
    /// A janela está à vista (e não minimizada).
    a_vista: Arc<AtomicBool>,
}

impl Ligacao {
    /// Liga-se ao residente que abriu este processo e espera o olá dele.
    ///
    /// # Errors
    ///
    /// Este processo não foi aberto por um residente, ou o residente é de
    /// outra versão.
    pub fn com_o_residente() -> Result<(Self, Ola), String> {
        Self::sobre(io::stdin(), io::stdout())
    }

    /// Liga-se por um par de fluxos qualquer.
    fn sobre(
        entrada: impl Read + Send + 'static,
        saida: impl Write + Send + 'static,
    ) -> Result<(Self, Ola), String> {
        let estado = Arc::new(Mutex::new(Estado::default()));
        let janela = Janela::default();
        let a_vista = Arc::new(AtomicBool::new(true));
        let (envia_ola, ola) = mpsc::channel();
        let (envia_recado, recados) = mpsc::channel();
        let leitor = Leitor {
            estado: Arc::clone(&estado),
            recados: envia_recado,
            janela: Arc::clone(&janela),
            a_vista: Arc::clone(&a_vista),
        };
        thread::Builder::new()
            .name("do residente".to_owned())
            .spawn(move || leitor.ler(entrada, &envia_ola))
            .map_err(|e| com(t().erro_thread_do_canal, &[&e]))?;
        let ola = ola
            .recv_timeout(ESPERA_PELO_OLA)
            .map_err(|_| t().erro_sem_resposta.to_owned())??;
        let ligacao = Self {
            estado,
            saida: Mutex::new(Box::new(saida)),
            recados,
            janela,
            a_vista,
        };
        Ok((ligacao, *ola))
    }

    /// A janela existe: daqui em diante a thread de leitura a acorda.
    pub fn acordar(&self, janela: &egui::Context) {
        *travar(&self.janela) = Some(janela.clone());
    }

    /// Cópia do estado mais recente.
    pub fn estado(&self) -> Estado {
        travar(&self.estado).clone()
    }

    /// Manda uma mensagem ao residente. Se ele já fechou o canal, a mensagem
    /// se perde, e o [`Recado::Fechar`] que a thread de leitura dá fecha a
    /// janela.
    pub fn enviar(&self, mensagem: ParaOResidente) {
        let _ = canal::escrever(&mut *travar(&self.saida), &mensagem.para_bytes());
    }

    /// Diz ao residente se a janela está à vista. Só manda quando muda.
    pub fn avisar_a_vista(&self, a_vista: bool) {
        if self.a_vista.swap(a_vista, Ordering::Relaxed) != a_vista {
            self.enviar(ParaOResidente::AVista(a_vista));
        }
    }

    /// O próximo recado do residente, se há algum esperando.
    pub fn recado(&self) -> Option<Recado> {
        self.recados.try_recv().ok()
    }
}

/// O lado da thread de leitura.
struct Leitor {
    estado: Arc<Mutex<Estado>>,
    recados: Sender<Recado>,
    janela: Janela,
    a_vista: Arc<AtomicBool>,
}

impl Leitor {
    fn janela(&self) -> Option<egui::Context> {
        travar(&self.janela).clone()
    }

    /// Lê até o residente fechar o canal. A primeira mensagem tem de ser o
    /// olá, que vai por `ola`; as outras são atendidas aqui.
    fn ler(self, mut entrada: impl Read, ola: &Sender<Result<Box<Ola>, String>>) {
        let primeira = match proxima(&mut entrada) {
            Ok(Some(ParaAInterface::Ola(primeira))) => {
                *travar(&self.estado) = primeira.estado.clone();
                Ok(primeira)
            }
            Ok(Some(_)) => Err(t().erro_conversa_pelo_meio.to_owned()),
            Ok(None) => Err(t().erro_canal_fechado.to_owned()),
            Err(erro) => Err(erro),
        };
        let comecou = primeira.is_ok();
        if ola.send(primeira).is_err() || !comecou {
            return;
        }
        loop {
            match proxima(&mut entrada) {
                Ok(Some(ParaAInterface::Estado { mudanca, estado })) => {
                    *travar(&self.estado) = *estado;
                    if let (Some(mudanca), Some(janela)) = (mudanca, self.janela()) {
                        let a_vista = self.a_vista.load(Ordering::Relaxed);
                        let em_foco = janela.input(|i| i.focused);
                        if let Some(espera) = super::quadro_do_aviso(mudanca, a_vista, em_foco) {
                            janela.request_repaint_after(espera);
                        }
                    }
                }
                Ok(Some(ParaAInterface::Monitores(situacao))) => {
                    self.dar(Recado::Monitores(situacao));
                }
                Ok(Some(ParaAInterface::Mostrar)) => self.dar(Recado::Mostrar),
                Ok(Some(ParaAInterface::Fechar)) => self.dar(Recado::Fechar),
                Ok(Some(ParaAInterface::AvisoDosAjustes(aviso))) => {
                    self.dar(Recado::AvisoDosAjustes(aviso));
                }
                // Um segundo olá não muda nada.
                Ok(Some(ParaAInterface::Ola(_))) => {}
                // O residente fechou o canal ou mandou o que não se entende:
                // sem ele a janela não tem o que mostrar.
                Ok(None) | Err(_) => {
                    self.dar(Recado::Fechar);
                    return;
                }
            }
        }
    }

    /// Entrega um recado e acorda a janela para atendê-lo.
    fn dar(&self, recado: Recado) {
        let _ = self.recados.send(recado);
        if let Some(janela) = self.janela() {
            janela.request_repaint();
        }
    }
}

/// A próxima mensagem do residente. `None` quando ele fechou o canal.
fn proxima(entrada: &mut impl Read) -> Result<Option<ParaAInterface>, String> {
    let Some(corpo) = canal::ler(entrada).map_err(|e| com(t().erro_canal, &[&e]))? else {
        return Ok(None);
    };
    ParaAInterface::de_bytes(&corpo)
        .map(Some)
        .map_err(|e| e.to_string())
}

fn travar<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
pub(super) mod testes {
    use super::*;
    use crate::canal::VERSAO;
    use crate::guardados::Guardados;
    use crate::servico::{Conexao, Mudanca};
    use std::io::{PipeReader, PipeWriter};
    use std::time::Instant;

    fn ola() -> ParaAInterface {
        ParaAInterface::Ola(Box::new(Ola {
            ajustes: Guardados {
                leds_de_jogador: 0b1_0001,
                ..Guardados::default()
            },
            aviso_dos_ajustes: None,
            aviso_do_inicio: None,
            aviso_da_bandeja: Some("sem bandeja".to_owned()),
            estado: Estado {
                apertos_do_mudo: 4,
                ..Estado::default()
            },
        }))
    }

    /// O lado do residente de uma ligação de teste: o que ele escreve a
    /// interface lê, e o que a interface escreve ele lê.
    pub(in crate::interface) struct Residente {
        para_a_interface: PipeWriter,
        da_interface: PipeReader,
    }

    impl Residente {
        fn mandar(&mut self, mensagem: &ParaAInterface) {
            canal::escrever(&mut self.para_a_interface, &mensagem.para_bytes()).expect("escrever");
        }

        fn receber(&mut self) -> ParaOResidente {
            let corpo = canal::ler(&mut self.da_interface)
                .expect("ler")
                .expect("mensagem");
            ParaOResidente::de_bytes(&corpo).expect("mensagem da interface")
        }

        /// Tudo o que a interface mandou, depois que ela acabou.
        pub(in crate::interface) fn tudo(mut self) -> Vec<ParaOResidente> {
            let mut recebidas = Vec::new();
            while let Some(corpo) = canal::ler(&mut self.da_interface).expect("ler") {
                recebidas.push(ParaOResidente::de_bytes(&corpo).expect("mensagem da interface"));
            }
            recebidas
        }
    }

    /// Uma ligação já com o olá trocado.
    pub(in crate::interface) fn ligados() -> (Ligacao, Ola, Residente) {
        let (entrada, para_a_interface) = io::pipe().expect("cano");
        let (da_interface, saida) = io::pipe().expect("cano");
        let mut residente = Residente {
            para_a_interface,
            da_interface,
        };
        residente.mandar(&ola());
        let (ligacao, ola) = Ligacao::sobre(entrada, saida).expect("ligação");
        (ligacao, ola, residente)
    }

    /// Espera até `pronto` valer, por no máximo dois segundos.
    fn esperar(mut pronto: impl FnMut() -> bool) {
        let prazo = Instant::now() + Duration::from_secs(2);
        while !pronto() {
            assert!(Instant::now() < prazo, "não aconteceu a tempo");
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn o_ola_traz_os_ajustes_e_o_estado_do_mesmo_instante() {
        let (ligacao, ola, _residente) = ligados();
        assert_eq!(ola.ajustes.leds_de_jogador, 0b1_0001);
        assert_eq!(ola.aviso_da_bandeja.as_deref(), Some("sem bandeja"));
        // O estado do olá já é o que a janela lê no primeiro quadro.
        assert_eq!(ligacao.estado().apertos_do_mudo, 4);
        assert_eq!(ligacao.estado(), ola.estado);
    }

    #[test]
    fn o_estado_que_chega_fica_pronto_para_o_proximo_quadro() {
        let (ligacao, _ola, mut residente) = ligados();
        let novo = Estado {
            conexao: Conexao::SemHid("sem acesso".to_owned()),
            relatorios_por_segundo: 250,
            ..Estado::default()
        };
        // Com aviso do serviço ou como resposta a um quadro, o estado fica.
        for mudanca in [Some(Mudanca::Situacao), None] {
            let estado = Estado {
                apertos_do_mudo: if mudanca.is_some() { 1 } else { 2 },
                ..novo.clone()
            };
            residente.mandar(&ParaAInterface::Estado {
                mudanca,
                estado: Box::new(estado.clone()),
            });
            esperar(|| ligacao.estado() == estado);
        }
    }

    #[test]
    fn o_que_a_janela_manda_chega_ao_residente_na_ordem() {
        let (ligacao, _ola, mut residente) = ligados();
        ligacao.enviar(ParaOResidente::Quadro);
        ligacao.enviar(ParaOResidente::ZerarSensores);
        assert_eq!(residente.receber(), ParaOResidente::Quadro);
        assert_eq!(residente.receber(), ParaOResidente::ZerarSensores);
    }

    #[test]
    fn a_vista_so_e_avisada_quando_muda() {
        let (ligacao, _ola, mut residente) = ligados();
        // A janela nasce à vista: dizer de novo não manda nada.
        ligacao.avisar_a_vista(true);
        ligacao.avisar_a_vista(false);
        ligacao.avisar_a_vista(false);
        ligacao.avisar_a_vista(true);
        ligacao.enviar(ParaOResidente::Quadro);
        assert_eq!(residente.receber(), ParaOResidente::AVista(false));
        assert_eq!(residente.receber(), ParaOResidente::AVista(true));
        assert_eq!(residente.receber(), ParaOResidente::Quadro);
    }

    #[test]
    fn os_recados_chegam_a_janela() {
        let (ligacao, _ola, mut residente) = ligados();
        assert_eq!(ligacao.recado(), None);
        residente.mandar(&ParaAInterface::Mostrar);
        residente.mandar(&ParaAInterface::AvisoDosAjustes(Some(
            "disco cheio".to_owned(),
        )));
        let mut recados = Vec::new();
        esperar(|| {
            recados.extend(ligacao.recado());
            recados.len() == 2
        });
        assert_eq!(
            recados,
            [
                Recado::Mostrar,
                Recado::AvisoDosAjustes(Some("disco cheio".to_owned()))
            ]
        );
    }

    #[test]
    fn sem_o_residente_a_janela_recebe_o_recado_de_fechar() {
        let (ligacao, _ola, residente) = ligados();
        drop(residente);
        let mut recado = None;
        esperar(|| {
            recado = ligacao.recado();
            recado.is_some()
        });
        assert_eq!(recado, Some(Recado::Fechar));
        // Mandar depois disso não é erro nem pânico.
        ligacao.enviar(ParaOResidente::Quadro);
    }

    /// Uma ligação com uma janela de teste, e por onde saber se a janela foi
    /// acordada. O egui só avisa do primeiro pedido de quadro enquanto
    /// nenhum quadro roda: cada caso usa uma janela nova.
    fn com_janela() -> (Ligacao, Residente, Receiver<()>) {
        let (ligacao, _ola, residente) = ligados();
        let janela = egui::Context::default();
        let (envia, acordadas) = mpsc::channel();
        janela.set_request_repaint_callback(move |_| {
            let _ = envia.send(());
        });
        ligacao.acordar(&janela);
        (ligacao, residente, acordadas)
    }

    fn estado_numero(numero: u32) -> Estado {
        Estado {
            relatorios_por_segundo: numero,
            ..Estado::default()
        }
    }

    #[test]
    fn a_resposta_a_um_quadro_guarda_o_estado_sem_acordar_a_janela() {
        let (ligacao, mut residente, acordadas) = com_janela();
        residente.mandar(&ParaAInterface::Estado {
            mudanca: None,
            estado: Box::new(estado_numero(1)),
        });
        esperar(|| ligacao.estado() == estado_numero(1));
        assert!(acordadas.try_recv().is_err());
    }

    #[test]
    fn o_estado_que_o_servico_avisou_acorda_a_janela() {
        for mudanca in [Mudanca::Situacao, Mudanca::Teclas] {
            let (ligacao, mut residente, acordadas) = com_janela();
            residente.mandar(&ParaAInterface::Estado {
                mudanca: Some(mudanca),
                estado: Box::new(estado_numero(1)),
            });
            acordadas
                .recv_timeout(Duration::from_secs(2))
                .expect("a janela devia acordar");
            assert_eq!(ligacao.estado(), estado_numero(1));
        }
    }

    #[test]
    fn minimizada_a_janela_nao_acorda_com_as_teclas_mas_acorda_com_um_recado() {
        let (ligacao, mut residente, acordadas) = com_janela();
        ligacao.avisar_a_vista(false);
        residente.mandar(&ParaAInterface::Estado {
            mudanca: Some(Mudanca::Teclas),
            estado: Box::new(estado_numero(2)),
        });
        esperar(|| ligacao.estado() == estado_numero(2));
        assert!(acordadas.try_recv().is_err());
        residente.mandar(&ParaAInterface::Mostrar);
        acordadas
            .recv_timeout(Duration::from_secs(2))
            .expect("o recado devia acordar");
        assert_eq!(ligacao.recado(), Some(Recado::Mostrar));
    }

    #[test]
    fn quem_nao_comeca_pelo_ola_nao_e_o_residente() {
        // Outra mensagem no lugar do olá.
        let (entrada, mut escrita) = io::pipe().expect("cano");
        canal::escrever(&mut escrita, &ParaAInterface::Mostrar.para_bytes()).expect("escrever");
        assert!(Ligacao::sobre(entrada, io::sink()).is_err());

        // Canal fechado sem dizer nada.
        let (entrada, escrita) = io::pipe().expect("cano");
        drop(escrita);
        assert!(Ligacao::sobre(entrada, io::sink()).is_err());

        // Lixo.
        let (entrada, mut escrita) = io::pipe().expect("cano");
        escrita
            .write_all(b"GET / HTTP/1.1\r\n\r\n")
            .expect("escrever");
        drop(escrita);
        assert!(Ligacao::sobre(entrada, io::sink()).is_err());
    }

    #[test]
    fn o_residente_de_outra_versao_e_recusado_com_a_explicacao() {
        let (entrada, mut escrita) = io::pipe().expect("cano");
        let mut corpo = ola().para_bytes();
        corpo[1..3].copy_from_slice(&(VERSAO + 1).to_le_bytes());
        canal::escrever(&mut escrita, &corpo).expect("escrever");
        let Err(erro) = Ligacao::sobre(entrada, io::sink()) else {
            panic!("devia recusar");
        };
        assert!(erro.contains("outra versão"), "{erro}");
    }
}
