//! Ajustes que valem entre aberturas (issue 26): tema, luz, LEDs, mudo do
//! microfone, gatilhos, áudio, som do PC no controle e touchpad.
//!
//! Ficam no arquivo `ajustes.txt`, na pasta de configuração do aplicativo (a
//! mesma do [`crate::inicio`]), em texto simples: uma linha `chave = valor`
//! por ajuste, sem biblioteca de formato. Ao ler, chave desconhecida ou
//! valor inválido é ignorado e vale o padrão daquele ajuste; assim um
//! arquivo de uma versão mais nova ou mais velha nunca impede a abertura.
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
use crate::luz::{EfeitoDeLuz, Luz};
use crate::servico::{Audio, Desejado, SomDoPc};
use crate::som_do_pc::VOLUME_MAXIMO;
use crate::tema::Tema;

/// Nome do arquivo na pasta de configuração.
pub const ARQUIVO: &str = "ajustes.txt";

/// Áudio mostrado enquanto o aplicativo ainda não mexeu no do controle.
pub const AUDIO_PADRAO: Audio = Audio {
    saida: SaidaDeAudio::Fone,
    volume_do_alto_falante: 160,
    volume_do_fone: 64,
};

/// Nome de cada tema no arquivo. Não muda com o nome da tela.
const TEMAS: [(Tema, &str); 5] = [
    (Tema::Sistema, "sistema"),
    (Tema::Claro, "claro"),
    (Tema::Escuro, "escuro"),
    (Tema::Ps5, "ps5"),
    (Tema::Xbox, "xbox"),
];
const EFEITOS_DE_LUZ: [(EfeitoDeLuz, &str); 4] = [
    (EfeitoDeLuz::Fixa, "fixa"),
    (EfeitoDeLuz::Respirar, "respirar"),
    (EfeitoDeLuz::ArcoIris, "arco-iris"),
    (EfeitoDeLuz::Bateria, "bateria"),
];
const EFEITOS_DE_GATILHO: [(TipoDeEfeito, &str); 4] = [
    (TipoDeEfeito::Livre, "livre"),
    (TipoDeEfeito::Resistencia, "resistencia"),
    (TipoDeEfeito::Arma, "arma"),
    (TipoDeEfeito::Vibracao, "vibracao"),
];
const SAIDAS_DE_AUDIO: [(SaidaDeAudio, &str); 4] = [
    (SaidaDeAudio::Fone, "fone"),
    (SaidaDeAudio::FoneMono, "fone-mono"),
    (SaidaDeAudio::FoneEAltoFalante, "fone-e-alto-falante"),
    (SaidaDeAudio::AltoFalante, "alto-falante"),
];
/// Prefixo das chaves de cada gatilho, na ordem de [`Guardados::gatilhos`].
const GATILHOS: [&str; 2] = ["l2", "r2"];

