//! Serviço do controle: uma thread que acha o DualSense, mantém a conexão,
//! lê o estado, aplica os pedidos da interface, anima a barra de luz e faz o
//! touchpad virar mouse.
//!
//! A interface nunca fala com o aparelho, nem com este serviço. Quem fala com
//! ele é o residente ([`crate::residente`]): lê o [`Estado`] mais recente,
//! manda [`Comando`]s e leva as duas coisas à interface pelo canal
//! ([`crate::canal`]). O serviço guarda o que foi pedido em [`Desejado`] e
//! reenvia tudo quando o controle reconecta, para a luz e os gatilhos
//! voltarem como estavam.
//!
//! No modo demonstração o serviço não abre o HID: um controle imaginário
//! ([`crate::demonstracao`]) produz os relatórios, e o touchpad nunca move o
//! mouse de verdade.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ds_hid::{Controle, Hid, Leitura as Lido};
use ds_nucleo::Transporte;
use ds_nucleo::calibracao::Calibracao;
use ds_nucleo::entrada::{self, Analogico, Direcional, Entrada};
use ds_nucleo::gatilho::EfeitoGatilho;
use ds_nucleo::microfone::BYTES_DO_PACOTE;
use ds_nucleo::saida::{Cor, ModoDeVibracao, Saida, SaidaDeAudio, TAMANHO_COMUM};
use ds_nucleo::som::{Destino, NANOSSEGUNDOS_POR_QUADRO};
use ds_nucleo::toque::{Ajustes, Mouse};

use crate::controle_virtual::{
    Painel as PainelVirtual, ParaJogos, Situacao as SituacaoDoVirtual, Virtual, espelho_do_controle,
};
use crate::demonstracao;
use crate::envio_de_som::{Envio, EnvioDeSom};
use crate::idioma::{com, t};
use crate::luz::{EfeitoDeLuz, Luz};
use crate::monitores::cenas::Lado;
use crate::monitores::gesto::Teclas;
use crate::ponteiro::Ponteiro;
use crate::sensores::{Inclinacao, Leitura, Movimento};
use crate::som_do_pc::{self, CANAIS_DO_JOGO, Escuta, Parada, Transmissao, ganho_do_jogo};

/// Intervalo entre procuras quando não há controle.
const INTERVALO_DA_PROCURA: Duration = Duration::from_secs(1);
/// Pausa depois que o controle some, antes de procurar de novo: evita abrir
/// e fechar sem parar um controle que abre mas não aceita escrita.
const PAUSA_DEPOIS_DA_QUEDA: Duration = Duration::from_millis(300);
/// Sem relatório nenhum por este tempo, o controle conta como desligado. Um
/// DualSense ligado manda centenas por segundo, mesmo parado. A leitura
/// costuma falhar na hora da queda; isto cobre o sistema que não avisa, como
/// na volta da suspensão.
const SILENCIO_QUE_E_QUEDA: Duration = Duration::from_secs(3);
/// Espera antes de ligar de novo um controle virtual que o sistema soltou.
const PAUSA_PARA_RELIGAR_O_VIRTUAL: Duration = Duration::from_secs(5);
/// Quanto cada leitura espera por um relatório.
const ESPERA_DA_LEITURA_MS: i32 = 4;
/// Intervalo entre relatórios do controle imaginário (250 por segundo).
const INTERVALO_DA_DEMONSTRACAO: Duration = Duration::from_millis(4);
/// Menor intervalo entre dois pedidos de redesenho à interface.
const INTERVALO_DO_REDESENHO: Duration = Duration::from_millis(33);
/// Com o controle parado, de quanto em quanto tempo o serviço acorda para ler
/// de uma vez os relatórios que o sistema juntou. Curto o bastante para a
/// fila do sistema (64 relatórios) não encher: com o relógio comum do
/// Windows a espera real chega a 31 ms, e nesse tempo chegam uns 25.
const PAUSA_DO_CONTROLE_PARADO: Duration = Duration::from_millis(20);
/// Relatórios lidos de uma vez, no máximo, com o controle parado.
const RELATORIOS_POR_LOTE: usize = 96;
/// Depois do último uso (tecla, toque ou movimento), por quanto tempo o
/// controle ainda conta como em uso e cada relatório é lido na hora.
const CONTROLE_EM_USO: Duration = Duration::from_secs(2);
/// Quanto um analógico precisa andar para contar como mudança. Parado, ele
/// às vezes treme entre dois valores vizinhos.
const FOLGA_DO_ANALOGICO: u8 = 2;
/// Maior passo do relógio dos sensores aceito entre dois relatórios, em
/// microssegundos. Acima disso vale o relógio do computador.
const MAIOR_PASSO_DO_RELOGIO_US: u64 = 1_000_000;
/// Janela da contagem de relatórios por segundo.
const JANELA_DA_TAXA: Duration = Duration::from_secs(1);
/// Intervalo entre quadros da luz animada (25 por segundo).
const INTERVALO_DA_LUZ_ANIMADA: Duration = Duration::from_millis(40);
/// Intervalo entre conferências da luz que segue a bateria.
const INTERVALO_DA_LUZ_DA_BATERIA: Duration = Duration::from_secs(2);
/// Volume do alto-falante do controle enquanto toca o som do PC. É o valor
/// com que o som foi conferido no controle (issue 29); o volume que a pessoa
/// escolhe é aplicado nas amostras.
const VOLUME_DO_ALTO_FALANTE_NO_SOM: u8 = 100;
/// Pré-ganho do alto-falante com que o som foi conferido (issue 29).
const PRE_GANHO_NO_SOM: u8 = 2;
/// Espera antes de tentar abrir o som de novo depois de uma falha.
const PAUSA_DEPOIS_DA_FALHA_DO_SOM: Duration = Duration::from_secs(5);
/// Quadros de som entregues ao envio por volta do laço, no máximo.
const QUADROS_DE_SOM_POR_VOLTA: usize = 4;
/// Ao sair, quanto se espera os últimos quadros de som chegarem ao controle.
const ESPERA_DOS_ULTIMOS_QUADROS: Duration = Duration::from_millis(200);
/// Quadros sem o bit do microfone mandados ao desligar o medidor.
const QUADROS_PARA_DESLIGAR_O_MICROFONE: u32 = 6;
/// Quanto o medidor de voz cai a cada pacote de 10 ms sem voz mais alta.
const QUEDA_DO_MEDIDOR: f32 = 0.9;
/// O pulso de vibração da troca de monitor: força, duração e pausa.
const FORCA_DO_PULSO: u8 = 170;
const DURACAO_DO_PULSO: Duration = Duration::from_millis(140);
const ENTRE_PULSOS: Duration = Duration::from_millis(130);
/// Barra de luz enquanto a troca de monitor espera a resposta: âmbar.
const COR_DA_CONTAGEM: Cor = Cor {
    vermelho: 255,
    verde: 120,
    azul: 0,
};
/// Na contagem de 15 segundos, quanto dura cada uma das cinco luzes.
const SEGUNDOS_POR_LUZ: f32 = 3.0;
/// Sem pacote de voz por este tempo, a voz deixou de chegar.
const VOZ_SUMIDA: Duration = Duration::from_secs(1);

/// Situação da conexão com o controle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conexao {
    /// Nenhum controle no momento; o serviço procura a cada segundo.
    Procurando,
    /// Controle aberto e preparado.
    Conectado(Aparelho),
    /// O HID do sistema não iniciou: não há como procurar.
    SemHid(String),
}

/// O controle conectado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aparelho {
    /// "DualSense" ou "DualSense Edge".
    pub nome: &'static str,
    /// Por onde está ligado.
    pub transporte: Transporte,
    /// Versão do firmware, se o relatório de versão foi lido.
    pub firmware: Option<u32>,
    /// A calibração dos sensores foi lida.
    pub calibrado: bool,
    /// É o controle imaginário do modo demonstração.
    pub imaginario: bool,
}

/// Nome, na tela, de por onde o controle está ligado.
pub const fn nome_do_transporte(transporte: Transporte) -> &'static str {
    match transporte {
        Transporte::Usb => "USB",
        Transporte::Bluetooth => "Bluetooth",
    }
}

/// Retrato do serviço, para a interface mostrar.
#[derive(Debug, Clone, PartialEq)]
pub struct Estado {
    /// Situação da conexão.
    pub conexao: Conexao,
    /// Último estado lido do controle.
    pub entrada: Option<Entrada>,
    /// Relatórios de estado recebidos no último segundo.
    pub relatorios_por_segundo: u32,
    /// Último problema na conversa com o controle.
    pub ultimo_erro: Option<String>,
    /// Problema ao entregar o mouse ao sistema.
    pub aviso_do_mouse: Option<String>,
    /// Sensores calibrados e inclinação, junto com [`Estado::entrada`].
    pub movimento: Option<Movimento>,
    /// Quantas vezes o botão de mudo do controle trocou o mudo do microfone.
    /// A interface acompanha por aqui, para mostrar e guardar a troca.
    pub apertos_do_mudo: u32,
    /// Como está o som do PC no controle.
    pub som_do_pc: SituacaoDoSom,
    /// Nível da voz do microfone, de 0 a 1, com o medidor ligado. `None`
    /// quando a voz não está chegando.
    pub voz: Option<f32>,
    /// Quantas vezes o controle caiu com o medidor de voz ligado. A cada
    /// queda o serviço desliga o medidor; a interface acompanha por aqui.
    pub quedas_com_o_medidor: u32,
    /// Como está o controle virtual para os jogos.
    pub controle_para_jogos: SituacaoDoVirtual,
}

impl Default for Estado {
    fn default() -> Self {
        Self {
            conexao: Conexao::Procurando,
            entrada: None,
            relatorios_por_segundo: 0,
            ultimo_erro: None,
            aviso_do_mouse: None,
            movimento: None,
            apertos_do_mudo: 0,
            som_do_pc: SituacaoDoSom::Desligado,
            voz: None,
            quedas_com_o_medidor: 0,
            controle_para_jogos: SituacaoDoVirtual::Desligado,
        }
    }
}

/// O que mudou no [`Estado`], do que menos importa ao que mais importa. A
/// interface usa para decidir se vale acordar.
///
/// O controle manda centenas de relatórios por segundo, e quase todos só
/// trazem o ruído dos sensores. Esses não avisam ninguém: o estado fica em
/// dia, e as páginas que mostram os sensores e a voz ao vivo se redesenham
/// no ritmo delas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mudanca {
    /// O que o desenho do controle mostra: teclas, analógicos, gatilhos e
    /// toques.
    Teclas,
    /// O que vale até com a janela escondida: conexão, bateria, mudo, fone,
    /// avisos e a situação do som e do controle virtual.
    Situacao,
}

