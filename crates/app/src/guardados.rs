//! Ajustes que valem entre aberturas (issue 26): tema, luz, LEDs, mudo do
//! microfone, gatilhos, áudio, som do PC no controle e touchpad.
//!
//! Ficam no arquivo `config.ini`, na pasta de configuração do aplicativo (a
//! mesma do [`crate::inicio`]), no formato INI: seções entre colchetes e uma
//! linha `chave = valor` por ajuste, sem biblioteca de formato. As seções, as
//! chaves e os valores são em inglês e não mudam com o idioma da tela. Ao
//! ler, chave desconhecida ou valor inválido é ignorado e vale o padrão
//! daquele ajuste; assim um arquivo de uma versão mais nova ou mais velha
//! nunca impede a abertura.
//!
//! Até a issue 62 o arquivo era o `ajustes.txt`, sem seções e com as chaves
//! em português. Quem tem um desses não perde nada: sem `config.ini`, o
//! aplicativo lê o `ajustes.txt` e grava o `config.ini` com o que achou.
//! Depois de reler o `config.ini` e ver que ele guarda os mesmos ajustes, o
//! arquivo antigo é apagado (dono, 21/12/2026). A leitura entende os dois
//! formatos, chave a chave.
//!
//! Quem lê e grava o arquivo é o residente ([`crate::residente`]), e só ele.
//! A interface recebe os ajustes pelo canal ([`crate::canal`]), no mesmo
//! texto do arquivo, e manda de volta o que a pessoa muda.
//!
//! O controle não guarda nada disso: a cada conexão o serviço manda de novo
//! tudo o que foi pedido.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::str::FromStr;

use ds_nucleo::saida::{Cor, SaidaDeAudio};
use ds_nucleo::toque::{Ajustes, SENSIBILIDADE_MAXIMA, SENSIBILIDADE_MINIMA};

use crate::controle_virtual::ParaJogos;
use crate::gatilhos::{EscolhaDeGatilho, TipoDeEfeito};
use crate::idioma::{Idioma, com, t};
use crate::luz::{EfeitoDeLuz, Luz};
use crate::servico::{Audio, Desejado, SomDoPc};
use crate::som_do_pc::VOLUME_MAXIMO;
use crate::tema::Tema;

/// Nome do arquivo na pasta de configuração.
pub const ARQUIVO: &str = "config.ini";
/// Nome do arquivo até a issue 62. Só é lido, e só quando o novo não existe.
const ARQUIVO_ANTIGO: &str = "ajustes.txt";

/// Áudio mostrado enquanto o aplicativo ainda não mexeu no do controle.
pub const AUDIO_PADRAO: Audio = Audio {
    saida: SaidaDeAudio::Fone,
    volume_do_alto_falante: 160,
    volume_do_fone: 64,
};

/// Os nomes de um valor no arquivo: o de agora, que é o que se grava, e o do
/// `ajustes.txt`, que só se lê.
type Nomes<T> = (T, &'static str, &'static str);

/// O idioma automático no arquivo: o aplicativo segue o do sistema. Os
/// outros valores são os códigos de [`Idioma::codigo`].
const IDIOMA_AUTOMATICO: &str = "auto";

/// Nome de cada tema no arquivo. Não muda com o nome da tela.
const TEMAS: [Nomes<Tema>; 8] = [
    (Tema::Sistema, "system", "sistema"),
    (Tema::Claro, "light", "claro"),
    (Tema::Escuro, "dark", "escuro"),
    (Tema::Ps5, "ps5", "ps5"),
    (Tema::Xbox, "xbox", "xbox"),
    (Tema::Gta6, "gta6", "gta6"),
    (Tema::Gta6Claro, "gta6-light", "gta6-claro"),
    (Tema::Nintendo, "nintendo", "nintendo"),
];
const EFEITOS_DE_LUZ: [Nomes<EfeitoDeLuz>; 4] = [
    (EfeitoDeLuz::Fixa, "solid", "fixa"),
    (EfeitoDeLuz::Respirar, "breathe", "respirar"),
    (EfeitoDeLuz::ArcoIris, "rainbow", "arco-iris"),
    (EfeitoDeLuz::Bateria, "battery", "bateria"),
];
const EFEITOS_DE_GATILHO: [Nomes<TipoDeEfeito>; 4] = [
    (TipoDeEfeito::Livre, "free", "livre"),
    (TipoDeEfeito::Resistencia, "resistance", "resistencia"),
    (TipoDeEfeito::Arma, "weapon", "arma"),
    (TipoDeEfeito::Vibracao, "vibration", "vibracao"),
];
const SAIDAS_DE_AUDIO: [Nomes<SaidaDeAudio>; 4] = [
    (SaidaDeAudio::Fone, "headphones", "fone"),
    (SaidaDeAudio::FoneMono, "headphones-mono", "fone-mono"),
    (
        SaidaDeAudio::FoneEAltoFalante,
        "headphones-and-speaker",
        "fone-e-alto-falante",
    ),
    (SaidaDeAudio::AltoFalante, "speaker", "alto-falante"),
];
/// A seção de cada gatilho, na ordem de [`Guardados::gatilhos`]. No
/// `ajustes.txt` era o prefixo das chaves.
const GATILHOS: [&str; 2] = ["l2", "r2"];

