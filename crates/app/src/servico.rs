//! Serviço do controle: uma thread que acha o DualSense, mantém a conexão,
//! lê o estado, aplica os pedidos da interface, anima a barra de luz e faz o
//! touchpad virar mouse.
//!
//! A interface nunca fala com o aparelho. Ela lê o [`Estado`] mais recente e
//! manda [`Comando`]s. O serviço guarda o que foi pedido em [`Desejado`] e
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
use ds_nucleo::entrada::{self, Entrada};
use ds_nucleo::gatilho::EfeitoGatilho;
use ds_nucleo::microfone::BYTES_DO_PACOTE;
use ds_nucleo::saida::{Cor, ModoDeVibracao, Saida, SaidaDeAudio, TAMANHO_COMUM};
use ds_nucleo::som::{Destino, NANOSSEGUNDOS_POR_QUADRO};
use ds_nucleo::toque::{Ajustes, Mouse};

use crate::controle_virtual::{
    Painel as PainelVirtual, ParaJogos, Situacao as SituacaoDoVirtual, Virtual, espelho_do_controle,
};
use crate::demonstracao;
use crate::luz::{EfeitoDeLuz, Luz};
use crate::ponteiro::Ponteiro;
use crate::sensores::{Inclinacao, Leitura, Movimento};
use crate::som_do_pc::{self, Escuta, Parada, Transmissao};

/// Intervalo entre procuras quando não há controle.
const INTERVALO_DA_PROCURA: Duration = Duration::from_secs(1);
/// Pausa depois que o controle some, antes de procurar de novo: evita abrir
/// e fechar sem parar um controle que abre mas não aceita escrita.
const PAUSA_DEPOIS_DA_QUEDA: Duration = Duration::from_millis(300);
/// Quanto cada leitura espera por um relatório.
const ESPERA_DA_LEITURA_MS: i32 = 4;
/// Intervalo entre relatórios do controle imaginário (250 por segundo).
const INTERVALO_DA_DEMONSTRACAO: Duration = Duration::from_millis(4);
/// Menor intervalo entre dois pedidos de redesenho à interface.
const INTERVALO_DO_REDESENHO: Duration = Duration::from_millis(33);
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
/// Quadros de som mandados por volta do laço, no máximo.
const QUADROS_DE_SOM_POR_VOLTA: usize = 4;
/// Quadros sem o bit do microfone mandados ao desligar o medidor.
const QUADROS_PARA_DESLIGAR_O_MICROFONE: u32 = 6;
/// Quanto o medidor de voz cai a cada pacote de 10 ms sem voz mais alta.
const QUEDA_DO_MEDIDOR: f32 = 0.9;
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

/// Retrato do serviço, para a interface mostrar.
#[derive(Debug, Clone)]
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
    /// Para o serviço: solta o mouse e deixa os gatilhos livres.
    Encerrar,
}

/// O serviço em execução. Ao ser descartado, encerra a thread.
pub struct Servico {
    comandos: Sender<Comando>,
    estado: Arc<Mutex<Estado>>,
    linha: Option<JoinHandle<()>>,
}