/// As teclas, os analógicos, os gatilhos ou os toques mudaram de `antes`
/// para `agora`? Um analógico só conta quando anda [`FOLGA_DO_ANALOGICO`].
pub fn teclas_mudaram(antes: &Entrada, agora: &Entrada) -> bool {
    let andou = |a: Analogico, b: Analogico| {
        a.x.abs_diff(b.x) >= FOLGA_DO_ANALOGICO || a.y.abs_diff(b.y) >= FOLGA_DO_ANALOGICO
    };
    antes.botoes != agora.botoes
        || antes.direcional != agora.direcional
        || antes.gatilho_esquerdo != agora.gatilho_esquerdo
        || antes.gatilho_direito != agora.gatilho_direito
        || antes.toques != agora.toques
        || andou(antes.analogico_esquerdo, agora.analogico_esquerdo)
        || andou(antes.analogico_direito, agora.analogico_direito)
}

/// A bateria, o fone ou o mudo mudaram de `antes` para `agora`?
fn situacao_mudou(antes: &Entrada, agora: &Entrada) -> bool {
    antes.bateria != agora.bateria
        || antes.fone_conectado != agora.fone_conectado
        || antes.microfone_conectado != agora.microfone_conectado
        || antes.microfone_no_mudo != agora.microfone_no_mudo
}

/// Áudio pedido pela interface para o controle ligado pelo cabo, onde ele é
/// uma placa de som do sistema. Pelo Bluetooth vale o [`SomDoPc`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Audio {
    /// Onde tocam os canais 1 e 2.
    pub saida: SaidaDeAudio,
    /// Volume do alto-falante, de 0 a 255.
    pub volume_do_alto_falante: u8,
    /// Volume do fone, de 0 a 127.
    pub volume_do_fone: u8,
}

/// Som do PC no alto-falante do controle, pelo Bluetooth (issue 30): o
/// controle toca o que sai na saída de som padrão do sistema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SomDoPc {
    /// A chave: ligado, o controle toca; desligado, fica calado.
    pub ligado: bool,
    /// Volume, de 0 a [`som_do_pc::VOLUME_MAXIMO`].
    pub volume: u8,
}

impl SomDoPc {
    /// Desligado, com o volume no máximo.
    pub const PADRAO: Self = Self {
        ligado: false,
        volume: som_do_pc::VOLUME_MAXIMO,
    };
}

/// Como está o som do PC no controle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SituacaoDoSom {
    /// A chave está desligada, ou o controle não está pelo Bluetooth.
    Desligado,
    /// Ligado, mas o PC não está tocando nada: nada é mandado.
    Silencio,
    /// O som do PC está indo para o controle.
    Tocando,
    /// Não deu para captar ou mandar o som. Tenta de novo sozinho.
    Falhou(String),
}

/// Tudo o que a interface pediu e que o controle deve refletir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Desejado {
    /// Barra de luz: cor, efeito, velocidade e brilho.
    pub luz: Luz,
    /// LEDs de jogador, bits 0 a 4.
    pub leds_de_jogador: u8,
    /// Microfone do controle no mudo. A luz do botão de mudo acende junto.
    /// O botão do controle troca este valor (ver [`Estado::apertos_do_mudo`]).
    pub microfone_no_mudo: bool,
    /// Efeito do gatilho esquerdo.
    pub gatilho_esquerdo: EfeitoGatilho,
    /// Efeito do gatilho direito.
    pub gatilho_direito: EfeitoGatilho,
    /// Áudio, se a interface já mexeu nele. Enquanto for `None` o controle
    /// fica com o áudio que tem.
    pub audio: Option<Audio>,
    /// Som do PC no alto-falante do controle, pelo Bluetooth.
    pub som_do_pc: SomDoPc,
    /// Medidor da voz do microfone, pelo Bluetooth (issue 31). Mantém o
    /// microfone ligado no fluxo de som. Não fica guardado.
    pub medidor_de_voz: bool,
    /// Controle virtual que os jogos veem (issues 2, 15 e 33).
    pub para_jogos: ParaJogos,
}

impl Desejado {
    /// Azul fixo, LED de jogador do meio, microfone aberto, gatilhos livres e
    /// som do PC desligado.
    pub const PADRAO: Self = Self {
        luz: Luz::PADRAO,
        leds_de_jogador: 0b0_0100,
        microfone_no_mudo: false,
        gatilho_esquerdo: EfeitoGatilho::desligado(),
        gatilho_direito: EfeitoGatilho::desligado(),
        audio: None,
        som_do_pc: SomDoPc::PADRAO,
        medidor_de_voz: false,
        para_jogos: ParaJogos::Nenhum,
    };

    fn saida(&self, transporte: Transporte, cor: Cor) -> Saida {
        let mut saida = Saida::nova()
            .com_barra_de_luz(cor)
            .com_leds_de_jogador(self.leds_de_jogador)
            .com_led_do_mudo(self.microfone_no_mudo)
            .com_microfone_no_mudo(self.microfone_no_mudo)
            .com_gatilho_esquerdo(self.gatilho_esquerdo)
            .com_gatilho_direito(self.gatilho_direito);
        if transporte == Transporte::Usb
            && let Some(audio) = self.audio
        {
            saida = saida
                .com_saida_de_audio(audio.saida)
                .com_volume_do_alto_falante(audio.volume_do_alto_falante)
                .com_volume_do_fone(audio.volume_do_fone);
        }
        saida
    }
}

/// Pedido da interface ao serviço.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comando {
    /// Troca o que o controle deve refletir e envia na hora.
    Aplicar(Desejado),
    /// Vibração de teste por um tempo, nos motores de compatibilidade.
    Vibrar {
        /// Motor esquerdo (o mais forte), de 0 a 255.
        esquerdo: u8,
        /// Motor direito, de 0 a 255.
        direito: u8,
        /// Quanto tempo vibra.
        duracao: Duration,
    },
    /// Liga ou desliga o touchpad como mouse, com os ajustes dados.
    Mouse {
        /// O touchpad move o ponteiro.
        ligado: bool,
        /// Sensibilidade, rolagem e cliques.
        ajustes: Ajustes,
    },
    /// Com o controle parado, tira o desvio do giroscópio e marca a posição
    /// de repouso da inclinação.
    ZerarSensores,
    /// Vibra esta quantidade de vezes, em pulsos curtos: o recado da troca de
    /// monitor para quem não está vendo a tela.
    Pulsos(u8),
    /// Conta nas luzes de jogador até este instante, com a barra em âmbar. Com
    /// `None`, as luzes voltam às da pessoa.
    Contagem(Option<Instant>),
    /// Para o serviço: solta o mouse e deixa os gatilhos livres.
    Encerrar,
}

/// Por onde outra thread lê o estado do serviço, sem passar por quem é o
/// dono dele.
#[derive(Clone)]
pub struct Vigia(Arc<Mutex<Estado>>);

impl Vigia {
    /// Cópia do estado mais recente.
    pub fn estado(&self) -> Estado {
        travar(&self.0).clone()
    }
}

/// O serviço em execução. Ao ser descartado, encerra a thread.
pub struct Servico {
    comandos: Sender<Comando>,
    estado: Arc<Mutex<Estado>>,
    linha: Option<JoinHandle<()>>,
}

impl Servico {
    /// Começa o serviço. `avisar` é chamado quando o estado muda, com o tipo
    /// da mudança, para a interface se redesenhar se o que mudou aparece na
    /// tela. As teclas avisam no máximo umas 30 vezes por segundo; os
    /// sensores e a voz, que mudam a cada relatório, não avisam.
    /// `avisar_o_gesto` recebe na hora o que interessa à troca de monitor
    /// ([`crate::monitores::gesto`]), e só isso. Com `demonstracao`, usa o
    /// controle imaginário em vez do HID.
    ///
    /// # Errors
    ///
    /// O sistema não deixou criar a thread.
    pub fn iniciar(
        desejado: Desejado,
        demonstracao: bool,
        avisar: impl Fn(Mudanca) + Send + 'static,
        avisar_o_gesto: impl Fn(Teclas) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (comandos, recebidos) = mpsc::channel();
        let estado = Arc::new(Mutex::new(Estado::default()));
        let compartilhado = Arc::clone(&estado);
        let linha = thread::Builder::new()
            .name("servico-do-controle".to_owned())
            .spawn(move || {
                let trabalho = Trabalho::novo(
                    desejado,
                    compartilhado,
                    Box::new(avisar),
                    Box::new(avisar_o_gesto),
                );
                if demonstracao {
                    trabalho.demonstrar(&recebidos);
                } else {
                    trabalho.rodar(&recebidos);
                }
            })?;
        Ok(Self {
            comandos,
            estado,
            linha: Some(linha),
        })
    }

    /// Manda um pedido. Se o serviço já parou, o pedido é descartado.
    pub fn enviar(&self, comando: Comando) {
        // Só falha se a thread terminou, e aí não há a quem pedir.
        let _ = self.comandos.send(comando);
    }

    /// Por onde outra thread manda pedidos.
    pub fn pedidos(&self) -> Sender<Comando> {
        self.comandos.clone()
    }

    /// Cópia do estado mais recente.
    pub fn estado(&self) -> Estado {
        travar(&self.estado).clone()
    }

    /// Por onde outra thread lê o estado.
    pub fn vigia(&self) -> Vigia {
        Vigia(Arc::clone(&self.estado))
    }

    /// Para o serviço e espera a thread terminar.
    pub fn encerrar(&mut self) {
        if let Some(linha) = self.linha.take() {
            self.enviar(Comando::Encerrar);
            // Um pânico na thread já foi mostrado no terminal; não há o que
            // fazer com ele na saída.
            let _ = linha.join();
        }
    }
}

impl Drop for Servico {
    fn drop(&mut self) {
        self.encerrar();
    }
}

fn travar(estado: &Mutex<Estado>) -> MutexGuard<'_, Estado> {
    estado.lock().unwrap_or_else(PoisonError::into_inner)
}

/// O que fazer depois de um pedido.
enum Seguir {
    Continuar,
    Parar,
}

/// O som indo ao controle: quem prepara os quadros e quem os manda.
struct Som {
    transmissao: Transmissao,
    envio: EnvioDeSom,
}