/// Tudo o que fica guardado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guardados {
    /// Idioma escolhido. `None`: automático, o do sistema.
    pub idioma: Option<Idioma>,
    /// Tema da interface.
    pub tema: Tema,
    /// Barra de luz.
    pub luz: Luz,
    /// LEDs de jogador, bits 0 a 4.
    pub leds_de_jogador: u8,
    /// Microfone do controle no mudo, com a luz do botão acesa.
    pub microfone_no_mudo: bool,
    /// Escolha de L2 e de R2, como na aba Gatilhos.
    pub gatilhos: [EscolhaDeGatilho; 2],
    /// Áudio, se a pessoa mexeu nele. `None`: o controle fica com o dele.
    pub audio: Option<Audio>,
    /// Som do PC no alto-falante do controle, pelo Bluetooth.
    pub som_do_pc: SomDoPc,
    /// Controle virtual que os jogos veem.
    pub para_jogos: ParaJogos,
    /// Touchpad como mouse.
    pub mouse_ligado: bool,
    /// Sensibilidade, rolagem e cliques do mouse.
    pub ajustes_do_mouse: Ajustes,
}

impl Default for Guardados {
    fn default() -> Self {
        let padrao = Desejado::PADRAO;
        Self {
            idioma: None,
            tema: Tema::Sistema,
            luz: padrao.luz,
            leds_de_jogador: padrao.leds_de_jogador,
            microfone_no_mudo: padrao.microfone_no_mudo,
            gatilhos: [EscolhaDeGatilho::default(); 2],
            audio: padrao.audio,
            som_do_pc: padrao.som_do_pc,
            para_jogos: padrao.para_jogos,
            mouse_ligado: false,
            ajustes_do_mouse: Ajustes::PADRAO,
        }
    }
}

impl Guardados {
    /// O que o controle deve refletir com estes ajustes.
    pub fn desejado(&self) -> Desejado {
        Desejado {
            luz: self.luz,
            leds_de_jogador: self.leds_de_jogador,
            microfone_no_mudo: self.microfone_no_mudo,
            gatilho_esquerdo: self.gatilhos[0].efeito(),
            gatilho_direito: self.gatilhos[1].efeito(),
            audio: self.audio,
            som_do_pc: self.som_do_pc,
            para_jogos: self.para_jogos,
            // O medidor liga o microfone e pode derrubar o controle com a
            // Steam aberta: começa sempre desligado.
            medidor_de_voz: false,
        }
    }

    /// Lê o arquivo. Sem arquivo (primeira abertura), vale o padrão.
    ///
    /// # Errors
    ///
    /// Não se achou a pasta de configuração, ou o sistema não deixou ler.
    pub fn ler() -> Result<Self, String> {
        let pasta = crate::inicio::pasta_de_configuracao()?;
        ler_de(&pasta)
    }

    /// Grava o arquivo inteiro, de uma vez: primeiro num arquivo ao lado,
    /// depois troca um pelo outro, para nunca sobrar um arquivo pela metade.
    ///
    /// # Errors
    ///
    /// Não se achou a pasta de configuração, ou o sistema não deixou gravar.
    pub fn gravar(&self) -> Result<(), String> {
        let pasta = crate::inicio::pasta_de_configuracao()?;
        gravar_em(&pasta, self)
    }

