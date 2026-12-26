//! O residente (issue 51): o processo que fica sempre ligado.
//!
//! É ele que a pessoa abre e que começa com o sistema. Cuida do controle
//! ([`crate::servico`]), guarda os ajustes ([`crate::guardados`]), mora na
//! bandeja ([`crate::bandeja`]) e garante a cópia única
//! ([`crate::instancia`]). Não desenha nada e não carrega nada de vídeo: o
//! laço de eventos dele não tem janela, e parado ele fica dormindo.
//!
//! A janela é outro processo, do mesmo executável, que o residente abre
//! quando pedem (clique no ícone, ou o aplicativo aberto de novo) e que
//! termina quando a janela fecha. Os dois conversam pelo canal
//! ([`crate::canal`]): a interface diz o que a pessoa escolheu, e o residente
//! aplica no controle, guarda e devolve o estado.
//!
//! Quem decide é uma thread só, a do laço de eventos: o serviço, a bandeja,
//! as outras cópias do aplicativo e a interface só mandam [`Aviso`]s para
//! ela. A exceção é o estado que a janela pede a cada quadro, que a thread
//! que lê a interface responde sozinha, para a janela ao vivo não acordar o
//! laço dezenas de vezes por segundo. As regras que não dependem de laço, de
//! processo nem de arquivo ficam em [`Escolhas`], que é testada sozinha.

use std::io::{BufReader, Write};
use std::net::TcpListener;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

use crate::bandeja::{Bandeja, Pedido};
use crate::canal::{self, Escolhido, Ola, ParaAInterface, ParaOResidente};
use crate::guardados::Guardados;
use crate::idioma::{self, com, t};
use crate::inicio;
use crate::instancia;
use crate::monitores::avisos::EmOutroProcesso;
use crate::monitores::imaginaria::{Imaginaria, SemRede};
use crate::monitores::mensagens::{DaTela, Situacao};
use crate::monitores::trabalho::{Monitores, Pecas, Pedido as AosMonitores};
use crate::monitores::troca::{Maquina, Rede};
use crate::monitores::volta::RedeDeVerdade;
use crate::servico::{
    Comando, Conexao, Desejado, Estado, Mudanca, Servico, Vigia, nome_do_transporte,
};
use crate::sistema;

/// Argumento com que o residente abre o processo da interface.
pub const MODO_INTERFACE: &str = "--interface";
/// Quanto esperar, depois da primeira mudança ainda não gravada, antes de
/// gravar os ajustes: assim um deslizante arrastado não grava a cada passo.
const ESPERA_PARA_GRAVAR: Duration = Duration::from_millis(500);
/// Ao encerrar, quanto esperar a janela fechar sozinha antes de derrubá-la.
const ESPERA_PELA_JANELA: Duration = Duration::from_secs(3);
/// Ao encerrar, o prazo para a janela e o serviço pararem. Passado ele, o
/// processo sai de qualquer jeito (issue 61).
const PRAZO_PARA_SAIR: Duration = Duration::from_secs(12);
/// Mensagens que podem esperar na fila para a interface. Se ela parar de
/// ler, as que passarem disso são descartadas, e o residente não trava.
const FILA_PARA_A_INTERFACE: usize = 256;

/// O que acorda o residente.
#[derive(Debug)]
enum Aviso {
    /// O serviço do controle mudou de estado.
    Servico(Mudanca),
    /// A bandeja ou outra cópia do aplicativo pediu algo.
    Pedido(Pedido),
    /// A interface de número tal mandou uma mensagem.
    DaInterface(u64, ParaOResidente),
    /// A interface de número tal terminou.
    InterfaceSaiu(u64),
    /// Os monitores, as cenas ou a cena de agora mudaram.
    Monitores(Box<Situacao>),
}

/// O que a pessoa escolheu, como vale agora, e o que falta gravar.
///
/// Quem manda aqui é a interface, quando está aberta, e o botão de mudo do
/// controle, sempre. A gravação é a única que existe: a interface não grava
/// os ajustes.
#[derive(Debug)]
struct Escolhas {
    /// Os ajustes em vigor.
    ajustes: Guardados,
    /// O medidor de voz, que só vale com a janela aberta e não fica
    /// guardado.
    medidor_de_voz: bool,
    /// Os ajustes como estão no arquivo.
    gravados: Guardados,
    /// Quando gravar o que mudou.
    gravar_em: Option<Instant>,
    /// Apertos do botão de mudo já levados em conta em `ajustes`.
    apertos_do_mudo_vistos: u32,
    /// Quedas com o medidor ligado já levadas em conta.
    quedas_com_o_medidor_vistas: u32,
}

impl Escolhas {
    fn novas(ajustes: Guardados) -> Self {
        Self {
            ajustes,
            medidor_de_voz: false,
            gravados: ajustes,
            gravar_em: None,
            apertos_do_mudo_vistos: 0,
            quedas_com_o_medidor_vistas: 0,
        }
    }

    /// O que o controle deve refletir agora.
    fn desejado(&self) -> Desejado {
        Desejado {
            medidor_de_voz: self.medidor_de_voz,
            ..self.ajustes.desejado()
        }
    }

    /// O touchpad como mouse, como está escolhido.
    fn mouse(&self) -> Comando {
        Comando::Mouse {
            ligado: self.ajustes.mouse_ligado,
            ajustes: self.ajustes.ajustes_do_mouse,
        }
    }

    /// O que mandar ao serviço logo que ele começa, além do [`Desejado`] com
    /// que ele já nasce: o mouse ligado da última vez já começa ligado.
    fn ao_comecar(&self) -> Option<Comando> {
        self.ajustes.mouse_ligado.then(|| self.mouse())
    }