/// Estado interno da thread do serviço.
struct Trabalho {
    estado: Arc<Mutex<Estado>>,
    avisar: Box<dyn Fn(Mudanca) + Send>,
    ultimo_aviso: Instant,
    /// Aviso que espera o intervalo mínimo entre dois redesenhos.
    aviso_pendente: Option<Mudanca>,
    /// O estado do último aviso de teclas ou de situação. A comparação é com
    /// ele, e não com o relatório anterior, para o analógico que treme entre
    /// dois valores não contar e o que anda devagar contar.
    avisada: Option<Entrada>,
    /// Quando o controle foi usado pela última vez: tecla, toque ou movimento.
    ultimo_uso: Instant,
    /// Relógio dos sensores no relatório anterior.
    marca_anterior: Option<u32>,
    /// Instante do último relatório, em microssegundos. Nunca volta.
    instante: u64,
    desejado: Desejado,
    mouse: Mouse,
    mouse_ligado: bool,
    /// No modo demonstração o mouse nunca é entregue ao sistema.
    mouse_permitido: bool,
    ponteiro: Ponteiro,
    inicio: Instant,
    modo_de_vibracao: ModoDeVibracao,
    fim_da_vibracao: Option<Instant>,
    inicio_da_janela: Instant,
    relatorios_na_janela: u32,
    bateria: u8,
    proximo_quadro_de_luz: Instant,
    ultima_cor_enviada: Option<Cor>,
    /// Calibração dos sensores do controle aberto.
    calibracao: Option<Calibracao>,
    inclinacao: Inclinacao,
    /// Instante da leitura anterior dos sensores, em microssegundos.
    instante_da_leitura: Option<u64>,
    /// O botão de mudo estava apertado na leitura anterior.
    mudo_apertado: bool,
    /// O som indo para o controle: o do PC, enquanto a chave está ligada, e o
    /// do jogo, enquanto ele usa a placa de som do controle virtual.
    som: Option<Som>,
    /// O som do jogo entre o controle virtual e a transmissão. Fica guardado
    /// para não pedir memória a cada volta.
    som_do_jogo: Vec<[i16; CANAIS_DO_JOGO]>,
    /// Depois de uma falha, quando tentar abrir o som de novo.
    proxima_abertura_do_som: Instant,
    /// Quadros que ainda saem sem o bit do microfone depois que o medidor
    /// desligou.
    quadros_para_desligar_o_microfone: u32,
    /// Decodificador da voz, criado quando o medidor liga.
    escuta: Option<Escuta>,
    /// Nível do medidor, de 0 a 1.
    nivel_da_voz: f32,
    /// Quando chegou o último pacote de voz.
    ultima_voz: Option<Instant>,
    /// O controle virtual para os jogos, enquanto ligado.
    controle_virtual: Option<Virtual>,
    /// O controle virtual que falhou: não tenta de novo até o ajuste mudar.
    falha_do_virtual: Option<ParaJogos>,
    /// Quando o controle virtual pode ser ligado, depois de o sistema soltar o
    /// anterior.
    proxima_ligacao_do_virtual: Instant,
    /// Quando chegou o último relatório do controle.
    ultimo_relatorio: Instant,
    /// Última vibração que um jogo pediu ao Xbox virtual.
    vibracao_do_jogo: (u8, u8),
    /// Pulsos de vibração que ainda faltam, e quando começa o próximo.
    pulsos: Option<(u8, Instant)>,
    /// Até quando as luzes contam.
    contagem: Option<Instant>,
    /// Luzes acesas na contagem, como foram mandadas ao controle.
    luzes_da_contagem: Option<u8>,
    /// O gesto dos monitores, como foi avisado pela última vez.
    teclas_do_gesto: Teclas,
    /// O que já estava apertado quando a pergunta apareceu, até ser solto.
    de_antes_da_pergunta: Teclas,
    /// A pergunta já estava aberta no relatório anterior.
    perguntava: bool,
    avisar_o_gesto: Box<dyn Fn(Teclas) + Send>,
}

impl Trabalho {
    fn novo(
        desejado: Desejado,
        estado: Arc<Mutex<Estado>>,
        avisar: Box<dyn Fn(Mudanca) + Send>,
        avisar_o_gesto: Box<dyn Fn(Teclas) + Send>,
    ) -> Self {
        let agora = Instant::now();
        Self {
            estado,
            avisar,
            ultimo_aviso: agora,
            aviso_pendente: None,
            avisada: None,
            ultimo_uso: agora,
            marca_anterior: None,
            instante: 0,
            desejado,
            mouse: Mouse::novo(Ajustes::PADRAO),
            mouse_ligado: false,
            mouse_permitido: true,
            ponteiro: Ponteiro::novo(),
            inicio: agora,
            modo_de_vibracao: ModoDeVibracao::Classico,
            fim_da_vibracao: None,
            inicio_da_janela: agora,
            relatorios_na_janela: 0,
            bateria: 100,
            proximo_quadro_de_luz: agora,
            ultima_cor_enviada: None,
            calibracao: None,
            inclinacao: Inclinacao::default(),
            instante_da_leitura: None,
            mudo_apertado: false,
            som: None,
            som_do_jogo: Vec::new(),
            proxima_abertura_do_som: agora,
            quadros_para_desligar_o_microfone: 0,
            escuta: None,
            nivel_da_voz: 0.0,
            ultima_voz: None,
            controle_virtual: None,
            falha_do_virtual: None,
            proxima_ligacao_do_virtual: agora,
            ultimo_relatorio: agora,
            vibracao_do_jogo: (0, 0),
            pulsos: None,
            contagem: None,
            luzes_da_contagem: None,
            teclas_do_gesto: Teclas::default(),
            de_antes_da_pergunta: Teclas::default(),
            perguntava: false,
            avisar_o_gesto,
        }
    }

    fn rodar(mut self, recebidos: &Receiver<Comando>) {
        // Se a abertura anterior fechou com o controle real escondido, mostra.
        crate::controle_virtual::desfazer_o_que_ficou();
        let mut hid = match Hid::novo() {
            Ok(hid) => hid,
            Err(e) => {
                self.publicar(|estado| estado.conexao = Conexao::SemHid(e.to_string()));
                // Sem HID não há o que fazer além de esperar o fim.
                while let Ok(comando) = recebidos.recv() {
                    if matches!(comando, Comando::Encerrar) {
                        return;
                    }
                }
                return;
            }
        };
        loop {
            self.publicar_a_procura();
            let encontrados = hid.procurar();
            let aberto = encontrados.first().map(|encontrado| hid.abrir(encontrado));
            let pausa = match aberto {
                Some(Ok(controle)) => {
                    let seguir = self.conversar(controle, recebidos);
                    // O jogo não fica com um botão preso.
                    match self.controle_virtual.as_ref().map(Virtual::painel) {
                        Some(PainelVirtual::Xbox(p)) => p.soltar(),
                        Some(PainelVirtual::DualSense(p)) => p.soltar(),
                        None => {}
                    }
                    // Nem o gesto fica pela metade.
                    self.acompanhar_o_gesto(None);
                    // Sem o controle, a captura do som não fica aberta.
                    self.parar_o_som();
                    self.desligar_o_medidor_pela_queda();
                    if let Seguir::Parar = seguir {
                        return;
                    }
                    PAUSA_DEPOIS_DA_QUEDA
                }
                Some(Err(e)) => {
                    // A mesma falha a cada segundo não acorda a interface.
                    let erro = Some(e.to_string());
                    if travar(&self.estado).ultimo_erro != erro {
                        self.publicar(|estado| estado.ultimo_erro = erro);
                    }
                    INTERVALO_DA_PROCURA
                }
                None => INTERVALO_DA_PROCURA,
            };
            if let Seguir::Parar = self.esperar(recebidos, pausa) {
                return;
            }
        }
    }