    /// O arquivo em texto.
    pub fn para_texto(&self) -> String {
        // O arquivo é todo em inglês, seja qual for o idioma da tela.
        let t = Idioma::Ingles.textos();
        let mut linhas = vec![
            format!("; {}", t.arquivo_comentario_1),
            format!("; {}", t.arquivo_comentario_2),
            String::new(),
            "[app]".to_owned(),
            format!(
                "language = {}",
                self.idioma.map_or(IDIOMA_AUTOMATICO, Idioma::codigo)
            ),
            format!("theme = {}", nome(&TEMAS, self.tema)),
            String::new(),
            "[light]".to_owned(),
            format!(
                "color = {:02X}{:02X}{:02X}",
                self.luz.cor.vermelho, self.luz.cor.verde, self.luz.cor.azul
            ),
            format!("effect = {}", nome(&EFEITOS_DE_LUZ, self.luz.efeito)),
            format!("speed = {}", self.luz.velocidade),
            format!("brightness = {}", self.luz.brilho),
            format!("player_leds = {}", self.leds_de_jogador),
            String::new(),
            "[microphone]".to_owned(),
            format!("muted = {}", verdadeiro_ou_falso(self.microfone_no_mudo)),
        ];
        for (secao, escolha) in GATILHOS.iter().zip(&self.gatilhos) {
            linhas.extend([
                String::new(),
                format!("[{secao}]"),
                format!("type = {}", nome(&EFEITOS_DE_GATILHO, escolha.tipo)),
                format!("position = {}", escolha.posicao),
                format!("strength = {}", escolha.forca),
                format!("start = {}", escolha.inicio),
                format!("end = {}", escolha.fim),
                format!("amplitude = {}", escolha.amplitude),
                format!("frequency = {}", escolha.frequencia),
            ]);
        }
        let audio = self.audio.unwrap_or(AUDIO_PADRAO);
        let mouse = self.ajustes_do_mouse;
        linhas.extend([
            String::new(),
            "[audio]".to_owned(),
            format!("custom = {}", verdadeiro_ou_falso(self.audio.is_some())),
            format!("output = {}", nome(&SAIDAS_DE_AUDIO, audio.saida)),
            format!("speaker_volume = {}", audio.volume_do_alto_falante),
            format!("headphone_volume = {}", audio.volume_do_fone),
            String::new(),
            "[pc_sound]".to_owned(),
            format!("enabled = {}", verdadeiro_ou_falso(self.som_do_pc.ligado)),
            format!("volume = {}", self.som_do_pc.volume),
            String::new(),
            "[games]".to_owned(),
            format!("controller = {}", self.para_jogos.chave()),
            String::new(),
            "[mouse]".to_owned(),
            format!("enabled = {}", verdadeiro_ou_falso(self.mouse_ligado)),
            format!("sensitivity = {}", mouse.sensibilidade),
            format!("acceleration = {}", verdadeiro_ou_falso(mouse.aceleracao)),
            format!(
                "two_finger_scroll = {}",
                verdadeiro_ou_falso(mouse.rolagem_com_dois_dedos)
            ),
            format!(
                "invert_scroll = {}",
                verdadeiro_ou_falso(mouse.inverter_rolagem)
            ),
            format!(
                "tap_to_click = {}",
                verdadeiro_ou_falso(mouse.toque_para_clicar)
            ),
        ]);
        let mut texto = linhas.join("\n");
        texto.push('\n');
        texto
    }