impl Servico {
    /// Começa o serviço. `avisar` é chamado (no máximo umas 30 vezes por
    /// segundo) quando o estado muda, para a interface se redesenhar. Com
    /// `demonstracao`, usa o controle imaginário em vez do HID.
    ///
    /// # Errors
    ///
    /// O sistema não deixou criar a thread.
    pub fn iniciar(
        desejado: Desejado,
        demonstracao: bool,
        avisar: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        let (comandos, recebidos) = mpsc::channel();
        let estado = Arc::new(Mutex::new(Estado::default()));
        let compartilhado = Arc::clone(&estado);
        let linha = thread::Builder::new()
            .name("servico-do-controle".to_owned())
            .spawn(move || {
                let trabalho = Trabalho::novo(desejado, compartilhado, Box::new(avisar));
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

    /// Cópia do estado mais recente.
    pub fn estado(&self) -> Estado {
        travar(&self.estado).clone()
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

/// Estado interno da thread do serviço.
struct Trabalho {
    estado: Arc<Mutex<Estado>>,
    avisar: Box<dyn Fn() + Send>,
    ultimo_aviso: Instant,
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
    /// Quando chegou a leitura anterior.
    ultima_leitura: Option<Instant>,
    /// O botão de mudo estava apertado na leitura anterior.
    mudo_apertado: bool,
    /// O som do PC indo para o controle, enquanto a chave está ligada.
    som: Option<Transmissao>,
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
    /// Última vibração que um jogo pediu ao Xbox virtual.
    vibracao_do_jogo: (u8, u8),
}

impl Trabalho {
    fn novo(desejado: Desejado, estado: Arc<Mutex<Estado>>, avisar: Box<dyn Fn() + Send>) -> Self {
        let agora = Instant::now();
        Self {
            estado,
            avisar,
            ultimo_aviso: agora,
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
            ultima_leitura: None,
            mudo_apertado: false,
            som: None,
            proxima_abertura_do_som: agora,
            quadros_para_desligar_o_microfone: 0,
            escuta: None,
            nivel_da_voz: 0.0,
            ultima_voz: None,
            controle_virtual: None,
            falha_do_virtual: None,
            vibracao_do_jogo: (0, 0),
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
            self.publicar(|estado| {
                estado.conexao = Conexao::Procurando;
                estado.entrada = None;
                estado.movimento = None;
                estado.relatorios_por_segundo = 0;
            });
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
                    // Sem o controle, a captura do som não fica aberta.
                    self.parar_o_som();
                    self.desligar_o_medidor_pela_queda();
                    if let Seguir::Parar = seguir {
                        return;
                    }
                    PAUSA_DEPOIS_DA_QUEDA
                }
                Some(Err(e)) => {
                    self.publicar(|estado| estado.ultimo_erro = Some(e.to_string()));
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
                                estado.ultimo_erro = Some(format!("demonstração: {e:?}"));
                            });
                        }
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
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
        self.inicio_da_janela = Instant::now();
        self.relatorios_na_janela = 0;
        loop {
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
            self.animar_luz(&mut controle);
            self.cuidar_do_som(&mut controle);
            self.cuidar_do_virtual(&mut controle);
            match controle.ler(ESPERA_DA_LEITURA_MS) {
                Ok(Some(Lido::Voz(pacote))) => self.ouvir(&pacote),
                Ok(Some(Lido::Estado(entrada))) => {
                    // A calibração pode chegar depois, numa nova tentativa.
                    self.calibracao = controle.calibracao().copied();
                    if self.trocar_o_mudo_se_apertou(entrada.botoes.mudo()) {
                        let mudo = self.desejado.microfone_no_mudo;
                        let saida = Saida::nova()
                            .com_led_do_mudo(mudo)
                            .com_microfone_no_mudo(mudo);
                        self.enviar(&mut controle, &saida);
                    }
                    self.publicar_no_virtual(&entrada, controle.ultimo_estado());
                    self.receber(entrada);
                }
                Ok(None) => self.contar_taxa(),
                Err(e) => {
                    self.soltar_mouse();
                    self.publicar(|estado| estado.ultimo_erro = Some(e.to_string()));
                    return Seguir::Continuar;
                }
            }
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
        if self.controle_virtual.is_none() && self.falha_do_virtual != Some(pedido) {
            if controle.transporte() != Transporte::Bluetooth {
                self.falhar_o_virtual(pedido, "por enquanto, só com o controle pelo Bluetooth");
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

    /// Mantém o fluxo de som ao controle: abre quando o som do PC ou o
    /// medidor de voz pede, manda os quadros que já estão na hora e fecha
    /// quando ninguém mais pede.
    fn cuidar_do_som(&mut self, controle: &mut Controle) {
        let pedido = self.desejado.som_do_pc;
        let microfone = self.desejado.medidor_de_voz;
        let continuo = microfone || self.quadros_para_desligar_o_microfone > 0;
        if controle.transporte() != Transporte::Bluetooth || !(pedido.ligado || continuo) {
            self.parar_o_som();
            return;
        }
        // A chave do som do PC mudou: abre de novo, com ou sem captura.
        if self
            .som
            .as_ref()
            .is_some_and(|som| som.captando() != pedido.ligado)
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
        for _ in 0..QUADROS_DE_SOM_POR_VOLTA {
            let Some(som) = self.som.as_mut() else {
                break;
            };
            let enviado = match som.proximo_quadro(Instant::now(), pedido.volume, continuo) {
                Ok(Some((contador, quadro))) => controle
                    .enviar_som(contador, Destino::AltoFalante, &quadro, microfone)
                    .map_err(|e| Parada::Falha(e.to_string())),
                Ok(None) => break,
                Err(parada) => Err(parada),
            };
            match enviado {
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
            Some(som) if som.tocando() => SituacaoDoSom::Tocando,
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
        travar(&self.estado).voz = Some(nivel);
        self.avisar_com_limite();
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
    fn abrir_o_som(
        controle: &mut Controle,
        agora: Instant,
        captar: bool,
    ) -> Result<Transmissao, String> {
        let som = Transmissao::abrir(agora, captar)?;
        let saida = Saida::nova()
            .com_saida_de_audio(SaidaDeAudio::AltoFalante)
            .com_volume_do_alto_falante(VOLUME_DO_ALTO_FALANTE_NO_SOM)
            .com_pre_ganho_do_alto_falante(PRE_GANHO_NO_SOM);
        controle.enviar(&saida).map_err(|e| e.to_string())?;
        Ok(som)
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
                    if let Ok((contador, quadro)) = som.silencio() {
                        let _ = controle.enviar_som(contador, Destino::AltoFalante, &quadro, false);
                    }
                    thread::sleep(Duration::from_nanos(NANOSSEGUNDOS_POR_QUADRO));
                }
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
        if self.mouse_ligado && self.mouse_permitido {
            let instante = u64::try_from(self.inicio.elapsed().as_micros()).unwrap_or(u64::MAX);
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
        let agora = Instant::now();
        let passo = self
            .ultima_leitura
            .map_or(f32::INFINITY, |antes| (agora - antes).as_secs_f32());
        self.ultima_leitura = Some(agora);
        self.inclinacao.atualizar(&leitura, passo);
        let movimento = self.inclinacao.movimento(&leitura);
        let mut estado = travar(&self.estado);
        estado.entrada = Some(entrada);
        estado.movimento = Some(movimento);
        drop(estado);
        self.contar_taxa();
        self.avisar_com_limite();
    }

    /// Controle novo: a inclinação recomeça, com a calibração dele.
    fn recomecar_os_sensores(&mut self, calibracao: Option<Calibracao>) {
        self.calibracao = calibracao;
        self.inclinacao = Inclinacao::default();
        self.ultima_leitura = None;
    }

    fn contar_taxa(&mut self) {
        if self.inicio_da_janela.elapsed() >= JANELA_DA_TAXA {
            let taxa = self.relatorios_na_janela;
            self.relatorios_na_janela = 0;
            self.inicio_da_janela = Instant::now();
            self.publicar(|estado| estado.relatorios_por_segundo = taxa);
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

    /// Muda o estado e avisa a interface na hora.
    fn publicar(&mut self, mudar: impl FnOnce(&mut Estado)) {
        mudar(&mut travar(&self.estado));
        self.ultimo_aviso = Instant::now();
        (self.avisar)();
    }

    /// Avisa a interface, mas no máximo umas 30 vezes por segundo: os
    /// relatórios chegam centenas de vezes por segundo.
    fn avisar_com_limite(&mut self) {
        if self.ultimo_aviso.elapsed() >= INTERVALO_DO_REDESENHO {
            self.ultimo_aviso = Instant::now();
            (self.avisar)();
        }
    }
}