    /// Controle imaginário: relatórios gerados, sem HID e sem mouse.
    fn demonstrar(mut self, recebidos: &Receiver<Comando>) {
        self.mouse_permitido = false;
        // Ele aperta um botão por vez, sozinho: responderia no lugar da pessoa
        // se a imagem fica na TV.
        self.avisar_o_gesto = Box::new(|_| {});
        let aparelho = Aparelho {
            nome: "DualSense",
            transporte: Transporte::Bluetooth,
            firmware: None,
            calibrado: false,
            imaginario: true,
        };
        self.recomecar_os_sensores(None);
        self.publicar(|estado| estado.conexao = Conexao::Conectado(aparelho));
        loop {
            match recebidos.recv_timeout(INTERVALO_DA_DEMONSTRACAO) {
                Ok(comando) => {
                    if let Seguir::Parar = self.atender(comando, None) {
                        return;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    let segundos = self.inicio.elapsed().as_secs_f64();
                    let relatorio = demonstracao::relatorio(segundos);
                    match entrada::interpretar(&relatorio) {
                        Ok(entrada) => {
                            self.trocar_o_mudo_se_apertou(entrada.botoes.mudo());
                            self.receber(entrada);
                        }
                        Err(e) => {
                            self.publicar(|estado| {
                                estado.ultimo_erro =
                                    Some(com(t().erro_demonstracao, &[&format!("{e:?}")]));
                            });
                        }
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.avisar_o_pendente();
        }
    }

    /// Sem controle: atende pedidos até o tempo acabar.
    fn esperar(&mut self, recebidos: &Receiver<Comando>, tempo: Duration) -> Seguir {
        let limite = Instant::now().checked_add(tempo);
        loop {
            let resta = limite.map_or(Duration::ZERO, |l| {
                l.saturating_duration_since(Instant::now())
            });
            if resta.is_zero() {
                return Seguir::Continuar;
            }
            match recebidos.recv_timeout(resta) {
                Ok(comando) => {
                    if let Seguir::Parar = self.atender(comando, None) {
                        return Seguir::Parar;
                    }
                }
                Err(RecvTimeoutError::Timeout) => return Seguir::Continuar,
                Err(RecvTimeoutError::Disconnected) => return Seguir::Parar,
            }
        }
    }

    /// Com o controle aberto: lê, aplica pedidos, anima a luz e move o
    /// mouse até ele sumir.
    fn conversar(&mut self, mut controle: Controle, recebidos: &Receiver<Comando>) -> Seguir {
        let firmware = controle.versao().ok().map(|versao| {
            self.modo_de_vibracao = versao.vibracao_indicada(controle.id_do_produto());
            versao.firmware
        });
        let aparelho = Aparelho {
            nome: controle.nome(),
            transporte: controle.transporte(),
            firmware,
            calibrado: controle.calibracao().is_some(),
            imaginario: false,
        };
        self.recomecar_os_sensores(controle.calibracao().copied());
        self.publicar(|estado| {
            estado.conexao = Conexao::Conectado(aparelho);
            estado.ultimo_erro = None;
        });
        let cor = self.cor_da_luz();
        if let Err(e) = controle.enviar(&self.desejado.saida(controle.transporte(), cor)) {
            self.publicar(|estado| estado.ultimo_erro = Some(e.to_string()));
            return Seguir::Continuar;
        }
        self.ultima_cor_enviada = Some(cor);
        self.luzes_da_contagem = None;
        let agora = Instant::now();
        self.inicio_da_janela = agora;
        self.relatorios_na_janela = 0;
        // Controle novo: começa lendo cada relatório na hora.
        self.ultimo_uso = agora;
        self.ultimo_relatorio = agora;
        // E o controle virtual que falhou com a conexão anterior (o controle
        // caiu enquanto ele ligava, por exemplo) ganha outra chance.
        self.falha_do_virtual = None;
        loop {
            // Com o controle parado, o serviço dorme um pouco em vez de
            // acordar a cada relatório. Um pedido da interface acorda na hora.
            let em_lotes = self.pode_ler_em_lotes();
            if em_lotes {
                match recebidos.recv_timeout(PAUSA_DO_CONTROLE_PARADO) {
                    Ok(comando) => {
                        if let Seguir::Parar = self.atender(comando, Some(&mut controle)) {
                            return Seguir::Parar;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {
                        self.despedir(Some(&mut controle));
                        return Seguir::Parar;
                    }
                }
            }
            loop {
                match recebidos.try_recv() {
                    Ok(comando) => {
                        if let Seguir::Parar = self.atender(comando, Some(&mut controle)) {
                            return Seguir::Parar;
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.despedir(Some(&mut controle));
                        return Seguir::Parar;
                    }
                }
            }
            self.parar_vibracao_se_acabou(&mut controle);
            self.pulsar(&mut controle);
            self.contar_nas_luzes(&mut controle);
            self.animar_luz(&mut controle);
            self.cuidar_do_som(&mut controle);
            self.cuidar_do_virtual(&mut controle);
            let (leituras, espera_ms) = if em_lotes {
                (RELATORIOS_POR_LOTE, 0)
            } else {
                (1, ESPERA_DA_LEITURA_MS)
            };
            for _ in 0..leituras {
                match self.ler(&mut controle, espera_ms) {
                    Ok(true) => self.ultimo_relatorio = Instant::now(),
                    Ok(false) => break,
                    Err(e) => {
                        self.soltar_mouse();
                        self.publicar(|estado| estado.ultimo_erro = Some(e.to_string()));
                        return Seguir::Continuar;
                    }
                }
            }
            if silencio_e_queda(self.ultimo_relatorio, Instant::now()) {
                self.soltar_mouse();
                return Seguir::Continuar;
            }
            self.contar_taxa();
            self.avisar_o_pendente();
        }
    }

    /// Lê um relatório, esperando até `espera_ms`, e faz o que ele pede. Diz
    /// se chegou algo que serviu; `false` é fila vazia ou relatório
    /// descartado.
    fn ler(&mut self, controle: &mut Controle, espera_ms: i32) -> Result<bool, ds_hid::Erro> {
        match controle.ler(espera_ms)? {
            Some(Lido::Voz(pacote)) => self.ouvir(&pacote),
            Some(Lido::Estado(entrada)) => {
                // A calibração pode chegar depois, numa nova tentativa.
                self.calibracao = controle.calibracao().copied();
                if self.trocar_o_mudo_se_apertou(entrada.botoes.mudo()) {
                    let mudo = self.desejado.microfone_no_mudo;
                    let saida = Saida::nova()
                        .com_led_do_mudo(mudo)
                        .com_microfone_no_mudo(mudo);
                    self.enviar(controle, &saida);
                }
                self.publicar_no_virtual(&entrada, controle.ultimo_estado());
                self.receber(entrada);
            }
            None => return Ok(false),
        }
        Ok(true)
    }

    /// Dá para ler os relatórios em lotes? Só com o controle parado e sem
    /// nada que precise de cada relatório na hora em que chega: jogo com o
    /// controle virtual, som, medidor de voz, vibração de teste e luz
    /// animada.
    ///
    /// Em lotes nenhum relatório se perde: o sistema guarda os que chegam e o
    /// serviço lê todos, em ordem, a cada [`PAUSA_DO_CONTROLE_PARADO`]. O que
    /// muda é que o primeiro toque depois de um tempo parado é visto com esse
    /// atraso, no máximo. Dali em diante, e por [`CONTROLE_EM_USO`] depois do
    /// último uso, cada relatório volta a ser lido na hora.
    fn pode_ler_em_lotes(&self) -> bool {
        self.ultimo_uso.elapsed() >= CONTROLE_EM_USO
            && self.controle_virtual.is_none()
            && self.som.is_none()
            && !self.desejado.medidor_de_voz
            && self.quadros_para_desligar_o_microfone == 0
            && self.fim_da_vibracao.is_none()
            && self.pulsos.is_none()
            && self.contagem.is_none()
            && self.luzes_da_contagem.is_none()
            && !self.desejado.luz.efeito.animado()
    }

    /// Sem controle: mostra a procura. Só publica quando isso é novidade,
    /// para a procura de cada segundo não acordar a interface.
    fn publicar_a_procura(&mut self) {
        let novidade = {
            let estado = travar(&self.estado);
            estado.conexao != Conexao::Procurando
                || estado.entrada.is_some()
                || estado.movimento.is_some()
                || estado.relatorios_por_segundo != 0
        };
        if novidade {
            self.publicar(|estado| {
                estado.conexao = Conexao::Procurando;
                estado.entrada = None;
                estado.movimento = None;
                estado.relatorios_por_segundo = 0;
            });
        }
    }

    fn atender(&mut self, comando: Comando, controle: Option<&mut Controle>) -> Seguir {
        match comando {
            Comando::Aplicar(desejado) => {
                if self.desejado.medidor_de_voz && !desejado.medidor_de_voz {
                    self.quadros_para_desligar_o_microfone = QUADROS_PARA_DESLIGAR_O_MICROFONE;
                }
                if desejado.para_jogos != self.desejado.para_jogos {
                    // Outra escolha: tenta de novo, mesmo depois de uma falha.
                    self.falha_do_virtual = None;
                }
                if desejado.som_do_pc.ligado && !self.desejado.som_do_pc.ligado {
                    // Ligar a chave tenta na hora, mesmo logo depois de uma falha.
                    self.proxima_abertura_do_som = Instant::now();
                }
                self.desejado = desejado;
                if let Some(controle) = controle {
                    let cor = self.cor_da_luz();
                    let saida = desejado.saida(controle.transporte(), cor);
                    self.enviar(controle, &saida);
                    self.ultima_cor_enviada = Some(cor);
                    // Durante a contagem, as luzes voltam a ser dela.
                    self.luzes_da_contagem = None;
                }
            }
            Comando::Vibrar {
                esquerdo,
                direito,
                duracao,
            } => {
                if let Some(controle) = controle {
                    let saida =
                        Saida::nova().com_vibracao(esquerdo, direito, self.modo_de_vibracao);
                    self.enviar(controle, &saida);
                    self.fim_da_vibracao = Instant::now().checked_add(duracao);
                }
            }
            Comando::Mouse { ligado, ajustes } => {
                self.mouse.ajustar(ajustes);
                if self.mouse_ligado && !ligado {
                    self.soltar_mouse();
                }
                self.mouse_ligado = ligado;
                if !ligado {
                    self.publicar(|estado| estado.aviso_do_mouse = None);
                }
            }
            Comando::ZerarSensores => self.inclinacao.zerar(),
            Comando::Pulsos(quantos) => self.pulsos = Some((quantos, Instant::now())),
            Comando::Contagem(ate) => self.contagem = ate,
            Comando::Encerrar => {
                self.despedir(controle);
                return Seguir::Parar;
            }
        }
        Seguir::Continuar
    }

    /// Mantém o controle virtual para os jogos: liga quando o ajuste pede,
    /// troca quando ele muda, desliga quando volta a "Nenhum", publica a
    /// situação e devolve ao controle real a vibração e os comandos dos
    /// jogos. Só pelo Bluetooth: pelo cabo o Windows já mostra o controle.
    fn cuidar_do_virtual(&mut self, controle: &mut Controle) {
        let pedido = self.desejado.para_jogos;
        let atual = self.controle_virtual.as_ref().map(Virtual::tipo);
        if atual.is_some() && atual != Some(pedido) {
            self.controle_virtual = None;
            self.vibracao_do_jogo = (0, 0);
        }
        if pedido == ParaJogos::Nenhum {
            self.falha_do_virtual = None;
            self.publicar_o_virtual(SituacaoDoVirtual::Desligado);
            return;
        }
        if self.controle_virtual.as_ref().is_some_and(Virtual::caiu) {
            // O sistema soltou o virtual (na suspensão, por exemplo): liga
            // outro daqui a pouco.
            self.controle_virtual = None;
            self.vibracao_do_jogo = (0, 0);
            self.proxima_ligacao_do_virtual = Instant::now() + PAUSA_PARA_RELIGAR_O_VIRTUAL;
            self.publicar_o_virtual(SituacaoDoVirtual::Ligando);
        }
        if self.controle_virtual.is_none()
            && self.falha_do_virtual != Some(pedido)
            && Instant::now() >= self.proxima_ligacao_do_virtual
        {
            if controle.transporte() != Transporte::Bluetooth {
                self.falhar_o_virtual(pedido, t().virtual_so_bluetooth);
                return;
            }
            let espelho = espelho_do_controle(controle);
            match Virtual::ligar(pedido, espelho) {
                Ok(v) => self.controle_virtual = Some(v),
                Err(e) => {
                    self.falhar_o_virtual(pedido, &e);
                    return;
                }
            }
        }
        let Some(v) = self.controle_virtual.as_mut() else {
            return;
        };
        let situacao = v.situacao();
        if let SituacaoDoVirtual::Falhou(e) = &situacao {
            let e = e.clone();
            self.controle_virtual = None;
            self.falhar_o_virtual(pedido, &e);
            return;
        }
        let painel = v.painel().clone();
        self.publicar_o_virtual(situacao);
        match painel {
            PainelVirtual::Xbox(p) => {
                let pedida = p.vibracao();
                if pedida != self.vibracao_do_jogo {
                    self.vibracao_do_jogo = pedida;
                    let saida =
                        Saida::nova().com_vibracao(pedida.0, pedida.1, self.modo_de_vibracao);
                    self.enviar(controle, &saida);
                }
            }
            PainelVirtual::DualSense(p) => {
                for relatorio in p.tirar_saidas() {
                    if let Ok(comum) =
                        <[u8; TAMANHO_COMUM]>::try_from(&relatorio[1..=TAMANHO_COMUM])
                        && let Err(e) = controle.enviar_parte_comum(&comum)
                    {
                        self.publicar(|estado| estado.ultimo_erro = Some(e.to_string()));
                    }
                }
            }
        }
    }

    /// Entrega o estado do controle real ao controle virtual.
    fn publicar_no_virtual(&self, entrada: &Entrada, cru: &[u8]) {
        match self.controle_virtual.as_ref().map(Virtual::painel) {
            Some(PainelVirtual::Xbox(p)) => p.publicar(entrada),
            Some(PainelVirtual::DualSense(p)) => p.publicar_bluetooth(cru),
            None => {}
        }
    }

    /// Não deu para ligar: mostra o motivo e não tenta de novo até o ajuste
    /// mudar.
    fn falhar_o_virtual(&mut self, pedido: ParaJogos, motivo: &str) {
        self.falha_do_virtual = Some(pedido);
        self.publicar_o_virtual(SituacaoDoVirtual::Falhou(motivo.to_owned()));
    }

    /// Mostra a situação do controle virtual à interface, se mudou.
    fn publicar_o_virtual(&mut self, situacao: SituacaoDoVirtual) {
        if travar(&self.estado).controle_para_jogos != situacao {
            self.publicar(|estado| estado.controle_para_jogos = situacao);
        }
    }

    /// O botão de mudo do controle: ao ser apertado, troca o mudo do
    /// microfone e conta a troca no estado, para a interface acompanhar.
    /// Diz se trocou.
    fn trocar_o_mudo_se_apertou(&mut self, apertado: bool) -> bool {
        let trocou = apertado && !self.mudo_apertado;
        self.mudo_apertado = apertado;
        if trocou {
            self.desejado.microfone_no_mudo = !self.desejado.microfone_no_mudo;
            self.publicar(|estado| {
                estado.apertos_do_mudo = estado.apertos_do_mudo.wrapping_add(1);
            });
        }
        trocou
    }

    /// O painel do DualSense de cabo virtual, enquanto o jogo mantém a placa
    /// de som dele aberta.
    fn jogo_com_som(&self) -> Option<ds_virtual::dualsense::Painel> {
        match self.controle_virtual.as_ref().map(Virtual::painel) {
            Some(PainelVirtual::DualSense(p)) if p.som_aberto() => Some(p.clone()),
            _ => None,
        }
    }

    /// Mantém o fluxo de som ao controle: abre quando o som do PC, o som de um
    /// jogo ou o medidor de voz pede, entrega os quadros que já estão na hora e
    /// fecha quando ninguém mais pede. Quem escreve no controle é outra thread
    /// ([`crate::envio_de_som`]).
    fn cuidar_do_som(&mut self, controle: &mut Controle) {
        let pedido = self.desejado.som_do_pc;
        let microfone = self.desejado.medidor_de_voz;
        let continuo = microfone || self.quadros_para_desligar_o_microfone > 0;
        let jogo = self.jogo_com_som();
        if controle.transporte() != Transporte::Bluetooth
            || !(pedido.ligado || continuo || jogo.is_some())
        {
            self.parar_o_som();
            return;
        }
        // A chave do som do PC mudou: abre de novo, com ou sem captura.
        if self
            .som
            .as_ref()
            .is_some_and(|som| som.transmissao.captando() != pedido.ligado)
        {
            self.som = None;
        }
        let agora = Instant::now();
        if self.som.is_none() {
            if agora < self.proxima_abertura_do_som {
                return;
            }
            match Self::abrir_o_som(controle, agora, pedido.ligado) {
                Ok(som) => self.som = Some(som),
                Err(e) => {
                    self.falhar_o_som(e, agora);
                    return;
                }
            }
        }
        if let Some(som) = self.som.as_mut() {
            if let Some(jogo) = &jogo {
                self.som_do_jogo.clear();
                jogo.tirar_som(&mut self.som_do_jogo);
                som.transmissao
                    .por_do_jogo(&self.som_do_jogo, ganho_do_jogo(jogo.volume_do_som()));
            } else {
                som.transmissao.sem_jogo();
            }
        }
        for _ in 0..QUADROS_DE_SOM_POR_VOLTA {
            let Some(som) = self.som.as_mut() else {
                break;
            };
            let quadro = som
                .transmissao
                .proximo_quadro(Instant::now(), pedido.volume, continuo);
            let entregue = match quadro {
                Ok(Some(quadro)) => som
                    .envio
                    .mandar(Envio { quadro, microfone })
                    .map_err(Parada::Falha),
                Ok(None) => break,
                Err(parada) => Err(parada),
            };
            match entregue {
                Ok(()) => {
                    if !microfone {
                        self.quadros_para_desligar_o_microfone =
                            self.quadros_para_desligar_o_microfone.saturating_sub(1);
                    }
                }
                // A saída de som padrão mudou: abre de novo na próxima volta.
                Err(Parada::Reabrir) => self.som = None,
                Err(Parada::Falha(e)) => {
                    self.falhar_o_som(e, agora);
                    return;
                }
            }
        }
        let situacao = match &self.som {
            _ if !pedido.ligado => SituacaoDoSom::Desligado,
            Some(som) if som.transmissao.tocando() => SituacaoDoSom::Tocando,
            _ => SituacaoDoSom::Silencio,
        };
        self.publicar_o_som(situacao);
        self.conferir_a_voz(agora);
    }

    /// Um pacote de voz chegou: mede o pico, com uma queda suave para a barra
    /// não piscar.
    fn ouvir(&mut self, pacote: &[u8; BYTES_DO_PACOTE]) {
        if !self.desejado.medidor_de_voz {
            return;
        }
        if self.escuta.is_none() {
            match Escuta::nova() {
                Ok(escuta) => self.escuta = Some(escuta),
                Err(e) => {
                    self.publicar(|estado| estado.ultimo_erro = Some(e));
                    return;
                }
            }
        }
        let Some(pico) = self.escuta.as_mut().and_then(|escuta| escuta.pico(pacote)) else {
            return;
        };
        self.ultima_voz = Some(Instant::now());
        let nivel = pico.max(self.nivel_da_voz * QUEDA_DO_MEDIDOR);
        self.nivel_da_voz = nivel;
        // A página do áudio mostra o medidor no ritmo dela.
        travar(&self.estado).voz = Some(nivel);
    }

    /// Sem pacotes de voz há um tempo, o medidor mostra que a voz não chega.
    fn conferir_a_voz(&mut self, agora: Instant) {
        let chegando = self.desejado.medidor_de_voz
            && self
                .ultima_voz
                .is_some_and(|ultima| agora.saturating_duration_since(ultima) < VOZ_SUMIDA);
        if !chegando && travar(&self.estado).voz.is_some() {
            self.nivel_da_voz = 0.0;
            self.publicar(|estado| estado.voz = None);
        }
    }

    /// O controle caiu com o medidor ligado: desliga o medidor, para não ligar
    /// o microfone de novo na reconexão, e avisa a interface.
    fn desligar_o_medidor_pela_queda(&mut self) {
        if !self.desejado.medidor_de_voz {
            return;
        }
        self.desejado.medidor_de_voz = false;
        self.quadros_para_desligar_o_microfone = 0;
        self.publicar(|estado| {
            estado.quedas_com_o_medidor = estado.quedas_com_o_medidor.wrapping_add(1);
            estado.voz = None;
        });
    }

    /// Abre o fluxo e liga o alto-falante do controle, do jeito conferido na
    /// issue 29: caminho do alto-falante, volume e pré-ganho.
    fn abrir_o_som(controle: &mut Controle, agora: Instant, captar: bool) -> Result<Som, String> {
        let transmissao = Transmissao::abrir(agora, captar)?;
        let saida = Saida::nova()
            .com_saida_de_audio(SaidaDeAudio::AltoFalante)
            .com_volume_do_alto_falante(VOLUME_DO_ALTO_FALANTE_NO_SOM)
            .com_pre_ganho_do_alto_falante(PRE_GANHO_NO_SOM);
        controle.enviar(&saida).map_err(|e| e.to_string())?;
        let canal = controle.canal_de_som().map_err(|e| e.to_string())?;
        let envio = EnvioDeSom::comecar(move |Envio { quadro, microfone }| {
            canal
                .enviar(
                    quadro.contador,
                    &quadro.haptica,
                    Destino::AltoFalante,
                    &quadro.som,
                    *microfone,
                )
                .map_err(|e| e.to_string())
        })?;
        Ok(Som { transmissao, envio })
    }

    /// Fecha o som, mostra o motivo e marca a próxima tentativa.
    fn falhar_o_som(&mut self, motivo: String, agora: Instant) {
        self.som = None;
        self.proxima_abertura_do_som = agora
            .checked_add(PAUSA_DEPOIS_DA_FALHA_DO_SOM)
            .unwrap_or(agora);
        self.publicar_o_som(SituacaoDoSom::Falhou(motivo));
    }

    /// Fecha a captura e para de mandar som.
    fn parar_o_som(&mut self) {
        self.som = None;
        self.publicar_o_som(SituacaoDoSom::Desligado);
        if travar(&self.estado).voz.is_some() {
            self.nivel_da_voz = 0.0;
            self.publicar(|estado| estado.voz = None);
        }
    }

    /// Mostra a situação do som à interface, se mudou.
    fn publicar_o_som(&mut self, situacao: SituacaoDoSom) {
        if travar(&self.estado).som_do_pc != situacao {
            self.publicar(|estado| estado.som_do_pc = situacao);
        }
    }

    /// Cor da barra de luz agora, pelo efeito escolhido.
    fn cor_da_luz(&self) -> Cor {
        self.desejado
            .luz
            .cor_em(self.inicio.elapsed().as_secs_f64(), self.bateria)
    }

    /// Manda o próximo quadro da luz, se o efeito muda com o tempo ou com a
    /// bateria. A luz fixa só é enviada quando a interface pede.
    fn animar_luz(&mut self, controle: &mut Controle) {
        if self.contagem.is_some() {
            return;
        }
        let efeito = self.desejado.luz.efeito;
        let intervalo = if efeito.animado() {
            INTERVALO_DA_LUZ_ANIMADA
        } else if efeito == EfeitoDeLuz::Bateria {
            INTERVALO_DA_LUZ_DA_BATERIA
        } else {
            return;
        };
        let agora = Instant::now();
        if agora < self.proximo_quadro_de_luz {
            return;
        }
        self.proximo_quadro_de_luz = agora.checked_add(intervalo).unwrap_or(agora);
        let cor = self.cor_da_luz();
        if self.ultima_cor_enviada != Some(cor) {
            self.enviar(controle, &Saida::nova().com_barra_de_luz(cor));
            self.ultima_cor_enviada = Some(cor);
        }
    }

    /// Dá o próximo pulso de vibração, se já é hora.
    fn pulsar(&mut self, controle: &mut Controle) {
        let Some((faltam, quando)) = self.pulsos else {
            return;
        };
        let agora = Instant::now();
        if agora < quando {
            return;
        }
        self.pulsos = match faltam {
            0 => None,
            _ => {
                let saida = Saida::nova().com_vibracao(
                    FORCA_DO_PULSO,
                    FORCA_DO_PULSO,
                    self.modo_de_vibracao,
                );
                self.enviar(controle, &saida);
                self.fim_da_vibracao = Some(agora + DURACAO_DO_PULSO);
                (faltam > 1).then(|| (faltam - 1, agora + DURACAO_DO_PULSO + ENTRE_PULSOS))
            }
        };
    }

    /// Enquanto a troca de monitor espera a resposta, a barra fica âmbar e as
    /// cinco luzes de jogador apagam uma a uma. No fim, tudo volta ao que a
    /// pessoa escolheu.
    fn contar_nas_luzes(&mut self, controle: &mut Controle) {
        let Some(ate) = self.contagem else {
            if self.luzes_da_contagem.take().is_some() {
                let cor = self.cor_da_luz();
                let saida = Saida::nova()
                    .com_barra_de_luz(cor)
                    .com_leds_de_jogador(self.desejado.leds_de_jogador);
                self.enviar(controle, &saida);
                self.ultima_cor_enviada = Some(cor);
            }
            return;
        };
        let luzes = luzes_da_contagem(ate.saturating_duration_since(Instant::now()));
        if self.luzes_da_contagem != Some(luzes) {
            self.luzes_da_contagem = Some(luzes);
            let saida = Saida::nova()
                .com_barra_de_luz(COR_DA_CONTAGEM)
                .com_leds_de_jogador(luzes);
            self.enviar(controle, &saida);
        }
    }

    /// Avisa a troca de monitor do que mudou no gesto dela. Quase todo
    /// relatório não muda nada aqui, e o que é do jogo fica no jogo: o
    /// direcional só conta com L1 e R1 presos ou com a pergunta aberta, e o ✕
    /// e o ○, só com ela.
    fn acompanhar_o_gesto(&mut self, entrada: Option<&Entrada>) {
        let perguntando = self.contagem.is_some();
        let teclas = entrada.map_or_else(Teclas::default, |entrada| {
            teclas_do_gesto(entrada, perguntando)
        });
        // O que já vinha apertado quando a pergunta apareceu não é resposta:
        // conta só depois de solto e apertado de novo.
        self.de_antes_da_pergunta = if perguntando && !self.perguntava {
            teclas.so_a_resposta()
        } else {
            teclas.ainda(self.de_antes_da_pergunta)
        };
        // Com L1 e R1, o direcional é o gesto, e não a pergunta. Soltar os
        // dois antes dele não pode tirar o foco de onde está.
        if teclas.ombros {
            self.de_antes_da_pergunta.para_ficar = teclas.para_ficar;
        }
        self.perguntava = perguntando;
        let teclas = teclas.sem(self.de_antes_da_pergunta);
        if teclas != self.teclas_do_gesto {
            self.teclas_do_gesto = teclas;
            (self.avisar_o_gesto)(teclas);
        }
    }

    /// Ao sair: solta o mouse, para a vibração e deixa os gatilhos livres,
    /// para o controle não ficar duro depois que o aplicativo fecha.
    fn despedir(&mut self, controle: Option<&mut Controle>) {
        self.soltar_mouse();
        if let Some(controle) = controle {
            // Com o microfone ligado, alguns quadros sem o bit o desligam.
            if self.desejado.medidor_de_voz
                && let Some(som) = self.som.as_mut()
            {
                for _ in 0..QUADROS_PARA_DESLIGAR_O_MICROFONE {
                    if let Ok(quadro) = som.transmissao.silencio() {
                        let _ = som.envio.mandar(Envio {
                            quadro,
                            microfone: false,
                        });
                    }
                    thread::sleep(Duration::from_nanos(NANOSSEGUNDOS_POR_QUADRO));
                }
                som.envio.esvaziar(ESPERA_DOS_ULTIMOS_QUADROS);
            }
            let saida = Saida::nova()
                .com_vibracao(0, 0, self.modo_de_vibracao)
                .com_gatilho_esquerdo(EfeitoGatilho::desligado())
                .com_gatilho_direito(EfeitoGatilho::desligado());
            // O aplicativo está fechando; uma falha aqui não tem a quem ser
            // mostrada.
            let _ = controle.enviar(&saida);
        }
    }

    fn enviar(&mut self, controle: &mut Controle, saida: &Saida) {
        if let Err(e) = controle.enviar(saida) {
            self.publicar(|estado| estado.ultimo_erro = Some(e.to_string()));
        }
    }

    fn parar_vibracao_se_acabou(&mut self, controle: &mut Controle) {
        if let Some(fim) = self.fim_da_vibracao
            && Instant::now() >= fim
        {
            self.fim_da_vibracao = None;
            let saida = Saida::nova().com_vibracao(0, 0, self.modo_de_vibracao);
            self.enviar(controle, &saida);
        }
    }

    fn receber(&mut self, entrada: Entrada) {
        self.relatorios_na_janela = self.relatorios_na_janela.saturating_add(1);
        self.bateria = entrada.bateria.percentual.min(100);
        self.acompanhar_o_gesto(Some(&entrada));
        let instante = self.instante_do_relatorio(entrada.marca_de_tempo_dos_sensores);
        if self.mouse_ligado && self.mouse_permitido {
            let eventos = self
                .mouse
                .processar(entrada.toques, entrada.botoes.touchpad(), instante);
            if !eventos.is_empty() {
                let resultado = self.ponteiro.aplicar(eventos.iter());
                self.registrar_aviso_do_mouse(resultado);
            }
        }
        // O botão PS não é tratado aqui: ele segue para quem já lê o controle
        // (a Steam aberta). Virar o botão Xbox de verdade depende do controle
        // Xbox virtual (issues 18 e 2).
        let leitura = Leitura::de(
            entrada.giroscopio,
            entrada.acelerometro,
            self.calibracao.as_ref(),
        );
        let passo = self.instante_da_leitura.map_or(f32::INFINITY, |antes| {
            Duration::from_micros(instante.saturating_sub(antes)).as_secs_f32()
        });
        self.instante_da_leitura = Some(instante);
        self.inclinacao.atualizar(&leitura, passo);
        let movimento = self.inclinacao.movimento(&leitura);
        let mut estado = travar(&self.estado);
        estado.entrada = Some(entrada);
        estado.movimento = Some(movimento);
        drop(estado);

        // Só os sensores mudaram: ninguém é avisado.
        let mudanca = match &self.avisada {
            None => Some(Mudanca::Situacao),
            Some(antes) if situacao_mudou(antes, &entrada) => Some(Mudanca::Situacao),
            Some(antes) if teclas_mudaram(antes, &entrada) => Some(Mudanca::Teclas),
            Some(_) => None,
        };
        if mudanca == Some(Mudanca::Teclas) || leitura.em_movimento() {
            self.ultimo_uso = Instant::now();
        }
        if let Some(mudanca) = mudanca {
            self.avisada = Some(entrada);
            self.notar(mudanca);
        }
    }

    /// O instante de um relatório, em microssegundos, para o mouse e para a
    /// inclinação.
    ///
    /// Anda pelo relógio dos sensores do próprio controle, que vem em cada
    /// relatório. Assim o intervalo entre dois relatórios é o verdadeiro
    /// mesmo quando eles são lidos em lote, todos no mesmo instante do
    /// computador. No primeiro relatório, com o relógio parado ou depois de
    /// um salto, vale o relógio do computador. O instante nunca volta.
    fn instante_do_relatorio(&mut self, marca: u32) -> u64 {
        // O relógio dos sensores conta terços de microssegundo.
        let passo = self
            .marca_anterior
            .map(|antes| u64::from(marca.wrapping_sub(antes)) / 3);
        self.marca_anterior = Some(marca);
        self.instante = match passo {
            Some(passo) if (1..=MAIOR_PASSO_DO_RELOGIO_US).contains(&passo) => {
                self.instante.saturating_add(passo)
            }
            _ => {
                let do_computador =
                    u64::try_from(self.inicio.elapsed().as_micros()).unwrap_or(u64::MAX);
                do_computador.max(self.instante)
            }
        };
        self.instante
    }

    /// Controle novo: a inclinação recomeça, com a calibração dele.
    fn recomecar_os_sensores(&mut self, calibracao: Option<Calibracao>) {
        self.calibracao = calibracao;
        self.inclinacao = Inclinacao::default();
        self.instante_da_leitura = None;
        self.avisada = None;
        // O relógio do controle novo começa de outro ponto.
        self.marca_anterior = None;
    }

    fn contar_taxa(&mut self) {
        if self.inicio_da_janela.elapsed() >= JANELA_DA_TAXA {
            let taxa = self.relatorios_na_janela;
            self.relatorios_na_janela = 0;
            self.inicio_da_janela = Instant::now();
            // Nenhuma tela mostra a taxa: ela não acorda a interface.
            travar(&self.estado).relatorios_por_segundo = taxa;
        }
    }

    fn soltar_mouse(&mut self) {
        let eventos = self.mouse.soltar_tudo();
        if !eventos.is_empty() && self.mouse_permitido {
            let resultado = self.ponteiro.aplicar(eventos.iter());
            self.registrar_aviso_do_mouse(resultado);
        }
    }

    fn registrar_aviso_do_mouse(&mut self, resultado: Result<(), String>) {
        let aviso = resultado.err();
        let mudou = travar(&self.estado).aviso_do_mouse != aviso;
        if mudou {
            self.publicar(|estado| estado.aviso_do_mouse = aviso);
        }
    }

    /// Muda a situação e avisa a interface na hora.
    fn publicar(&mut self, mudar: impl FnOnce(&mut Estado)) {
        mudar(&mut travar(&self.estado));
        self.ultimo_aviso = Instant::now();
        // Quem acorda com a situação já vê o resto.
        self.aviso_pendente = None;
        (self.avisar)(Mudanca::Situacao);
    }

    /// Anota uma mudança que chegou num relatório e avisa a interface, mas no
    /// máximo umas 30 vezes por segundo: os relatórios chegam centenas de
    /// vezes por segundo. Entre dois avisos fica a mudança que mais importa.
    fn notar(&mut self, mudanca: Mudanca) {
        self.aviso_pendente = self.aviso_pendente.max(Some(mudanca));
        self.avisar_o_pendente();
    }

    /// Dá o aviso que esperava o intervalo mínimo, se ele já passou.
    fn avisar_o_pendente(&mut self) {
        if let Some(mudanca) = self.aviso_pendente
            && self.ultimo_aviso.elapsed() >= INTERVALO_DO_REDESENHO
        {
            self.aviso_pendente = None;
            self.ultimo_aviso = Instant::now();
            (self.avisar)(mudanca);
        }
    }
}

/// O que interessa à troca de monitor num relatório.
fn teclas_do_gesto(entrada: &Entrada, perguntando: bool) -> Teclas {
    let ombros = entrada.botoes.l1() && entrada.botoes.r1();
    let direcional = entrada.direcional;
    let lado = match direcional {
        Direcional::Esquerda => Some(Lado::Esquerda),
        Direcional::Cima => Some(Lado::Cima),
        Direcional::Direita => Some(Lado::Direita),
        Direcional::Baixo => Some(Lado::Baixo),
        _ => None,
    };
    Teclas {
        ombros,
        lado: lado.filter(|_| ombros),
        diagonal: ombros && lado.is_none() && direcional != Direcional::Neutro,
        xis: perguntando && entrada.botoes.xis(),
        circulo: perguntando && entrada.botoes.circulo(),
        para_ficar: match lado.filter(|_| perguntando) {
            Some(Lado::Esquerda) => Some(true),
            Some(Lado::Direita) => Some(false),
            _ => None,
        },
    }
}

/// Luzes de jogador acesas com este tempo pela frente: cinco no começo dos 15
/// segundos, uma no fim, da esquerda para a direita.
fn luzes_da_contagem(falta: Duration) -> u8 {
    let acesas = falta.as_secs_f32() / SEGUNDOS_POR_LUZ;
    match acesas.ceil() {
        a if a <= 0.0 => 0,
        a if a <= 1.0 => 0b0_0001,
        a if a <= 2.0 => 0b0_0011,
        a if a <= 3.0 => 0b0_0111,
        a if a <= 4.0 => 0b0_1111,
        _ => 0b1_1111,
    }
}

/// O controle está calado há tempo demais para ainda estar ligado?
fn silencio_e_queda(ultimo_relatorio: Instant, agora: Instant) -> bool {
    agora.saturating_duration_since(ultimo_relatorio) >= SILENCIO_QUE_E_QUEDA
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Onde cada campo fica no relatório USB, contando o identificador.
    const ANALOGICO_ESQUERDO_X: usize = 1;
    const ANALOGICO_DIREITO_Y: usize = 4;
    const GATILHO_L2: usize = 5;
    const GATILHO_R2: usize = 6;
    const BOTOES: usize = 8;
    const GIROSCOPIO: usize = 16;
    const ACELEROMETRO_Y: usize = 24;
    const RELOGIO: usize = 28;
    const PRIMEIRO_TOQUE: usize = 33;
    const SEGUNDO_TOQUE: usize = 37;
    const BATERIA: usize = 53;

    /// Direcional neutro, sem botão nenhum.
    const NADA_APERTADO: u8 = 8;
    /// Direcional neutro com o quadrado apertado.
    const QUADRADO: u8 = 8 | 0x10;

    /// Relatório USB de um controle largado na mesa: analógicos no centro,
    /// nada apertado, nenhum dedo no touchpad, sensores quietos e o relógio
    /// dos sensores em `marca`.
    fn parado(marca: u32) -> [u8; demonstracao::TAMANHO] {
        let mut r = demonstracao::relatorio(0.0);
        r[ANALOGICO_ESQUERDO_X..=ANALOGICO_DIREITO_Y].fill(128);
        r[GATILHO_L2] = 0;
        r[GATILHO_R2] = 0;
        r[BOTOES..BOTOES + 3].copy_from_slice(&[NADA_APERTADO, 0, 0]);
        r[GIROSCOPIO..GIROSCOPIO + 12].fill(0);
        r[ACELEROMETRO_Y..ACELEROMETRO_Y + 2].copy_from_slice(&8192_i16.to_le_bytes());
        r[RELOGIO..RELOGIO + 4].copy_from_slice(&marca.to_le_bytes());
        r[PRIMEIRO_TOQUE] |= 0x80;
        r[SEGUNDO_TOQUE] |= 0x80;
        r
    }

    /// O relatório parado com um byte trocado.
    fn com(marca: u32, indice: usize, valor: u8) -> [u8; demonstracao::TAMANHO] {
        let mut r = parado(marca);
        r[indice] = valor;
        r
    }

    fn ler(relatorio: &[u8]) -> Entrada {
        entrada::interpretar(relatorio).expect("relatório válido")
    }

    /// Um serviço sem thread e sem controle, e os avisos que ele deu.
    fn trabalho() -> (Trabalho, Arc<Mutex<Vec<Mudanca>>>) {
        let avisos = Arc::new(Mutex::new(Vec::new()));
        let anotar = Arc::clone(&avisos);
        let mut trabalho = Trabalho::novo(
            Desejado::PADRAO,
            Arc::new(Mutex::new(Estado::default())),
            Box::new(move |mudanca| anotar.lock().expect("avisos").push(mudanca)),
            Box::new(|_| {}),
        );
        trabalho.mouse_permitido = false;
        (trabalho, avisos)
    }

    /// O controle imaginário aperta ✕ e ○ sozinho, e ninguém pediu.
    #[test]
    fn na_demonstracao_o_controle_nao_responde_a_troca_de_monitor() {
        let (mut trabalho, _) = trabalho();
        let respostas = Arc::new(Mutex::new(Vec::new()));
        let anotar = Arc::clone(&respostas);
        trabalho.avisar_o_gesto =
            Box::new(move |teclas| anotar.lock().expect("teclas").push(teclas));
        // Falta pouco para a vez do ○, e a pergunta está aberta.
        trabalho.inicio = Instant::now()
            .checked_sub(Duration::from_millis(450))
            .expect("relógio do computador");
        trabalho.contagem = Some(Instant::now() + Duration::from_secs(15));
        let estado = Arc::clone(&trabalho.estado);
        let (comandos, recebidos) = mpsc::channel();
        let linha = thread::spawn(move || trabalho.demonstrar(&recebidos));
        let prazo = Instant::now() + Duration::from_secs(5);
        let apertou = || {
            let estado = estado.lock().expect("estado");
            estado
                .entrada
                .as_ref()
                .is_some_and(|entrada| entrada.botoes.circulo())
        };
        while !apertou() {
            assert!(Instant::now() < prazo, "o ○ não veio");
            thread::sleep(Duration::from_millis(5));
        }
        drop(comandos);
        linha.join().expect("thread");
        assert_eq!(*respostas.lock().expect("teclas"), []);
    }

    fn dados(avisos: &Mutex<Vec<Mudanca>>) -> Vec<Mudanca> {
        avisos.lock().expect("avisos").clone()
    }

    /// Faz de conta que o último aviso saiu há tempo: o próximo sai na hora.
    fn liberar_o_aviso(trabalho: &mut Trabalho) {
        trabalho.ultimo_aviso = Instant::now()
            .checked_sub(INTERVALO_DO_REDESENHO)
            .expect("relógio do computador");
    }

    /// Faz de conta que o último aviso acabou de sair: o próximo espera.
    fn segurar_o_aviso(trabalho: &mut Trabalho) {
        trabalho.ultimo_aviso = Instant::now() + Duration::from_secs(3600);
    }

    /// Faz de conta que ninguém mexe no controle há tempo.
    fn largar_o_controle(trabalho: &mut Trabalho) {
        trabalho.ultimo_uso = Instant::now()
            .checked_sub(CONTROLE_EM_USO)
            .expect("relógio do computador");
    }

    #[test]
    fn o_silencio_vira_queda_e_a_tela_volta_a_procurar() {
        let agora = Instant::now();
        assert!(!silencio_e_queda(agora, agora));
        assert!(!silencio_e_queda(
            agora,
            agora + Duration::from_millis(2_999)
        ));
        assert!(silencio_e_queda(agora, agora + SILENCIO_QUE_E_QUEDA));

        let (mut trabalho, avisos) = trabalho();
        for _ in 0..3 {
            trabalho.publicar(|estado| {
                estado.conexao = Conexao::Conectado(Aparelho {
                    nome: "DualSense",
                    transporte: Transporte::Bluetooth,
                    firmware: None,
                    calibrado: true,
                    imaginario: false,
                });
            });
            avisos.lock().expect("avisos").clear();
            trabalho.publicar_a_procura();
            assert_eq!(travar(&trabalho.estado).conexao, Conexao::Procurando);
            assert_eq!(dados(&avisos), [Mudanca::Situacao]);
        }
    }

    #[test]
    fn o_ruido_dos_sensores_nao_e_mudanca() {
        let antes = ler(&parado(0));
        let mut cru = parado(5_000);
        cru[GIROSCOPIO] = 7;
        cru[ACELEROMETRO_Y] = 9;
        let agora = ler(&cru);
        assert_ne!(antes, agora);
        assert!(!teclas_mudaram(&antes, &agora));
        assert!(!situacao_mudou(&antes, &agora));
    }

    #[test]
    fn o_analogico_que_treme_nao_conta_e_o_que_anda_conta() {
        let antes = ler(&parado(0));
        for indice in ANALOGICO_ESQUERDO_X..=ANALOGICO_DIREITO_Y {
            for vizinho in [127, 129] {
                assert!(
                    !teclas_mudaram(&antes, &ler(&com(0, indice, vizinho))),
                    "byte {indice} em {vizinho}"
                );
            }
            for longe in [128 - FOLGA_DO_ANALOGICO, 128 + FOLGA_DO_ANALOGICO] {
                assert!(
                    teclas_mudaram(&antes, &ler(&com(0, indice, longe))),
                    "byte {indice} em {longe}"
                );
            }
        }
    }

    #[test]
    fn tecla_direcional_gatilho_e_toque_contam() {
        let antes = ler(&parado(0));
        let trocas = [
            ("quadrado", BOTOES, QUADRADO),
            ("direcional para cima", BOTOES, 0),
            ("L2", GATILHO_L2, 1),
            ("R2", GATILHO_R2, 1),
            ("dedo no touchpad", PRIMEIRO_TOQUE, 0x05),
        ];
        for (nome, indice, valor) in trocas {
            let agora = ler(&com(0, indice, valor));
            assert!(teclas_mudaram(&antes, &agora), "{nome}");
            assert!(!situacao_mudou(&antes, &agora), "{nome}");
        }
    }

    #[test]
    fn a_bateria_e_situacao_e_nao_tecla() {
        let antes = ler(&parado(0));
        let agora = ler(&com(0, BATERIA, 0x05));
        assert_ne!(antes.bateria, agora.bateria);
        assert!(situacao_mudou(&antes, &agora));
        assert!(!teclas_mudaram(&antes, &agora));
    }

    #[test]
    fn com_o_controle_parado_so_o_primeiro_relatorio_avisa() {
        let (mut trabalho, avisos) = trabalho();
        liberar_o_aviso(&mut trabalho);
        trabalho.receber(ler(&parado(0)));
        assert_eq!(dados(&avisos), [Mudanca::Situacao]);

        let mut ultimo = parado(0);
        for n in 1..=200_u32 {
            liberar_o_aviso(&mut trabalho);
            ultimo = parado(n * 5_000);
            // Os sensores chiam e um analógico treme entre dois vizinhos.
            ultimo[GIROSCOPIO] = (n % 5) as u8;
            ultimo[ANALOGICO_ESQUERDO_X] = 128 + (n % 2) as u8;
            trabalho.receber(ler(&ultimo));
        }
        trabalho.avisar_o_pendente();
        assert_eq!(dados(&avisos), [Mudanca::Situacao]);
        // Mesmo sem aviso, o estado fica em dia para quem for olhar.
        assert_eq!(travar(&trabalho.estado).entrada, Some(ler(&ultimo)));
    }

    #[test]
    fn parado_le_em_lotes_e_uma_tecla_volta_a_ler_na_hora() {
        let (mut trabalho, avisos) = trabalho();
        liberar_o_aviso(&mut trabalho);
        trabalho.receber(ler(&parado(0)));
        // Recém-ligado ainda conta como em uso.
        assert!(!trabalho.pode_ler_em_lotes());

        largar_o_controle(&mut trabalho);
        assert!(trabalho.pode_ler_em_lotes());
        trabalho.receber(ler(&parado(5_000)));
        assert!(trabalho.pode_ler_em_lotes());

        liberar_o_aviso(&mut trabalho);
        trabalho.receber(ler(&com(10_000, BOTOES, QUADRADO)));
        assert!(!trabalho.pode_ler_em_lotes());
        assert_eq!(dados(&avisos), [Mudanca::Situacao, Mudanca::Teclas]);
    }

    #[test]
    fn pegar_o_controle_volta_a_ler_na_hora_sem_avisar() {
        let (mut trabalho, avisos) = trabalho();
        liberar_o_aviso(&mut trabalho);
        trabalho.receber(ler(&parado(0)));
        largar_o_controle(&mut trabalho);
        assert!(trabalho.pode_ler_em_lotes());

        // Um giro forte, de quem pegou o controle na mão.
        let mut cru = parado(5_000);
        cru[GIROSCOPIO..GIROSCOPIO + 2].copy_from_slice(&4_000_i16.to_le_bytes());
        let leitura = ler(&cru);
        assert!(Leitura::de(leitura.giroscopio, leitura.acelerometro, None).em_movimento());
        liberar_o_aviso(&mut trabalho);
        trabalho.receber(leitura);
        assert!(!trabalho.pode_ler_em_lotes());
        assert_eq!(dados(&avisos), [Mudanca::Situacao]);
    }

    #[test]
    fn quem_precisa_de_cada_relatorio_na_hora_nao_le_em_lotes() {
        let (mut trabalho, _) = trabalho();
        largar_o_controle(&mut trabalho);
        assert!(trabalho.pode_ler_em_lotes());

        trabalho.desejado.medidor_de_voz = true;
        assert!(!trabalho.pode_ler_em_lotes());
        trabalho.desejado.medidor_de_voz = false;

        trabalho.fim_da_vibracao = Some(Instant::now());
        assert!(!trabalho.pode_ler_em_lotes());
        trabalho.fim_da_vibracao = None;

        trabalho.quadros_para_desligar_o_microfone = 1;
        assert!(!trabalho.pode_ler_em_lotes());
        trabalho.quadros_para_desligar_o_microfone = 0;

        assert!(trabalho.pode_ler_em_lotes());
    }

    #[test]
    fn o_aviso_que_espera_nao_se_perde_e_fica_com_o_mais_importante() {
        let (mut trabalho, avisos) = trabalho();
        segurar_o_aviso(&mut trabalho);
        trabalho.receber(ler(&parado(0)));
        assert!(dados(&avisos).is_empty());
        liberar_o_aviso(&mut trabalho);
        trabalho.avisar_o_pendente();
        assert_eq!(dados(&avisos), [Mudanca::Situacao]);

        // Uma tecla e depois a bateria, antes de o intervalo passar: sai um
        // aviso só, o da situação.
        segurar_o_aviso(&mut trabalho);
        trabalho.receber(ler(&com(5_000, BOTOES, QUADRADO)));
        assert_eq!(trabalho.aviso_pendente, Some(Mudanca::Teclas));
        let mut cru = com(10_000, BOTOES, QUADRADO);
        cru[BATERIA] = 0x05;
        trabalho.receber(ler(&cru));
        assert_eq!(dados(&avisos), [Mudanca::Situacao]);
        liberar_o_aviso(&mut trabalho);
        trabalho.avisar_o_pendente();
        assert_eq!(dados(&avisos), [Mudanca::Situacao, Mudanca::Situacao]);

        // Sem nada pendente, nada sai.
        liberar_o_aviso(&mut trabalho);
        trabalho.avisar_o_pendente();
        assert_eq!(dados(&avisos).len(), 2);
    }

    #[test]
    fn o_instante_anda_pelo_relogio_dos_sensores() {
        let (mut trabalho, _) = trabalho();
        let primeiro = trabalho.instante_do_relatorio(1_000);
        // 3000 terços de microssegundo são 1 ms, mesmo com os dois relatórios
        // lidos no mesmo instante do computador.
        assert_eq!(trabalho.instante_do_relatorio(4_000), primeiro + 1_000);
        assert_eq!(trabalho.instante_do_relatorio(7_000), primeiro + 2_000);
    }

    #[test]
    fn o_relogio_dos_sensores_da_a_volta_sem_salto() {
        let (mut trabalho, _) = trabalho();
        let antes = trabalho.instante_do_relatorio(u32::MAX - 1_499);
        assert_eq!(trabalho.instante_do_relatorio(1_500), antes + 1_000);
    }

    #[test]
    fn relogio_parado_ou_com_salto_nao_faz_o_instante_voltar_nem_disparar() {
        let (mut trabalho, _) = trabalho();
        let primeiro = trabalho.instante_do_relatorio(10);
        let parado = trabalho.instante_do_relatorio(10);
        assert!(parado >= primeiro);
        // Um salto de cinco segundos no relógio do controle não vira cinco
        // segundos de mouse ou de inclinação.
        let salto = trabalho.instante_do_relatorio(10 + 15_000_000);
        assert!(salto >= parado);
        assert!(salto - parado < 5_000_000);
        // O relógio que recomeça do zero também não faz o instante voltar.
        let recomeco = trabalho.instante_do_relatorio(5);
        assert!(recomeco >= salto);
    }

    #[test]
    fn o_gesto_so_ouve_o_direcional_com_os_ombros_presos() {
        // Primeiro byte: direcional e teclas de face. Segundo: L1 e R1.
        let relatorio = |direcional: u8, face: u8, ombros: u8| {
            let mut dados = com(0, BOTOES, direcional | face);
            dados[BOTOES + 1] = ombros;
            ler(&dados)
        };
        let parado = Teclas::default();
        assert_eq!(teclas_do_gesto(&relatorio(2, 0x20, 0), false), parado);
        assert_eq!(teclas_do_gesto(&relatorio(2, 0, 1), false), parado);
        let preso = teclas_do_gesto(&relatorio(2, 0x20, 3), false);
        assert_eq!((preso.ombros, preso.lado), (true, Some(Lado::Direita)));
        assert!(!preso.xis, "sem pergunta, o ✕ é do jogo");
        let diagonal = teclas_do_gesto(&relatorio(1, 0, 3), false);
        assert_eq!((diagonal.lado, diagonal.diagonal), (None, true));
        // Com a pergunta aberta, o ✕ (0x20) e o ○ (0x40) são a resposta.
        let resposta = teclas_do_gesto(&relatorio(8, 0x20, 0), true);
        assert!(resposta.xis && !resposta.circulo);
        assert!(teclas_do_gesto(&relatorio(8, 0x40, 0), true).circulo);
        // E o direcional escolhe entre ficar (esquerda, 6) e voltar (2).
        let para = |direcional, ombros, perguntando| {
            teclas_do_gesto(&relatorio(direcional, 0, ombros), perguntando).para_ficar
        };
        assert_eq!(para(6, 0, true), Some(true));
        assert_eq!(para(2, 0, true), Some(false));
        assert_eq!(para(0, 0, true), None, "para cima não há botão");

        assert_eq!(para(6, 0, false), None, "sem pergunta, é do jogo");
    }

    #[test]
    fn o_que_ja_vinha_apertado_nao_responde_a_pergunta() {
        let (mut trabalho, _) = trabalho();
        let relatorio = |tecla: u8| ler(&com(0, BOTOES, tecla));
        let xis_e_direita = relatorio(0x20 | 2);
        trabalho.acompanhar_o_gesto(Some(&xis_e_direita));
        trabalho.atender(Comando::Contagem(Some(Instant::now())), None);
        trabalho.acompanhar_o_gesto(Some(&xis_e_direita));
        trabalho.acompanhar_o_gesto(Some(&xis_e_direita));
        assert_eq!(trabalho.teclas_do_gesto, Teclas::default());
        // Solto e apertado de novo, vale.
        trabalho.acompanhar_o_gesto(Some(&relatorio(8)));
        trabalho.acompanhar_o_gesto(Some(&xis_e_direita));
        assert!(trabalho.teclas_do_gesto.xis);
        assert_eq!(trabalho.teclas_do_gesto.para_ficar, Some(false));
    }

    #[test]
    fn soltar_l1_e_r1_antes_do_direcional_nao_tira_o_foco_do_lugar() {
        let (mut trabalho, _) = trabalho();
        let relatorio = |tecla: u8, ombros: u8| {
            let mut dados = com(0, BOTOES, tecla);
            dados[BOTOES + 1] = ombros;
            ler(&dados)
        };
        trabalho.acompanhar_o_gesto(Some(&relatorio(6, 3)));
        trabalho.atender(Comando::Contagem(Some(Instant::now())), None);
        for ombros in [3, 1, 0] {
            trabalho.acompanhar_o_gesto(Some(&relatorio(6, ombros)));
            assert_eq!(trabalho.teclas_do_gesto.para_ficar, None, "{ombros}");
        }
        // O gesto refeito com a pergunta aberta também não o leva.
        for (tecla, ombros) in [(8, 0), (8, 3), (6, 3), (6, 0)] {
            trabalho.acompanhar_o_gesto(Some(&relatorio(tecla, ombros)));
            assert_eq!(
                trabalho.teclas_do_gesto.para_ficar, None,
                "{tecla} {ombros}"
            );
        }
        // Solto e apertado sozinho, leva.
        trabalho.acompanhar_o_gesto(Some(&relatorio(8, 0)));
        trabalho.acompanhar_o_gesto(Some(&relatorio(6, 0)));
        assert_eq!(trabalho.teclas_do_gesto.para_ficar, Some(true));
    }

    #[test]
    fn o_gesto_avisa_na_hora_e_so_quando_muda() {
        let (mut trabalho, _) = trabalho();
        let ouvidos = Arc::new(Mutex::new(Vec::new()));
        let anotar = Arc::clone(&ouvidos);
        trabalho.avisar_o_gesto = Box::new(move |teclas| {
            anotar
                .lock()
                .expect("gesto")
                .push((teclas.ombros, teclas.lado));
        });
        let mut segurando = com(0, BOTOES, 6);
        segurando[BOTOES + 1] = 3;
        for relatorio in [parado(0), com(0, BOTOES, 0x28), segurando, segurando] {
            trabalho.receber(ler(&relatorio));
        }
        assert_eq!(
            *ouvidos.lock().expect("gesto"),
            [(true, Some(Lado::Esquerda))]
        );
        // O controle caiu com o gesto no meio.
        trabalho.acompanhar_o_gesto(None);
        assert_eq!(ouvidos.lock().expect("gesto").last(), Some(&(false, None)));
    }

    #[test]
    fn as_luzes_contam_os_quinze_segundos_de_cinco_a_nenhuma() {
        let acesas =
            |segundos: f32| luzes_da_contagem(Duration::from_secs_f32(segundos)).count_ones();
        assert_eq!(acesas(15.0), 5);
        assert_eq!(acesas(12.1), 5);
        assert_eq!(acesas(11.9), 4);
        assert_eq!(acesas(3.1), 2);
        assert_eq!(acesas(0.1), 1);
        assert_eq!(acesas(0.0), 0);
    }

    #[test]
    fn com_a_contagem_ou_os_pulsos_nao_le_em_lotes() {
        let (mut trabalho, _) = trabalho();
        largar_o_controle(&mut trabalho);
        assert!(trabalho.pode_ler_em_lotes());
        trabalho.atender(Comando::Contagem(Some(Instant::now())), None);
        assert!(!trabalho.pode_ler_em_lotes());
        trabalho.atender(Comando::Contagem(None), None);
        assert!(trabalho.pode_ler_em_lotes());
        trabalho.atender(Comando::Pulsos(2), None);
        assert!(!trabalho.pode_ler_em_lotes());
    }
}