    /// A interface mandou o que está na tela. Devolve o que mudou para o
    /// serviço: nada, quando a mensagem só repete o que já valia.
    ///
    /// `estado` é o do serviço agora. O que o controle fez por conta própria
    /// e a interface ainda não tinha visto ao montar a mensagem não é
    /// desfeito: o mudo dela está um aperto atrás, e o medidor que uma queda
    /// desligou não religa.
    fn aplicar(&mut self, escolhido: Escolhido, estado: &Estado, agora: Instant) -> Vec<Comando> {
        let (desejado, mouse) = (self.desejado(), self.mouse());
        self.por_em_dia(estado);
        self.ajustes = escolhido.ajustes;
        let apertos_a_mais = self
            .apertos_do_mudo_vistos
            .wrapping_sub(escolhido.apertos_do_mudo);
        if apertos_a_mais % 2 == 1 {
            self.ajustes.microfone_no_mudo = !self.ajustes.microfone_no_mudo;
        }
        self.medidor_de_voz = escolhido.medidor_de_voz
            && escolhido.quedas_com_o_medidor == self.quedas_com_o_medidor_vistas;
        self.marcar_para_gravar(agora);
        self.o_que_mudou(&desejado, &mouse)
    }

    /// Acompanha o estado novo do serviço. O botão de mudo do controle já
    /// trocou o mudo e a luz na hora; aqui a troca entra nos ajustes, para
    /// ser guardada, e é confirmada com o serviço. Uma queda com o medidor
    /// de voz ligado já o desligou no serviço; aqui ele desliga junto.
    fn acompanhar(&mut self, estado: &Estado, agora: Instant) -> Vec<Comando> {
        let no_mudo = self.ajustes.microfone_no_mudo;
        self.por_em_dia(estado);
        self.marcar_para_gravar(agora);
        if self.ajustes.microfone_no_mudo == no_mudo {
            Vec::new()
        } else {
            vec![Comando::Aplicar(self.desejado())]
        }
    }

    /// Traz para as escolhas o que o controle fez por conta própria desde a
    /// última vez: os apertos do botão de mudo e as quedas com o medidor.
    fn por_em_dia(&mut self, estado: &Estado) {
        let novos = estado
            .apertos_do_mudo
            .wrapping_sub(self.apertos_do_mudo_vistos);
        self.apertos_do_mudo_vistos = estado.apertos_do_mudo;
        if novos % 2 == 1 {
            self.ajustes.microfone_no_mudo = !self.ajustes.microfone_no_mudo;
        }
        if estado.quedas_com_o_medidor != self.quedas_com_o_medidor_vistas {
            self.quedas_com_o_medidor_vistas = estado.quedas_com_o_medidor;
            self.medidor_de_voz = false;
        }
    }

    /// O que mandar ao serviço, dado como estavam o controle e o mouse antes
    /// da mudança.
    fn o_que_mudou(&self, desejado: &Desejado, mouse: &Comando) -> Vec<Comando> {
        let mut comandos = Vec::new();
        if self.desejado() != *desejado {
            comandos.push(Comando::Aplicar(self.desejado()));
        }
        if self.mouse() != *mouse {
            comandos.push(self.mouse());
        }
        comandos
    }

    /// A janela fechou: o medidor de voz, que só ela mostra, desliga.
    fn sem_janela(&mut self) -> Vec<Comando> {
        if std::mem::take(&mut self.medidor_de_voz) {
            vec![Comando::Aplicar(self.desejado())]
        } else {
            Vec::new()
        }
    }

    fn marcar_para_gravar(&mut self, agora: Instant) {
        if self.ajustes == self.gravados {
            self.gravar_em = None;
        } else {
            self.gravar_em.get_or_insert(agora + ESPERA_PARA_GRAVAR);
        }
    }

    /// Quando acordar para gravar, se há o que gravar.
    fn hora_de_gravar(&self) -> Option<Instant> {
        self.gravar_em
    }

    /// Os ajustes a gravar, se já é hora, ou se `sem_esperar` e algo mudou.
    /// Quem recebe grava: aqui eles já contam como gravados, e um erro não
    /// faz insistir a cada volta; a próxima mudança tenta de novo.
    fn para_gravar(&mut self, agora: Instant, sem_esperar: bool) -> Option<Guardados> {
        let na_hora = self.gravar_em.is_some_and(|quando| agora >= quando);
        if !na_hora && !(sem_esperar && self.ajustes != self.gravados) {
            return None;
        }
        self.gravar_em = None;
        self.gravados = self.ajustes;
        Some(self.ajustes)
    }
}

/// Por onde as mensagens vão para a interface.
///
/// É de duas threads: a do laço manda os avisos, e a que lê a interface
/// responde o estado pedido a cada quadro. O último estado mandado fica
/// atrás da mesma trava que a fila, para as duas não se atravessarem.
struct Envio {
    /// Fila da thread que escreve para a interface.
    fila: SyncSender<Vec<u8>>,
    /// O último estado mandado: um [`ParaOResidente::Quadro`] só é
    /// respondido quando algo mudou desde ele.
    ultimo_estado: Mutex<Option<Estado>>,
}

impl Envio {
    /// Põe a mensagem na fila. Com a fila cheia, a interface parou de ler: a
    /// mensagem se perde, e o residente segue.
    fn enviar(&self, mensagem: &ParaAInterface) {
        let _ = self.fila.try_send(mensagem.para_bytes());
    }

    /// A primeira mensagem: o estado dela conta como o último mandado.
    fn enviar_ola(&self, ola: Ola) {
        let mut ultimo = self
            .ultimo_estado
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *ultimo = Some(ola.estado.clone());
        self.enviar(&ParaAInterface::Ola(Box::new(ola)));
    }

    /// Manda o estado. O que o serviço avisou (`mudanca`) vai sempre; a
    /// resposta a um quadro só vai se algo mudou desde o último mandado.
    fn enviar_estado(&self, mudanca: Option<Mudanca>, estado: Estado) {
        let mut ultimo = self
            .ultimo_estado
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if mudanca.is_none() && ultimo.as_ref() == Some(&estado) {
            return;
        }
        self.enviar(&ParaAInterface::Estado {
            mudanca,
            estado: Box::new(estado.clone()),
        });
        *ultimo = Some(estado);
    }
}

/// O processo da interface, enquanto a janela está aberta.
struct Janela {
    /// Número desta abertura, para não confundir com avisos de uma anterior.
    numero: u64,
    filho: Child,
    envio: Arc<Envio>,
}