    /// Lê o texto do arquivo, partindo do padrão. O que não se entende fica
    /// com o padrão, e o resto é posto na faixa aceita. Serve para o
    /// `config.ini` e para o `ajustes.txt` de antes.
    pub fn de_texto(texto: &str) -> Self {
        let mut guardados = Self::default();
        let mut audio = AUDIO_PADRAO;
        let mut com_audio = false;
        let mut secao = String::new();
        for linha in texto.lines() {
            let linha = linha.trim();
            if linha.is_empty() || linha.starts_with(';') || linha.starts_with('#') {
                continue;
            }
            if let Some(nome) = linha.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                secao = nome.trim().to_ascii_lowercase();
                continue;
            }
            let Some((chave, valor)) = linha.split_once('=') else {
                continue;
            };
            let (chave, valor) = (chave.trim().to_ascii_lowercase(), valor.trim());
            // Dentro de uma seção a chave leva o nome dela na frente. As do
            // `ajustes.txt`, sem seção, já vinham inteiras.
            let chave = if secao.is_empty() {
                chave
            } else {
                format!("{secao}.{chave}")
            };
            guardados.aplicar(&chave, valor, &mut audio, &mut com_audio);
        }
        guardados.audio = com_audio.then_some(audio);
        guardados.corrigir();
        guardados
    }

    /// Um par `chave = valor` lido do arquivo, com a seção na frente da
    /// chave. Em cada linha, primeiro a chave de agora e depois a do
    /// `ajustes.txt`.
    fn aplicar(&mut self, chave: &str, valor: &str, audio: &mut Audio, com_audio: &mut bool) {
        if let Some((prefixo, campo)) = chave.split_once('.')
            && let Some(indice) = GATILHOS.iter().position(|g| *g == prefixo)
        {
            self.aplicar_ao_gatilho(indice, campo, valor);
            return;
        }
        let mouse = &mut self.ajustes_do_mouse;
        match chave {
            "app.language" => {
                if valor.eq_ignore_ascii_case(IDIOMA_AUTOMATICO) {
                    self.idioma = None;
                } else {
                    trocar(&mut self.idioma, Idioma::do_codigo(valor).map(Some));
                }
            }
            "app.theme" | "tema" => trocar(&mut self.tema, valor_de(&TEMAS, valor)),
            "light.color" | "luz.cor" => trocar(&mut self.luz.cor, cor(valor)),
            "light.effect" | "luz.efeito" => {
                trocar(&mut self.luz.efeito, valor_de(&EFEITOS_DE_LUZ, valor));
            }
            "light.speed" | "luz.velocidade" => trocar(&mut self.luz.velocidade, numero(valor)),
            "light.brightness" | "luz.brilho" => trocar(&mut self.luz.brilho, numero(valor)),
            "light.player_leds" | "leds_de_jogador" => {
                trocar(&mut self.leds_de_jogador, numero(valor));
            }
            "microphone.muted" | "microfone_no_mudo" => {
                trocar(&mut self.microfone_no_mudo, booleano(valor));
            }
            "audio.custom" | "audio" => trocar(com_audio, booleano(valor)),
            "audio.output" | "audio.saida" => {
                trocar(&mut audio.saida, valor_de(&SAIDAS_DE_AUDIO, valor));
            }
            "audio.speaker_volume" | "audio.volume_do_alto_falante" => {
                trocar(&mut audio.volume_do_alto_falante, numero(valor));
            }
            "audio.headphone_volume" | "audio.volume_do_fone" => {
                trocar(&mut audio.volume_do_fone, numero(valor));
            }
            "pc_sound.enabled" | "som_do_pc" => {
                trocar(&mut self.som_do_pc.ligado, booleano(valor));
            }
            "pc_sound.volume" | "som_do_pc.volume" => {
                trocar(&mut self.som_do_pc.volume, numero(valor));
            }
            "games.controller" | "controle_para_jogos" => {
                trocar(&mut self.para_jogos, ParaJogos::da_chave(valor));
            }
            "mouse.enabled" | "mouse" => trocar(&mut self.mouse_ligado, booleano(valor)),
            "mouse.sensitivity" | "mouse.sensibilidade" => {
                trocar(&mut mouse.sensibilidade, numero(valor));
            }
            "mouse.acceleration" | "mouse.aceleracao" => {
                trocar(&mut mouse.aceleracao, booleano(valor));
            }
            "mouse.two_finger_scroll" | "mouse.rolagem_com_dois_dedos" => {
                trocar(&mut mouse.rolagem_com_dois_dedos, booleano(valor));
            }
            "mouse.invert_scroll" | "mouse.inverter_rolagem" => {
                trocar(&mut mouse.inverter_rolagem, booleano(valor));
            }
            "mouse.tap_to_click" | "mouse.toque_para_clicar" => {
                trocar(&mut mouse.toque_para_clicar, booleano(valor));
            }
            _ => {}
        }
    }

    fn aplicar_ao_gatilho(&mut self, indice: usize, campo: &str, valor: &str) {
        let Some(escolha) = self.gatilhos.get_mut(indice) else {
            return;
        };
        match campo {
            "type" | "tipo" => trocar(&mut escolha.tipo, valor_de(&EFEITOS_DE_GATILHO, valor)),
            "position" | "posicao" => trocar(&mut escolha.posicao, numero(valor)),
            "strength" | "forca" => trocar(&mut escolha.forca, numero(valor)),
            "start" | "inicio" => trocar(&mut escolha.inicio, numero(valor)),
            "end" | "fim" => trocar(&mut escolha.fim, numero(valor)),
            "amplitude" => trocar(&mut escolha.amplitude, numero(valor)),
            "frequency" | "frequencia" => trocar(&mut escolha.frequencia, numero(valor)),
            _ => {}
        }
    }

    /// Põe cada valor na faixa que a interface aceita.
    fn corrigir(&mut self) {
        self.luz.velocidade = self.luz.velocidade.clamp(1, 10);
        self.luz.brilho = self.luz.brilho.min(100);
        self.leds_de_jogador &= 0x1F;
        self.som_do_pc.volume = self.som_do_pc.volume.min(VOLUME_MAXIMO);
        for escolha in &mut self.gatilhos {
            escolha.corrigir();
        }
        self.ajustes_do_mouse.sensibilidade = self
            .ajustes_do_mouse
            .sensibilidade
            .clamp(SENSIBILIDADE_MINIMA, SENSIBILIDADE_MAXIMA);
    }
}