/// Tudo o que fica guardado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guardados {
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
        let mut linhas = vec![
            "# DSR: ajustes guardados entre aberturas.".to_owned(),
            "# Uma linha \"chave = valor\" por ajuste. O aplicativo regrava este arquivo."
                .to_owned(),
            format!("tema = {}", nome(&TEMAS, self.tema)),
            format!(
                "luz.cor = {:02X}{:02X}{:02X}",
                self.luz.cor.vermelho, self.luz.cor.verde, self.luz.cor.azul
            ),
            format!("luz.efeito = {}", nome(&EFEITOS_DE_LUZ, self.luz.efeito)),
            format!("luz.velocidade = {}", self.luz.velocidade),
            format!("luz.brilho = {}", self.luz.brilho),
            format!("leds_de_jogador = {}", self.leds_de_jogador),
            format!("microfone_no_mudo = {}", sim_ou_nao(self.microfone_no_mudo)),
        ];
        for (prefixo, escolha) in GATILHOS.iter().zip(&self.gatilhos) {
            linhas.extend([
                format!(
                    "{prefixo}.tipo = {}",
                    nome(&EFEITOS_DE_GATILHO, escolha.tipo)
                ),
                format!("{prefixo}.posicao = {}", escolha.posicao),
                format!("{prefixo}.forca = {}", escolha.forca),
                format!("{prefixo}.inicio = {}", escolha.inicio),
                format!("{prefixo}.fim = {}", escolha.fim),
                format!("{prefixo}.amplitude = {}", escolha.amplitude),
                format!("{prefixo}.frequencia = {}", escolha.frequencia),
            ]);
        }
        let audio = self.audio.unwrap_or(AUDIO_PADRAO);
        linhas.extend([
            format!("audio = {}", sim_ou_nao(self.audio.is_some())),
            format!("audio.saida = {}", nome(&SAIDAS_DE_AUDIO, audio.saida)),
            format!(
                "audio.volume_do_alto_falante = {}",
                audio.volume_do_alto_falante
            ),
            format!("audio.volume_do_fone = {}", audio.volume_do_fone),
            format!("som_do_pc = {}", sim_ou_nao(self.som_do_pc.ligado)),
            format!("som_do_pc.volume = {}", self.som_do_pc.volume),
            format!("controle_para_jogos = {}", self.para_jogos.chave()),
        ]);
        let mouse = self.ajustes_do_mouse;
        linhas.extend([
            format!("mouse = {}", sim_ou_nao(self.mouse_ligado)),
            format!("mouse.sensibilidade = {}", mouse.sensibilidade),
            format!("mouse.aceleracao = {}", sim_ou_nao(mouse.aceleracao)),
            format!(
                "mouse.rolagem_com_dois_dedos = {}",
                sim_ou_nao(mouse.rolagem_com_dois_dedos)
            ),
            format!(
                "mouse.inverter_rolagem = {}",
                sim_ou_nao(mouse.inverter_rolagem)
            ),
            format!(
                "mouse.toque_para_clicar = {}",
                sim_ou_nao(mouse.toque_para_clicar)
            ),
        ]);
        let mut texto = linhas.join("\n");
        texto.push('\n');
        texto
    }

    /// Lê o texto do arquivo, partindo do padrão. O que não se entende fica
    /// com o padrão, e o resto é posto na faixa aceita.
    pub fn de_texto(texto: &str) -> Self {
        let mut guardados = Self::default();
        let mut audio = AUDIO_PADRAO;
        let mut com_audio = false;
        for linha in texto.lines() {
            let linha = linha.trim();
            if linha.is_empty() || linha.starts_with('#') {
                continue;
            }
            let Some((chave, valor)) = linha.split_once('=') else {
                continue;
            };
            let (chave, valor) = (chave.trim(), valor.trim());
            guardados.aplicar(chave, valor, &mut audio, &mut com_audio);
        }
        guardados.audio = com_audio.then_some(audio);
        guardados.corrigir();
        guardados
    }

    /// Um par `chave = valor` lido do arquivo.
    fn aplicar(&mut self, chave: &str, valor: &str, audio: &mut Audio, com_audio: &mut bool) {
        if let Some((prefixo, campo)) = chave.split_once('.')
            && let Some(indice) = GATILHOS.iter().position(|g| *g == prefixo)
        {
            self.aplicar_ao_gatilho(indice, campo, valor);
            return;
        }
        let mouse = &mut self.ajustes_do_mouse;
        match chave {
            "tema" => trocar(&mut self.tema, valor_de(&TEMAS, valor)),
            "luz.cor" => trocar(&mut self.luz.cor, cor(valor)),
            "luz.efeito" => trocar(&mut self.luz.efeito, valor_de(&EFEITOS_DE_LUZ, valor)),
            "luz.velocidade" => trocar(&mut self.luz.velocidade, numero(valor)),
            "luz.brilho" => trocar(&mut self.luz.brilho, numero(valor)),
            "leds_de_jogador" => trocar(&mut self.leds_de_jogador, numero(valor)),
            "microfone_no_mudo" => trocar(&mut self.microfone_no_mudo, booleano(valor)),
            "audio" => trocar(com_audio, booleano(valor)),
            "audio.saida" => trocar(&mut audio.saida, valor_de(&SAIDAS_DE_AUDIO, valor)),
            "audio.volume_do_alto_falante" => {
                trocar(&mut audio.volume_do_alto_falante, numero(valor));
            }
            "audio.volume_do_fone" => trocar(&mut audio.volume_do_fone, numero(valor)),
            "som_do_pc" => trocar(&mut self.som_do_pc.ligado, booleano(valor)),
            "som_do_pc.volume" => trocar(&mut self.som_do_pc.volume, numero(valor)),
            "controle_para_jogos" => trocar(&mut self.para_jogos, ParaJogos::da_chave(valor)),
            "mouse" => trocar(&mut self.mouse_ligado, booleano(valor)),
            "mouse.sensibilidade" => trocar(&mut mouse.sensibilidade, numero(valor)),
            "mouse.aceleracao" => trocar(&mut mouse.aceleracao, booleano(valor)),
            "mouse.rolagem_com_dois_dedos" => {
                trocar(&mut mouse.rolagem_com_dois_dedos, booleano(valor));
            }
            "mouse.inverter_rolagem" => trocar(&mut mouse.inverter_rolagem, booleano(valor)),
            "mouse.toque_para_clicar" => trocar(&mut mouse.toque_para_clicar, booleano(valor)),
            _ => {}
        }
    }

    fn aplicar_ao_gatilho(&mut self, indice: usize, campo: &str, valor: &str) {
        let Some(escolha) = self.gatilhos.get_mut(indice) else {
            return;
        };
        match campo {
            "tipo" => trocar(&mut escolha.tipo, valor_de(&EFEITOS_DE_GATILHO, valor)),
            "posicao" => trocar(&mut escolha.posicao, numero(valor)),
            "forca" => trocar(&mut escolha.forca, numero(valor)),
            "inicio" => trocar(&mut escolha.inicio, numero(valor)),
            "fim" => trocar(&mut escolha.fim, numero(valor)),
            "amplitude" => trocar(&mut escolha.amplitude, numero(valor)),
            "frequencia" => trocar(&mut escolha.frequencia, numero(valor)),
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
    match fs::read_to_string(pasta.join(ARQUIVO)) {
        Ok(texto) => Ok(Guardados::de_texto(&texto)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Guardados::default()),
        Err(e) => Err(format!("não deu para ler os ajustes guardados: {e}")),
    }
}

fn gravar_em(pasta: &Path, guardados: &Guardados) -> Result<(), String> {
    fs::create_dir_all(pasta).map_err(|e| format!("não deu para criar a pasta: {e}"))?;
    let provisorio = pasta.join(format!("{ARQUIVO}.novo"));
    fs::write(&provisorio, guardados.para_texto())
        .map_err(|e| format!("não deu para gravar os ajustes: {e}"))?;
    fs::rename(&provisorio, pasta.join(ARQUIVO))
        .map_err(|e| format!("não deu para trocar o arquivo dos ajustes: {e}"))
}

/// Troca `campo` pelo valor lido, se ele foi entendido.
fn trocar<T>(campo: &mut T, lido: Option<T>) {
    if let Some(valor) = lido {
        *campo = valor;
    }
}

fn nome<T: PartialEq + Copy>(tabela: &[(T, &'static str)], valor: T) -> &'static str {
    tabela
        .iter()
        .find(|(v, _)| *v == valor)
        .map_or("", |(_, nome)| *nome)
}

fn valor_de<T: Copy>(tabela: &[(T, &'static str)], texto: &str) -> Option<T> {
    tabela
        .iter()
        .find(|(_, nome)| nome.eq_ignore_ascii_case(texto))
        .map(|(valor, _)| *valor)
}

fn numero<T: FromStr>(texto: &str) -> Option<T> {
    texto.parse().ok()
}

const fn sim_ou_nao(valor: bool) -> &'static str {
    if valor { "sim" } else { "nao" }
}

fn booleano(texto: &str) -> Option<bool> {
    match texto.to_ascii_lowercase().as_str() {
        "sim" => Some(true),
        "nao" | "não" => Some(false),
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
        struct PastaDeTeste(PathBuf);
        impl Drop for PastaDeTeste {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let pasta = PastaDeTeste(
            std::env::temp_dir().join(format!("dsr-teste-ajustes-{}", std::process::id())),
        );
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