impl Janela {
    /// A interface fechou a saída dela: está terminando. Espera o fim e, se
    /// ele não vier, derruba.
    fn esperar_o_fim(self) {
        let Self {
            mut filho, envio, ..
        } = self;
        // Sem a fila, a thread de escrita fecha a entrada da interface, e
        // ela encerra sozinha se ainda estiver de pé.
        drop(envio);
        let prazo = Instant::now() + ESPERA_PELA_JANELA;
        while Instant::now() < prazo {
            match filho.try_wait() {
                Ok(None) => thread::sleep(Duration::from_millis(20)),
                Ok(Some(_)) | Err(_) => return,
            }
        }
        let _ = filho.kill();
        let _ = filho.wait();
    }

    /// Derruba o processo que não fechou quando pedido.
    fn derrubar(mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

/// O residente em execução.
struct Residente {
    /// Para as outras threads acordarem esta.
    proxy: EventLoopProxy<Aviso>,
    /// Argumentos que vão adiante para a interface.
    para_a_interface: Vec<String>,
    /// Modo demonstração: nada é lido nem gravado.
    demonstracao: bool,
    /// Abrir a janela logo de início (`--janela`).
    abrir_ao_comecar: bool,
    /// A porta da cópia única, até a thread que a atende começar.
    escuta: Option<TcpListener>,
    servico: Servico,
    /// A troca de monitor pelo controle, onde o sistema a tem.
    monitores: Option<Monitores>,
    /// A última situação deles, para a janela que abrir.
    situacao_dos_monitores: Option<Box<Situacao>>,
    escolhas: Escolhas,
    /// Problema ao ler ou gravar os ajustes.
    aviso_dos_ajustes: Option<String>,
    /// Problema ao preparar o começo com o sistema.
    aviso_do_inicio: Option<String>,
    bandeja: Option<Bandeja>,
    /// Por que o ícone da bandeja não apareceu.
    aviso_da_bandeja: Option<String>,
    /// Por que a janela não abriu da última vez.
    aviso_da_janela: Option<String>,
    janela: Option<Janela>,
    /// A janela está à vista: só assim as teclas do controle valem um aviso.
    /// A thread do serviço lê daqui.
    a_vista: Arc<AtomicBool>,
    /// Número da próxima abertura da janela.
    proxima_janela: u64,
    /// Encerrando: até quando esperar a janela fechar.
    saindo_ate: Option<Instant>,
}

/// Roda o residente até a pessoa escolher "Sair".
///
/// Argumentos aceitos: `--demonstracao` (controle de mentira, sem HID e sem
/// tocar no sistema) e `--janela` (já abre a janela). `--tema=PS5` e
/// `--pagina=Luz` vão adiante para a interface.
///
/// `escuta` é a porta da cópia única: por ela chegam os pedidos das cópias
/// abertas depois desta.
///
/// # Errors
///
/// O sistema não deixou criar o laço de eventos ou a thread do serviço.
pub fn rodar(argumentos: &[String], escuta: Option<TcpListener>) -> Result<(), String> {
    let demonstracao = argumentos.iter().any(|a| a == "--demonstracao");
    // Os ajustes da última vez (issue 26). Antes de ler, traz o que ficou
    // guardado com o nome antigo do aplicativo (issue 48). Na demonstração,
    // nada é lido nem trazido.
    let (ajustes, aviso_dos_ajustes) = if demonstracao {
        (Guardados::default(), None)
    } else {
        let aviso_do_nome_antigo = inicio::trazer_do_nome_antigo().err();
        match Guardados::ler() {
            Ok(ajustes) => (ajustes, aviso_do_nome_antigo),
            Err(erro) => (Guardados::default(), Some(erro)),
        }
    };
    // Na primeira abertura, liga o começo com o sistema (padrão: ligado).
    let aviso_do_inicio = if demonstracao {
        None
    } else {
        inicio::preparar().err()
    };

    let mut construtor = EventLoop::<Aviso>::with_user_event();
    sistema::preparar_o_laco_do_residente(&mut construtor);
    let laco = construtor
        .build()
        .map_err(|e| com(t().erro_laco_nao_comecou, &[&e]))?;
    let proxy = laco.create_proxy();

    idioma::usar(ajustes.idioma);
    let escolhas = Escolhas::novas(ajustes);
    let a_vista = Arc::new(AtomicBool::new(false));
    let (aos_monitores, recebidos) = mpsc::channel();
    let servico = {
        let (proxy, a_vista) = (proxy.clone(), Arc::clone(&a_vista));
        let aos_monitores = aos_monitores.clone();
        let avisar = move |mudanca| {
            // A situação vale sempre: a bandeja a mostra. As teclas só valem
            // com a janela à vista; sem ela, o residente segue dormindo.
            if mudanca == Mudanca::Situacao || a_vista.load(Ordering::Relaxed) {
                let _ = proxy.send_event(Aviso::Servico(mudanca));
            }
        };
        // Onde não há a troca de monitor ninguém ouve, e tanto faz.
        let gesto = move |teclas| {
            let _ = aos_monitores.send(AosMonitores::Teclas(teclas));
        };
        Servico::iniciar(escolhas.desejado(), demonstracao, avisar, gesto)
            .map_err(|e| com(t().erro_servico, &[&e]))?
    };
    if let Some(comando) = escolhas.ao_comecar() {
        servico.enviar(comando);
    }

    let monitores = pecas_dos_monitores(demonstracao, &aos_monitores, &servico, &proxy)
        .and_then(|pecas| Monitores::iniciar(aos_monitores, recebidos, pecas).ok());

    let mut residente = Residente {
        proxy,
        para_a_interface: argumentos
            .iter()
            .filter(|a| !matches!(a.as_str(), "--janela" | "--sair" | MODO_INTERFACE))
            .cloned()
            .collect(),
        demonstracao,
        abrir_ao_comecar: argumentos.iter().any(|a| a == "--janela"),
        escuta,
        servico,
        monitores,
        situacao_dos_monitores: None,
        escolhas,
        aviso_dos_ajustes,
        aviso_do_inicio,
        bandeja: None,
        aviso_da_bandeja: None,
        aviso_da_janela: None,
        janela: None,
        a_vista,
        proxima_janela: 0,
        saindo_ate: None,
    };
    laco.run_app(&mut residente)
        .map_err(|e| com(t().erro_laco_parou, &[&e]))
}

/// O que a troca de monitor usa: o computador de verdade, ou o de mentira na
/// demonstração. `None` onde o sistema ainda não a tem.
fn pecas_dos_monitores(
    demonstracao: bool,
    pedidos: &Sender<AosMonitores>,
    servico: &Servico,
    proxy: &EventLoopProxy<Aviso>,
) -> Option<Pecas> {
    let (maquina, rede, pasta): (Box<dyn Maquina>, Box<dyn Rede>, _) = if demonstracao {
        let maquina = Imaginaria::da_demonstracao();
        (Box::new(maquina), Box::new(SemRede), None)
    } else {
        // Sem onde guardar o caminho de volta, não se troca nada.
        let pasta = inicio::pasta_de_configuracao().ok()?;
        let rede = RedeDeVerdade::nova(&pasta);
        (sistema::monitores::maquina()?, Box::new(rede), Some(pasta))
    };
    let proxy = proxy.clone();
    Some(Pecas {
        maquina,
        rede,
        telao: Box::new(EmOutroProcesso::novo(pedidos.clone())),
        controle: servico.pedidos(),
        publicar: Box::new(move |situacao| {
            let _ = proxy.send_event(Aviso::Monitores(Box::new(situacao)));
        }),
        pasta,
    })
}

impl Residente {
    /// O que só pode ser feito com o laço já rodando: o ícone da bandeja (no
    /// macOS ele só existe depois disso) e o atendimento às outras cópias.
    fn comecar(&mut self, laco: &ActiveEventLoop) {
        let proxy = self.proxy.clone();
        match Bandeja::nova(move |pedido| {
            let _ = proxy.send_event(Aviso::Pedido(pedido));
        }) {
            Ok(bandeja) => self.bandeja = Some(bandeja),
            Err(erro) => self.aviso_da_bandeja = Some(erro),
        }
        if let Some(escuta) = self.escuta.take() {
            let proxy = self.proxy.clone();
            // Sem a thread, as cópias abertas depois só não acham esta.
            let _ = instancia::atender(escuta, move |pedido| {
                let _ = proxy.send_event(Aviso::Pedido(pedido));
            });
        }
        self.mostrar_na_bandeja(&self.servico.estado());
        // Sem ícone não há por onde chamar a janela depois: ela abre já, e
        // fechá-la encerra o aplicativo.
        if self.abrir_ao_comecar || self.bandeja.is_none() {
            self.abrir_a_janela(laco);
        }
    }

    fn mostrar_na_bandeja(&mut self, estado: &Estado) {
        if let Some(bandeja) = &mut self.bandeja {
            let (conectado, mut dica) = situacao_na_bandeja(estado);
            if let Some(aviso) = &self.aviso_da_janela {
                dica = format!("{dica}\n{}", com(t().dica_janela, &[aviso]));
            }
            bandeja.mostrar(conectado, &dica);
        }
    }

    fn mandar_ao_servico(&self, comandos: Vec<Comando>) {
        for comando in comandos {
            self.servico.enviar(comando);
        }
    }

    /// Abre a janela, ou traz para a frente a que já está aberta.
    fn abrir_a_janela(&mut self, laco: &ActiveEventLoop) {
        if let Some(janela) = &self.janela {
            janela.envio.enviar(&ParaAInterface::Mostrar);
            return;
        }
        // O estado e os ajustes do "olá" têm de ser do mesmo instante: os
        // apertos do botão de mudo contados no estado já estão nos ajustes.
        let estado = self.servico.estado();
        let comandos = self.escolhas.acompanhar(&estado, Instant::now());
        self.mandar_ao_servico(comandos);
        let ola = Ola {
            ajustes: self.escolhas.ajustes,
            aviso_dos_ajustes: self.aviso_dos_ajustes.clone(),
            aviso_do_inicio: self.aviso_do_inicio.clone(),
            aviso_da_bandeja: self.aviso_da_bandeja.clone(),
            estado,
        };
        let numero = self.proxima_janela;
        self.proxima_janela += 1;
        let vigia = self.servico.vigia();
        match abrir_o_processo(numero, &self.para_a_interface, &self.proxy, vigia) {
            Ok((filho, envio)) => {
                envio.enviar_ola(ola);
                if let Some(situacao) = &self.situacao_dos_monitores {
                    envio.enviar(&ParaAInterface::Monitores(situacao.clone()));
                }
                // A janela abre à vista, e a interface só avisa quando isso
                // muda. Sem marcar aqui, as teclas do controle nunca a
                // acordavam: numa tela parada os botões não respondiam.
                self.a_vista.store(true, Ordering::Relaxed);
                self.janela = Some(Janela {
                    numero,
                    filho,
                    envio,
                });
                self.aviso_da_janela = None;
            }
            Err(erro) => {
                self.aviso_da_janela = Some(erro);
                // Sem bandeja e sem janela, não sobra nada à vista.
                if self.bandeja.is_none() {
                    self.sair(laco);
                }
            }
        }
        self.mostrar_na_bandeja(&self.servico.estado());
    }

    /// O serviço avisou de uma mudança.
    fn do_servico(&mut self, mudanca: Mudanca) {
        let estado = self.servico.estado();
        let comandos = self.escolhas.acompanhar(&estado, Instant::now());
        self.mandar_ao_servico(comandos);
        if mudanca == Mudanca::Situacao {
            self.mostrar_na_bandeja(&estado);
        }
        if let Some(janela) = &self.janela {
            janela.envio.enviar_estado(Some(mudanca), estado);
        }
    }

    /// A interface mandou uma mensagem.
    fn da_interface(&mut self, laco: &ActiveEventLoop, mensagem: ParaOResidente) {
        match mensagem {
            ParaOResidente::Aplicar(escolhido) => {
                let estado = self.servico.estado();
                let idioma_de_antes = self.escolhas.ajustes.idioma;
                let comandos = self.escolhas.aplicar(escolhido, &estado, Instant::now());
                self.mandar_ao_servico(comandos);
                // A pessoa trocou o idioma na tela: a bandeja troca junto.
                let idioma = self.escolhas.ajustes.idioma;
                if idioma != idioma_de_antes {
                    idioma::usar(idioma);
                    if let Some(bandeja) = &self.bandeja {
                        bandeja.traduzir();
                    }
                    self.mostrar_na_bandeja(&estado);
                }
            }
            ParaOResidente::Vibrar {
                esquerdo,
                direito,
                duracao,
            } => self.servico.enviar(Comando::Vibrar {
                esquerdo,
                direito,
                duracao,
            }),
            ParaOResidente::ZerarSensores => self.servico.enviar(Comando::ZerarSensores),
            // Quem responde é a thread que lê a interface; se um chegar
            // aqui, a resposta é a mesma.
            ParaOResidente::Quadro => {
                if let Some(janela) = &self.janela {
                    janela.envio.enviar_estado(None, self.servico.estado());
                }
            }
            ParaOResidente::AVista(a_vista) => self.a_vista.store(a_vista, Ordering::Relaxed),
            ParaOResidente::Monitores(pedido) => self.aos_monitores(pedido),
            ParaOResidente::Encerrar => self.sair(laco),
        }
    }

    fn aos_monitores(&self, pedido: DaTela) {
        if let Some(monitores) = &self.monitores {
            monitores.pedir(pedido);
        }
    }

    /// O processo da interface terminou: a janela fechou, ou ele caiu.
    fn a_janela_fechou(&mut self, laco: &ActiveEventLoop) {
        self.a_vista.store(false, Ordering::Relaxed);
        self.aos_monitores(DaTela::Olhar(false));
        if let Some(janela) = self.janela.take() {
            janela.esperar_o_fim();
        }
        let comandos = self.escolhas.sem_janela();
        self.mandar_ao_servico(comandos);
        // Sem ícone na bandeja, fechar a janela encerra o aplicativo.
        if self.saindo_ate.is_some() || self.bandeja.is_none() {
            self.terminar(laco);
        }
    }

    /// Começa a encerrar: pede à janela que feche e espera por ela, para o
    /// que ela ainda mandar não se perder.
    fn sair(&mut self, laco: &ActiveEventLoop) {
        match &self.janela {
            Some(janela) => {
                janela.envio.enviar(&ParaAInterface::Fechar);
                self.saindo_ate
                    .get_or_insert(Instant::now() + ESPERA_PELA_JANELA);
            }
            None => self.terminar(laco),
        }
    }

    /// Encerra de vez: grava o que falta, para o serviço e sai do laço.
    fn terminar(&mut self, laco: &ActiveEventLoop) {
        // O ícone some primeiro: daqui em diante esta linha espera pela
        // janela e pelo serviço, e um ícone que ficasse não atenderia clique
        // nenhum (issues 60 e 61).
        self.bandeja = None;
        self.gravar(true);
        // Se a espera abaixo não voltar, o processo sai assim mesmo. O que o
        // controle virtual deixou escondido é desfeito na próxima abertura.
        let _ = thread::Builder::new()
            .name("dsr saida".to_owned())
            .spawn(|| {
                thread::sleep(PRAZO_PARA_SAIR);
                std::process::exit(0);
            });
        // A janela que ainda está aqui não fechou no prazo.
        if let Some(janela) = self.janela.take() {
            janela.derrubar();
        }
        // Antes do serviço: uma troca sem resposta é desfeita, e as luzes do
        // controle voltam.
        if let Some(mut monitores) = self.monitores.take() {
            monitores.encerrar();
        }
        self.servico.encerrar();
        laco.exit();
    }

    /// Grava os ajustes que mudaram, se já é hora (ou `sem_esperar`). Na
    /// demonstração, nada é gravado.
    fn gravar(&mut self, sem_esperar: bool) {
        let Some(ajustes) = self.escolhas.para_gravar(Instant::now(), sem_esperar) else {
            return;
        };
        if self.demonstracao {
            return;
        }
        let aviso = ajustes.gravar().err();
        if aviso != self.aviso_dos_ajustes {
            self.aviso_dos_ajustes.clone_from(&aviso);
            if let Some(janela) = &self.janela {
                janela.envio.enviar(&ParaAInterface::AvisoDosAjustes(aviso));
            }
        }
    }
}

impl ApplicationHandler<Aviso> for Residente {
    fn new_events(&mut self, laco: &ActiveEventLoop, causa: StartCause) {
        if causa == StartCause::Init {
            self.comecar(laco);
        }
    }

    fn resumed(&mut self, _laco: &ActiveEventLoop) {}

    fn window_event(&mut self, _laco: &ActiveEventLoop, _janela: WindowId, _evento: WindowEvent) {}

    fn user_event(&mut self, laco: &ActiveEventLoop, aviso: Aviso) {
        match aviso {
            Aviso::Servico(mudanca) => self.do_servico(mudanca),
            Aviso::Pedido(Pedido::Abrir) => {
                if self.saindo_ate.is_none() {
                    self.abrir_a_janela(laco);
                }
            }
            Aviso::Pedido(Pedido::Sair) => self.sair(laco),
            // Avisos de uma janela que já fechou não valem para a de agora.
            Aviso::DaInterface(numero, mensagem) => {
                if self.janela.as_ref().is_some_and(|j| j.numero == numero) {
                    self.da_interface(laco, mensagem);
                }
            }
            Aviso::Monitores(situacao) => {
                if let Some(janela) = &self.janela {
                    let mensagem = ParaAInterface::Monitores(situacao.clone());
                    janela.envio.enviar(&mensagem);
                }
                self.situacao_dos_monitores = Some(situacao);
            }
            Aviso::InterfaceSaiu(numero) => {
                if self.janela.as_ref().is_some_and(|j| j.numero == numero) {
                    self.a_janela_fechou(laco);
                }
            }
        }
    }

    /// Antes de dormir: grava o que estiver na hora e marca a hora de
    /// acordar sozinho, se houver. Sem nada marcado, dorme até o próximo
    /// aviso.
    fn about_to_wait(&mut self, laco: &ActiveEventLoop) {
        self.gravar(false);
        if self.saindo_ate.is_some_and(|prazo| Instant::now() >= prazo) {
            self.terminar(laco);
            return;
        }
        let acordar = [self.escolhas.hora_de_gravar(), self.saindo_ate]
            .into_iter()
            .flatten()
            .min();
        laco.set_control_flow(acordar.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

/// Abre o processo da interface e as duas threads que falam com ele: uma lê
/// o que ele manda, e a outra escreve o que está na fila.
fn abrir_o_processo(
    numero: u64,
    argumentos: &[String],
    proxy: &EventLoopProxy<Aviso>,
    vigia: Vigia,
) -> Result<(Child, Arc<Envio>), String> {
    let programa = std::env::current_exe().map_err(|e| com(t().erro_caminho_do_programa, &[&e]))?;
    let mut filho = Command::new(programa)
        .arg(MODO_INTERFACE)
        .args(argumentos)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| com(t().erro_janela_processo, &[&e]))?;
    let (Some(entrada), Some(saida)) = (filho.stdin.take(), filho.stdout.take()) else {
        let _ = filho.kill();
        let _ = filho.wait();
        return Err(t().erro_janela_sem_canal.to_owned());
    };
    let (fila, a_escrever) = mpsc::sync_channel(FILA_PARA_A_INTERFACE);
    let envio = Arc::new(Envio {
        fila,
        ultimo_estado: Mutex::new(None),
    });
    let threads = thread::Builder::new()
        .name("para a interface".to_owned())
        .spawn(move || escrever_para_a_interface(entrada, &a_escrever))
        .and_then(|_| {
            let (proxy, envio) = (proxy.clone(), Arc::clone(&envio));
            thread::Builder::new()
                .name("da interface".to_owned())
                .spawn(move || ler_da_interface(numero, saida, &proxy, &envio, &vigia))
        });
    if let Err(erro) = threads {
        let _ = filho.kill();
        let _ = filho.wait();
        return Err(com(t().erro_threads_do_canal, &[&erro]));
    }
    Ok((filho, envio))
}

/// Escreve na entrada da interface o que chega pela fila, até a fila ou a
/// interface fechar.
fn escrever_para_a_interface(mut entrada: ChildStdin, fila: &mpsc::Receiver<Vec<u8>>) {
    for corpo in fila {
        if canal::escrever(&mut entrada, &corpo).is_err() {
            break;
        }
    }
    let _ = entrada.flush();
}

/// Lê o que a interface manda, até ela fechar a saída. O estado pedido a
/// cada quadro é respondido daqui mesmo; o resto vai para o laço. O que não
/// for mensagem do canal encerra a conversa.
fn ler_da_interface(
    numero: u64,
    saida: ChildStdout,
    proxy: &EventLoopProxy<Aviso>,
    envio: &Envio,
    vigia: &Vigia,
) {
    let mut saida = BufReader::new(saida);
    while let Ok(Some(corpo)) = canal::ler(&mut saida) {
        match ParaOResidente::de_bytes(&corpo) {
            Ok(ParaOResidente::Quadro) => envio.enviar_estado(None, vigia.estado()),
            Ok(mensagem) => {
                if proxy
                    .send_event(Aviso::DaInterface(numero, mensagem))
                    .is_err()
                {
                    return;
                }
            }
            Err(_) => break,
        }
    }
    let _ = proxy.send_event(Aviso::InterfaceSaiu(numero));
}

/// Se há controle e a dica do ícone da bandeja.
fn situacao_na_bandeja(estado: &Estado) -> (bool, String) {
    let t = t();
    match &estado.conexao {
        Conexao::Conectado(aparelho) => {
            let como = if aparelho.imaginario {
                t.dica_demonstracao.to_owned()
            } else {
                com(t.dica_por, &[&nome_do_transporte(aparelho.transporte)])
            };
            let bateria = estado
                .entrada
                .as_ref()
                .map(|e| com(t.dica_bateria, &[&e.bateria.percentual.min(100)]))
                .unwrap_or_default();
            (true, format!("DSR\n{} ({como}){bateria}", aparelho.nome))
        }
        Conexao::Procurando => (false, format!("DSR\n{}", t.dica_procurando)),
        Conexao::SemHid(_) => (false, format!("DSR\n{}", t.dica_sem_acesso)),
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use ds_nucleo::toque::Ajustes;

    fn estado_com(apertos_do_mudo: u32, quedas_com_o_medidor: u32) -> Estado {
        Estado {
            apertos_do_mudo,
            quedas_com_o_medidor,
            ..Estado::default()
        }
    }

    /// A interface, em dia com o controle, manda o que está na tela.
    fn aplicar(
        escolhas: &mut Escolhas,
        ajustes: Guardados,
        medidor_de_voz: bool,
        agora: Instant,
    ) -> Vec<Comando> {
        let (apertos, quedas) = (
            escolhas.apertos_do_mudo_vistos,
            escolhas.quedas_com_o_medidor_vistas,
        );
        let escolhido = Escolhido {
            ajustes,
            medidor_de_voz,
            apertos_do_mudo: apertos,
            quedas_com_o_medidor: quedas,
        };
        escolhas.aplicar(escolhido, &estado_com(apertos, quedas), agora)
    }

    #[test]
    fn repetir_o_que_ja_vale_nao_manda_nada_ao_servico() {
        let agora = Instant::now();
        let mut escolhas = Escolhas::novas(Guardados::default());
        assert!(aplicar(&mut escolhas, Guardados::default(), false, agora).is_empty());
        assert_eq!(escolhas.hora_de_gravar(), None);
    }

    #[test]
    fn cada_mudanca_vai_so_para_quem_ela_toca() {
        let agora = Instant::now();
        let mut escolhas = Escolhas::novas(Guardados::default());

        // A luz é do controle: vai o desejado, e o mouse fica quieto.
        let mut ajustes = Guardados::default();
        ajustes.luz.brilho = 40;
        let comandos = aplicar(&mut escolhas, ajustes, false, agora);
        assert_eq!(comandos, [Comando::Aplicar(ajustes.desejado())]);

        // O mouse é à parte: o controle não recebe nada de novo.
        ajustes.mouse_ligado = true;
        let comandos = aplicar(&mut escolhas, ajustes, false, agora);
        assert_eq!(
            comandos,
            [Comando::Mouse {
                ligado: true,
                ajustes: Ajustes::PADRAO
            }]
        );

        // O tema é só da tela: ninguém é avisado, mas fica para gravar.
        ajustes.tema = crate::tema::Tema::Xbox;
        assert!(aplicar(&mut escolhas, ajustes, false, agora).is_empty());
        assert_eq!(escolhas.para_gravar(agora, true), Some(ajustes));
    }

    #[test]
    fn o_medidor_de_voz_vale_no_controle_mas_nao_e_guardado() {
        let agora = Instant::now();
        let mut escolhas = Escolhas::novas(Guardados::default());
        let comandos = aplicar(&mut escolhas, Guardados::default(), true, agora);
        assert_eq!(
            comandos,
            [Comando::Aplicar(Desejado {
                medidor_de_voz: true,
                ..Desejado::PADRAO
            })]
        );
        assert_eq!(escolhas.hora_de_gravar(), None);
        // A janela fechou: o medidor desliga no controle.
        assert_eq!(escolhas.sem_janela(), [Comando::Aplicar(Desejado::PADRAO)]);
        assert!(escolhas.sem_janela().is_empty());
    }

    #[test]
    fn o_botao_de_mudo_entra_nos_ajustes_mesmo_sem_janela() {
        let agora = Instant::now();
        let mut escolhas = Escolhas::novas(Guardados::default());
        assert!(!escolhas.ajustes.microfone_no_mudo);

        // Um aperto: troca, confirma com o serviço e marca para gravar.
        let comandos = escolhas.acompanhar(&estado_com(1, 0), agora);
        assert!(escolhas.ajustes.microfone_no_mudo);
        assert_eq!(comandos, [Comando::Aplicar(escolhas.desejado())]);
        assert_eq!(escolhas.hora_de_gravar(), Some(agora + ESPERA_PARA_GRAVAR));

        // O mesmo estado de novo não troca outra vez.
        assert!(escolhas.acompanhar(&estado_com(1, 0), agora).is_empty());
        assert!(escolhas.ajustes.microfone_no_mudo);

        // Dois apertos de uma vez voltam ao mesmo lugar; três trocam.
        assert!(escolhas.acompanhar(&estado_com(3, 0), agora).is_empty());
        assert!(escolhas.ajustes.microfone_no_mudo);
        assert_eq!(escolhas.acompanhar(&estado_com(6, 0), agora).len(), 1);
        assert!(!escolhas.ajustes.microfone_no_mudo);
        // De volta ao que está no arquivo: não há mais o que gravar.
        assert_eq!(escolhas.hora_de_gravar(), None);
    }

    #[test]
    fn a_interface_que_acompanha_o_mesmo_aperto_nao_troca_de_novo() {
        let agora = Instant::now();
        let mut escolhas = Escolhas::novas(Guardados::default());
        escolhas.acompanhar(&estado_com(1, 0), agora);
        // A interface viu o mesmo aperto, trocou do lado dela e mandou.
        let da_interface = Guardados {
            microfone_no_mudo: true,
            ..Guardados::default()
        };
        assert!(aplicar(&mut escolhas, da_interface, false, agora).is_empty());
        assert!(escolhas.ajustes.microfone_no_mudo);
    }

    #[test]
    fn os_ajustes_montados_antes_de_um_aperto_nao_desfazem_o_mudo() {
        let agora = Instant::now();
        let mut escolhas = Escolhas::novas(Guardados::default());
        // A pessoa arrasta o brilho e aperta o botão de mudo no meio: a
        // mensagem do brilho foi montada antes de a interface ver o aperto.
        let mut ajustes = Guardados::default();
        ajustes.luz.brilho = 40;
        let atrasado = Escolhido {
            ajustes,
            medidor_de_voz: false,
            apertos_do_mudo: 0,
            quedas_com_o_medidor: 0,
        };

        // O residente nem tinha sido avisado do aperto: fica sabendo aqui.
        let comandos = escolhas.aplicar(atrasado, &estado_com(1, 0), agora);
        assert!(escolhas.ajustes.microfone_no_mudo);
        assert_eq!(escolhas.ajustes.luz.brilho, 40);
        assert_eq!(comandos, [Comando::Aplicar(escolhas.desejado())]);
        assert!(escolhas.desejado().microfone_no_mudo);
        // O aviso do serviço chega depois e não troca de novo.
        assert!(escolhas.acompanhar(&estado_com(1, 0), agora).is_empty());

        // Outra mensagem atrasada, com o residente já em dia: o mudo fica.
        ajustes.luz.brilho = 30;
        let outro = Escolhido {
            ajustes,
            ..atrasado
        };
        let comandos = escolhas.aplicar(outro, &estado_com(1, 0), agora);
        assert!(escolhas.ajustes.microfone_no_mudo);
        assert_eq!(comandos, [Comando::Aplicar(escolhas.desejado())]);

        // A interface vê o aperto, troca do lado dela e manda: nada muda.
        ajustes.microfone_no_mudo = true;
        let em_dia = Escolhido {
            ajustes,
            apertos_do_mudo: 1,
            ..atrasado
        };
        assert!(
            escolhas
                .aplicar(em_dia, &estado_com(1, 0), agora)
                .is_empty()
        );
        // E a pessoa tirar o mudo pela tela continua valendo.
        ajustes.microfone_no_mudo = false;
        let pela_tela = Escolhido { ajustes, ..em_dia };
        let comandos = escolhas.aplicar(pela_tela, &estado_com(1, 0), agora);
        assert!(!escolhas.ajustes.microfone_no_mudo);
        assert_eq!(comandos, [Comando::Aplicar(escolhas.desejado())]);
    }

    #[test]
    fn a_queda_que_a_interface_ainda_nao_viu_nao_religa_o_medidor() {
        let agora = Instant::now();
        let mut escolhas = Escolhas::novas(Guardados::default());
        aplicar(&mut escolhas, Guardados::default(), true, agora);
        assert!(escolhas.medidor_de_voz);
        // O controle caiu, e a mensagem seguinte foi montada antes de a
        // interface saber.
        let atrasado = Escolhido {
            ajustes: Guardados::default(),
            medidor_de_voz: true,
            apertos_do_mudo: 0,
            quedas_com_o_medidor: 0,
        };
        escolhas.aplicar(atrasado, &estado_com(0, 1), agora);
        assert!(!escolhas.medidor_de_voz);
        // Em dia com a queda, a pessoa liga de novo: vale.
        let em_dia = Escolhido {
            quedas_com_o_medidor: 1,
            ..atrasado
        };
        let comandos = escolhas.aplicar(em_dia, &estado_com(0, 1), agora);
        assert!(escolhas.medidor_de_voz);
        assert_eq!(
            comandos,
            [Comando::Aplicar(Desejado {
                medidor_de_voz: true,
                ..Desejado::PADRAO
            })]
        );
    }

    #[test]
    fn o_estado_pedido_a_cada_quadro_so_vai_quando_mudou() {
        let (fila, recebidas) = mpsc::sync_channel(4);
        let envio = Envio {
            fila,
            ultimo_estado: Mutex::new(None),
        };
        let recebida = || {
            let corpo = recebidas.try_recv().ok()?;
            Some(ParaAInterface::de_bytes(&corpo).expect("mensagem do residente"))
        };
        let estado_de = |mudanca, apertos| ParaAInterface::Estado {
            mudanca,
            estado: Box::new(estado_com(apertos, 0)),
        };

        envio.enviar_ola(Ola {
            ajustes: Guardados::default(),
            aviso_dos_ajustes: None,
            aviso_do_inicio: None,
            aviso_da_bandeja: None,
            estado: estado_com(1, 0),
        });
        assert!(matches!(recebida(), Some(ParaAInterface::Ola(_))));
        // O mesmo estado do olá: a janela já o tem.
        envio.enviar_estado(None, estado_com(1, 0));
        assert_eq!(recebida(), None);
        // Mudou: vai, uma vez só.
        envio.enviar_estado(None, estado_com(2, 0));
        envio.enviar_estado(None, estado_com(2, 0));
        assert_eq!(recebida(), Some(estado_de(None, 2)));
        assert_eq!(recebida(), None);
        // O que o serviço avisou vai sempre, para a janela se redesenhar.
        envio.enviar_estado(Some(Mudanca::Situacao), estado_com(2, 0));
        assert_eq!(recebida(), Some(estado_de(Some(Mudanca::Situacao), 2)));
        // Com a interface sem ler, a fila enche e o resto se perde, sem
        // travar o residente.
        for apertos in 3..20 {
            envio.enviar_estado(Some(Mudanca::Teclas), estado_com(apertos, 0));
        }
        assert_eq!(recebida(), Some(estado_de(Some(Mudanca::Teclas), 3)));
    }

    #[test]
    fn a_queda_com_o_medidor_ligado_o_desliga_aqui_tambem() {
        let agora = Instant::now();
        let mut escolhas = Escolhas::novas(Guardados::default());
        aplicar(&mut escolhas, Guardados::default(), true, agora);
        // O serviço já desligou do lado dele: não há o que mandar de volta.
        assert!(escolhas.acompanhar(&estado_com(0, 1), agora).is_empty());
        assert!(!escolhas.medidor_de_voz);
        assert!(escolhas.sem_janela().is_empty());
    }

    #[test]
    fn os_ajustes_sao_gravados_meio_segundo_depois_da_primeira_mudanca() {
        let inicio = Instant::now();
        let mut escolhas = Escolhas::novas(Guardados::default());
        let mut ajustes = Guardados::default();

        // Um deslizante arrastado: várias mudanças seguidas.
        for passo in 0..5 {
            ajustes.luz.brilho = 50 + passo;
            aplicar(
                &mut escolhas,
                ajustes,
                false,
                inicio + Duration::from_millis(u64::from(passo) * 50),
            );
        }
        // A hora é a da primeira mudança, e não anda com as seguintes.
        let hora = inicio + ESPERA_PARA_GRAVAR;
        assert_eq!(escolhas.hora_de_gravar(), Some(hora));
        assert_eq!(
            escolhas.para_gravar(hora - Duration::from_millis(1), false),
            None
        );
        // Na hora, sai o último valor, uma vez só.
        assert_eq!(escolhas.para_gravar(hora, false), Some(ajustes));
        assert_eq!(escolhas.hora_de_gravar(), None);
        assert_eq!(escolhas.para_gravar(hora + ESPERA_PARA_GRAVAR, false), None);
        assert_eq!(escolhas.para_gravar(hora, true), None);
    }

    #[test]
    fn ao_encerrar_o_que_mudou_e_gravado_sem_esperar() {
        let agora = Instant::now();
        let mut escolhas = Escolhas::novas(Guardados::default());
        let ajustes = Guardados {
            leds_de_jogador: 0b1_1111,
            ..Guardados::default()
        };
        aplicar(&mut escolhas, ajustes, false, agora);
        assert_eq!(escolhas.para_gravar(agora, false), None);
        assert_eq!(escolhas.para_gravar(agora, true), Some(ajustes));
    }

    #[test]
    fn mudar_e_desfazer_antes_da_hora_nao_grava() {
        let agora = Instant::now();
        let mut escolhas = Escolhas::novas(Guardados::default());
        let mut ajustes = Guardados::default();
        ajustes.luz.brilho = 10;
        aplicar(&mut escolhas, ajustes, false, agora);
        aplicar(&mut escolhas, Guardados::default(), false, agora);
        assert_eq!(escolhas.hora_de_gravar(), None);
        assert_eq!(escolhas.para_gravar(agora + ESPERA_PARA_GRAVAR, true), None);
    }

    #[test]
    fn o_mouse_ligado_da_ultima_vez_ja_comeca_ligado() {
        assert_eq!(Escolhas::novas(Guardados::default()).ao_comecar(), None);
        let ligado = Guardados {
            mouse_ligado: true,
            ..Guardados::default()
        };
        assert_eq!(
            Escolhas::novas(ligado).ao_comecar(),
            Some(Comando::Mouse {
                ligado: true,
                ajustes: Ajustes::PADRAO
            })
        );
    }

    #[test]
    fn a_bandeja_diz_como_o_controle_esta() {
        let (conectado, dica) = situacao_na_bandeja(&Estado::default());
        assert!(!conectado);
        assert_eq!(dica, "DSR\nProcurando o controle");
        let sem_hid = Estado {
            conexao: Conexao::SemHid("sem acesso".to_owned()),
            ..Estado::default()
        };
        assert!(!situacao_na_bandeja(&sem_hid).0);
    }
}