fn ler_de(pasta: &Path) -> Result<Guardados, String> {
    if let Some(texto) = ler_arquivo(&pasta.join(ARQUIVO))? {
        return Ok(Guardados::de_texto(&texto));
    }
    // Sem o `config.ini`: quem vem de uma versão anterior tem o
    // `ajustes.txt`, e o que está nele passa para o arquivo novo. O antigo
    // só é apagado depois de o novo ter sido gravado e relido com os mesmos
    // ajustes. Se algo falhar agora, o antigo fica, os ajustes lidos valem
    // do mesmo jeito, e a próxima abertura tenta de novo.
    let antigo = pasta.join(ARQUIVO_ANTIGO);
    match ler_arquivo(&antigo)? {
        Some(texto) => {
            let guardados = Guardados::de_texto(&texto);
            let passou = gravar_em(pasta, &guardados).is_ok()
                && ler_arquivo(&pasta.join(ARQUIVO))
                    .ok()
                    .flatten()
                    .is_some_and(|novo| Guardados::de_texto(&novo) == guardados);
            if passou {
                let _ = fs::remove_file(&antigo);
            }
            Ok(guardados)
        }
        None => Ok(Guardados::default()),
    }
}

/// O texto de um arquivo, ou `None` se ele não existe.
fn ler_arquivo(arquivo: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(arquivo) {
        Ok(texto) => Ok(Some(texto)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(com(t().erro_ler_ajustes, &[&e])),
    }
}

fn gravar_em(pasta: &Path, guardados: &Guardados) -> Result<(), String> {
    let t = t();
    fs::create_dir_all(pasta).map_err(|e| com(t.erro_criar_pasta, &[&e]))?;
    let provisorio = pasta.join(format!("{ARQUIVO}.novo"));
    fs::write(&provisorio, guardados.para_texto())
        .map_err(|e| com(t.erro_gravar_ajustes, &[&e]))?;
    fs::rename(&provisorio, pasta.join(ARQUIVO)).map_err(|e| com(t.erro_trocar_arquivo, &[&e]))
}

/// Troca `campo` pelo valor lido, se ele foi entendido.
fn trocar<T>(campo: &mut T, lido: Option<T>) {
    if let Some(valor) = lido {
        *campo = valor;
    }
}

/// O nome que se grava para `valor`.
fn nome<T: PartialEq + Copy>(tabela: &[Nomes<T>], valor: T) -> &'static str {
    tabela
        .iter()
        .find(|(v, _, _)| *v == valor)
        .map_or("", |(_, nome, _)| *nome)
}

/// O valor de um nome lido: o de agora ou o do `ajustes.txt`.
fn valor_de<T: Copy>(tabela: &[Nomes<T>], texto: &str) -> Option<T> {
    tabela
        .iter()
        .find(|(_, nome, antigo)| {
            nome.eq_ignore_ascii_case(texto) || antigo.eq_ignore_ascii_case(texto)
        })
        .map(|(valor, _, _)| *valor)
}

fn numero<T: FromStr>(texto: &str) -> Option<T> {
    texto.parse().ok()
}

const fn verdadeiro_ou_falso(valor: bool) -> &'static str {
    if valor { "true" } else { "false" }
}

/// `true` e `false`, como se grava; `yes`, `no`, `on` e `off`, para quem
/// escreve o arquivo à mão; e `sim` e `nao`, do `ajustes.txt`.
fn booleano(texto: &str) -> Option<bool> {
    match texto.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "sim" => Some(true),
        "false" | "no" | "off" | "nao" | "não" => Some(false),
        _ => None,
    }
}

/// Cor em seis dígitos hexadecimais, como `005AFF`.
fn cor(texto: &str) -> Option<Cor> {
    let texto = texto.trim_start_matches('#');
    if texto.len() != 6 || !texto.is_ascii() {
        return None;
    }
    let canal = |i: usize| u8::from_str_radix(texto.get(i..i + 2)?, 16).ok();
    Some(Cor {
        vermelho: canal(0)?,
        verde: canal(2)?,
        azul: canal(4)?,
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::path::PathBuf;

    /// Ajustes diferentes do padrão em tudo.
    fn mexidos() -> Guardados {
        let mut g = Guardados {
            idioma: Some(Idioma::Portugues),
            tema: Tema::Xbox,
            luz: Luz {
                cor: Cor {
                    vermelho: 0xE6,
                    verde: 0x00,
                    azul: 0x12,
                },
                efeito: EfeitoDeLuz::Respirar,
                velocidade: 8,
                brilho: 40,
            },
            leds_de_jogador: 0b1_0001,
            microfone_no_mudo: true,
            audio: Some(Audio {
                saida: SaidaDeAudio::AltoFalante,
                volume_do_alto_falante: 200,
                volume_do_fone: 10,
            }),
            som_do_pc: SomDoPc {
                ligado: true,
                volume: 40,
            },
            para_jogos: ParaJogos::Xbox360,
            mouse_ligado: true,
            ajustes_do_mouse: Ajustes {
                sensibilidade: 250,
                aceleracao: false,
                rolagem_com_dois_dedos: false,
                inverter_rolagem: true,
                toque_para_clicar: false,
            },
            ..Guardados::default()
        };
        g.gatilhos[0].tipo = TipoDeEfeito::Arma;
        g.gatilhos[0].inicio = 4;
        g.gatilhos[0].fim = 7;
        g.gatilhos[1].tipo = TipoDeEfeito::Vibracao;
        g.gatilhos[1].frequencia = 80;
        g
    }

    #[test]
    fn o_texto_volta_igual() {
        let g = mexidos();
        assert_eq!(Guardados::de_texto(&g.para_texto()), g);
        let padrao = Guardados::default();
        assert_eq!(Guardados::de_texto(&padrao.para_texto()), padrao);
    }

    #[test]
    fn todo_tema_tem_nome_no_arquivo() {
        for tema in Tema::TODOS {
            let texto = nome(&TEMAS, tema);
            assert!(!texto.is_empty(), "{tema:?} sem nome no arquivo");
            assert_eq!(valor_de(&TEMAS, texto), Some(tema));
        }
    }

    #[test]
    fn o_arquivo_e_um_ini_com_secoes_e_chaves_em_ingles() {
        let texto = mexidos().para_texto();
        for trecho in [
            "[app]\nlanguage = pt\ntheme = xbox\n",
            "[light]\ncolor = E60012\neffect = breathe\nspeed = 8\nbrightness = 40\n",
            "player_leds = 17\n",
            "[microphone]\nmuted = true\n",
            "[l2]\ntype = weapon\n",
            "[r2]\ntype = vibration\n",
            "[audio]\ncustom = true\noutput = speaker\nspeaker_volume = 200\n",
            "[pc_sound]\nenabled = true\nvolume = 40\n",
            "[games]\ncontroller = xbox360\n",
            "[mouse]\nenabled = true\nsensitivity = 250\nacceleration = false\n",
        ] {
            assert!(texto.contains(trecho), "falta {trecho:?} em:\n{texto}");
        }
        // Toda linha é comentário, seção, par ou vazia.
        for linha in texto.lines() {
            assert!(
                linha.is_empty()
                    || linha.starts_with("; ")
                    || (linha.starts_with('[') && linha.ends_with(']'))
                    || linha.contains(" = "),
                "{linha:?}"
            );
        }
    }

    /// O `ajustes.txt` como o aplicativo o gravava antes da issue 62, com
    /// os ajustes de [`mexidos`].
    const AJUSTES_ANTIGOS: &str = "\
        # DSR: ajustes guardados entre aberturas.\n\
        # Uma linha \"chave = valor\" por ajuste. O aplicativo regrava este arquivo.\n\
        tema = xbox\n\
        luz.cor = E60012\n\
        luz.efeito = respirar\n\
        luz.velocidade = 8\n\
        luz.brilho = 40\n\
        leds_de_jogador = 17\n\
        microfone_no_mudo = sim\n\
        l2.tipo = arma\n\
        l2.posicao = 0\n\
        l2.forca = 8\n\
        l2.inicio = 4\n\
        l2.fim = 7\n\
        l2.amplitude = 8\n\
        l2.frequencia = 30\n\
        r2.tipo = vibracao\n\
        r2.posicao = 0\n\
        r2.forca = 8\n\
        r2.inicio = 2\n\
        r2.fim = 6\n\
        r2.amplitude = 8\n\
        r2.frequencia = 80\n\
        audio = sim\n\
        audio.saida = alto-falante\n\
        audio.volume_do_alto_falante = 200\n\
        audio.volume_do_fone = 10\n\
        som_do_pc = sim\n\
        som_do_pc.volume = 40\n\
        controle_para_jogos = xbox360\n\
        mouse = sim\n\
        mouse.sensibilidade = 250\n\
        mouse.aceleracao = nao\n\
        mouse.rolagem_com_dois_dedos = nao\n\
        mouse.inverter_rolagem = sim\n\
        mouse.toque_para_clicar = nao\n";

    #[test]
    fn o_ajustes_txt_de_antes_e_lido_inteiro() {
        let mut esperado = mexidos();
        // O que o texto acima diz dos gatilhos além do que `mexidos` muda.
        let lido = Guardados::de_texto(AJUSTES_ANTIGOS);
        esperado.gatilhos = lido.gatilhos;
        // O arquivo antigo não tinha idioma: fica o automático.
        esperado.idioma = None;
        assert_eq!(lido, esperado);
        assert_eq!(lido.gatilhos[0].tipo, TipoDeEfeito::Arma);
        assert_eq!((lido.gatilhos[0].inicio, lido.gatilhos[0].fim), (4, 7));
        assert_eq!(lido.gatilhos[1].tipo, TipoDeEfeito::Vibracao);
        assert_eq!(lido.gatilhos[1].frequencia, 80);
    }

    #[test]
    fn quem_tem_o_ajustes_txt_ganha_o_config_ini_sem_perder_nada() {
        let pasta = PastaDeTeste::nova("migracao");
        fs::create_dir_all(&pasta.0).expect("pasta");
        let antigo = pasta.0.join(ARQUIVO_ANTIGO);
        fs::write(&antigo, AJUSTES_ANTIGOS).expect("ajustes.txt");
        let lido = ler_de(&pasta.0).expect("leitura");
        assert_eq!(lido, Guardados::de_texto(AJUSTES_ANTIGOS));
        assert_eq!(lido.tema, Tema::Xbox);
        // O arquivo novo nasceu com tudo, e o antigo saiu.
        let novo = fs::read_to_string(pasta.0.join(ARQUIVO)).expect("config.ini");
        assert_eq!(Guardados::de_texto(&novo), lido);
        assert!(!antigo.exists());
        assert_eq!(ler_de(&pasta.0), Ok(lido));
    }

    #[test]
    fn sem_conseguir_gravar_o_config_ini_o_ajustes_txt_fica() {
        let pasta = PastaDeTeste::nova("migracao-falha");
        fs::create_dir_all(&pasta.0).expect("pasta");
        let antigo = pasta.0.join(ARQUIVO_ANTIGO);
        fs::write(&antigo, AJUSTES_ANTIGOS).expect("ajustes.txt");
        // Uma pasta no lugar do arquivo provisório: a gravação falha.
        fs::create_dir_all(pasta.0.join(format!("{ARQUIVO}.novo"))).expect("pasta no lugar");
        let lido = ler_de(&pasta.0).expect("leitura");
        assert_eq!(lido, Guardados::de_texto(AJUSTES_ANTIGOS));
        assert!(!pasta.0.join(ARQUIVO).exists());
        assert_eq!(
            fs::read_to_string(&antigo).expect("ajustes.txt"),
            AJUSTES_ANTIGOS
        );
    }

    #[test]
    fn com_os_dois_arquivos_vale_o_config_ini() {
        let pasta = PastaDeTeste::nova("os-dois");
        fs::create_dir_all(&pasta.0).expect("pasta");
        fs::write(pasta.0.join(ARQUIVO_ANTIGO), "tema = claro\n").expect("ajustes.txt");
        fs::write(pasta.0.join(ARQUIVO), "[app]\ntheme = dark\n").expect("config.ini");
        assert_eq!(ler_de(&pasta.0).map(|g| g.tema), Ok(Tema::Escuro));
        // Só a passagem para o arquivo novo apaga o antigo.
        assert!(pasta.0.join(ARQUIVO_ANTIGO).exists());
    }

    #[test]
    fn o_ini_escrito_a_mao_e_entendido() {
        let texto = "\
            ; comentário\n\
            # outro comentário\n\
            [ Light ]\n\
            Color = #00FF00\n\
            BRIGHTNESS=55\n\
            [mouse]\n\
            enabled = YES\n\
            tap_to_click = off\n\
            [secao.de.outra.versao]\n\
            enabled = true\n";
        let g = Guardados::de_texto(texto);
        assert_eq!((g.luz.cor.vermelho, g.luz.cor.verde), (0, 255));
        assert_eq!(g.luz.brilho, 55);
        assert!(g.mouse_ligado);
        assert!(!g.ajustes_do_mouse.toque_para_clicar);
        assert!(!g.som_do_pc.ligado);
    }

    #[test]
    fn o_idioma_fica_guardado_e_sem_escolha_e_automatico() {
        assert_eq!(Guardados::default().idioma, None);
        assert!(
            Guardados::default()
                .para_texto()
                .contains("language = auto\n")
        );
        for idioma in Idioma::TODOS {
            let guardado = Guardados {
                idioma: Some(idioma),
                ..Guardados::default()
            };
            let lido = Guardados::de_texto(&guardado.para_texto());
            assert_eq!(lido.idioma, Some(idioma));
        }
        // Arquivo antigo, sem a chave: automático.
        assert_eq!(Guardados::de_texto("tema = claro\n").idioma, None);
        // "auto" desfaz uma escolha, e código desconhecido não muda nada.
        let lido = Guardados::de_texto("[app]\nlanguage = pt\nlanguage = xx\n");
        assert_eq!(lido.idioma, Some(Idioma::Portugues));
        let lido = Guardados::de_texto("[app]\nlanguage = pt\nlanguage = Auto\n");
        assert_eq!(lido.idioma, None);
    }

    /// Pasta temporária só de um teste, apagada no fim.
    struct PastaDeTeste(PathBuf);

    impl PastaDeTeste {
        fn nova(nome: &str) -> Self {
            Self(std::env::temp_dir().join(format!("dsr-teste-{nome}-{}", std::process::id())))
        }
    }

    impl Drop for PastaDeTeste {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn o_que_nao_se_entende_fica_no_padrao() {
        let texto = "\
            # comentário\n\
            tema = inexistente\n\
            luz.cor = 12345\n\
            luz.brilho = 250\n\
            luz.velocidade = 0\n\
            leds_de_jogador = 255\n\
            microfone_no_mudo = talvez\n\
            l2.tipo = arma\n\
            l2.inicio = 9\n\
            x9.tipo = arma\n\
            linha sem igual\n\
            chave.nova.de.outra.versao = 1\n\
            som_do_pc.volume = 250\n\
            mouse.sensibilidade = 9999\n";
        let g = Guardados::de_texto(texto);
        let padrao = Guardados::default();
        assert_eq!(g.tema, padrao.tema);
        assert_eq!(g.luz.cor, padrao.luz.cor);
        assert_eq!(g.luz.brilho, 100);
        assert_eq!(g.luz.velocidade, 1);
        assert_eq!(g.leds_de_jogador, 0x1F);
        assert_eq!(g.microfone_no_mudo, padrao.microfone_no_mudo);
        assert_eq!(g.gatilhos[0].tipo, TipoDeEfeito::Arma);
        assert_eq!(g.gatilhos[0].inicio, 7);
        assert_eq!(g.gatilhos[1], padrao.gatilhos[1]);
        assert_eq!(g.ajustes_do_mouse.sensibilidade, SENSIBILIDADE_MAXIMA);
        assert_eq!(g.audio, None);
        assert_eq!(g.som_do_pc.volume, VOLUME_MAXIMO);
        assert!(!g.som_do_pc.ligado);
    }

    #[test]
    fn grava_le_e_sem_arquivo_vale_o_padrao() {
        let pasta = PastaDeTeste::nova("ajustes");
        assert_eq!(ler_de(&pasta.0), Ok(Guardados::default()));
        let g = mexidos();
        assert_eq!(gravar_em(&pasta.0, &g), Ok(()));
        assert_eq!(ler_de(&pasta.0), Ok(g));
        // Gravar de novo troca o arquivo inteiro.
        assert_eq!(gravar_em(&pasta.0, &Guardados::default()), Ok(()));
        assert_eq!(ler_de(&pasta.0), Ok(Guardados::default()));
        assert!(!pasta.0.join(format!("{ARQUIVO}.novo")).exists());
    }
}
