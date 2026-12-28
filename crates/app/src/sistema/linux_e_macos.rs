//! O que o Linux e o macOS fazem do mesmo jeito, usado pelos dois sem
//! duplicar: a entrada de começar com o sistema num arquivo ([`arquivo`]) e
//! os substitutos do som do PC ([`som_do_pc`]), do controle virtual
//! ([`controle_virtual`]) e dos monitores ([`monitores`]), que ainda não existem
//! nesses sistemas.
//!
//! No Windows este arquivo entra só nos testes: é Rust puro, sem crate de
//! sistema, e assim o compilador daqui confere os tipos e roda os testes da
//! entrada em arquivo.

use std::path::PathBuf;

/// Variável de ambiente com um caminho absoluto.
pub fn caminho_do_ambiente(nome: &str) -> Option<PathBuf> {
    std::env::var_os(nome)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// Linux e macOS: um arquivo numa pasta que o sistema lê ao entrar.
pub mod arquivo {
    use std::fs;
    use std::io;
    use std::path::PathBuf;

    /// Tipo do arquivo.
    #[derive(Debug, Clone, Copy)]
    pub enum Formato {
        /// Entrada `.desktop` do padrão XDG (Linux).
        #[cfg_attr(target_os = "macos", allow(dead_code))]
        Desktop,
        /// LaunchAgent do launchd (macOS).
        #[cfg_attr(all(not(target_os = "macos"), not(test)), allow(dead_code))]
        Plist,
    }

    /// Onde fica o arquivo e em que formato.
    pub struct Lugar {
        pub arquivo: PathBuf,
        pub formato: Formato,
    }

    pub fn ligado(lugar: &Lugar) -> Result<bool, String> {
        match fs::read_to_string(&lugar.arquivo) {
            Ok(texto) => Ok(!desligado(lugar.formato, &texto)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(format!("{}: {e}", lugar.arquivo.display())),
        }
    }

    pub fn ligar(lugar: &Lugar, programa: &str) -> Result<(), String> {
        let texto = match lugar.formato {
            Formato::Desktop => super::texto_desktop(programa),
            Formato::Plist => super::texto_plist(programa),
        };
        // Só grava se mudou: o macOS avisa a pessoa a cada item novo.
        if fs::read_to_string(&lugar.arquivo).is_ok_and(|atual| atual == texto) {
            return Ok(());
        }
        if let Some(pasta) = lugar.arquivo.parent() {
            fs::create_dir_all(pasta).map_err(|e| format!("{}: {e}", pasta.display()))?;
        }
        fs::write(&lugar.arquivo, texto).map_err(|e| format!("{}: {e}", lugar.arquivo.display()))
    }

    pub fn desligar(lugar: &Lugar) -> Result<(), String> {
        match fs::remove_file(&lugar.arquivo) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                Err(format!("{}: {e}", lugar.arquivo.display()))
            }
            _ => Ok(()),
        }
    }

    /// O arquivo existe, mas a pessoa o desligou por fora (pelas
    /// configurações do ambiente gráfico, por exemplo).
    fn desligado(formato: Formato, texto: &str) -> bool {
        match formato {
            Formato::Desktop => texto.lines().map(str::trim).any(|linha| {
                linha.eq_ignore_ascii_case("Hidden=true")
                    || linha.eq_ignore_ascii_case("X-GNOME-Autostart-enabled=false")
            }),
            Formato::Plist => texto
                .split("<key>Disabled</key>")
                .skip(1)
                .any(|resto| resto.trim_start().starts_with("<true/>")),
        }
    }
}

/// Entrada `.desktop` que abre o programa ao entrar no sistema.
fn texto_desktop(programa: &str) -> String {
    // O caminho vai entre aspas. Dentro delas, " ` $ \ levam uma barra antes,
    // e cada barra é dobrada de novo por ser um valor de texto; % vira %%.
    let mut exec = String::from("\"");
    for c in programa.chars() {
        match c {
            '"' | '`' | '$' => {
                exec.push_str(r"\\");
                exec.push(c);
            }
            '\\' => exec.push_str(r"\\\\"),
            '%' => exec.push_str("%%"),
            _ => exec.push(c),
        }
    }
    exec.push('"');
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=DSR\n\
         Comment=DualSense no PC\n\
         Exec={exec}\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

/// LaunchAgent que abre o programa ao entrar no sistema.
fn texto_plist(programa: &str) -> String {
    let caminho = programa
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>Label</key>\n\
         \t<string>dsr</string>\n\
         \t<key>ProgramArguments</key>\n\
         \t<array>\n\
         \t\t<string>{caminho}</string>\n\
         \t</array>\n\
         \t<key>RunAtLoad</key>\n\
         \t<true/>\n\
         </dict>\n\
         </plist>\n"
    )
}

/// Substituto do som do PC: o fluxo de som e o medidor de voz ainda não
/// existem aqui.
pub mod som_do_pc {
    use std::time::Instant;

    use ds_nucleo::microfone::BYTES_DO_PACOTE;

    use crate::som_do_pc::{CANAIS_DO_JOGO, Parada, Pronto};

    /// Fora do Windows o fluxo de som ainda não existe: nunca abre.
    pub struct Transmissao;

    impl Transmissao {
        /// Sempre falha, com o aviso de que ainda não há som neste sistema.
        ///
        /// # Errors
        ///
        /// Sempre.
        pub fn abrir(_agora: Instant, _captar: bool) -> Result<Self, String> {
            Err(crate::idioma::t().so_windows_som.to_owned())
        }

        /// Nunca capta.
        pub fn captando(&self) -> bool {
            false
        }

        /// O som do jogo não tem para onde ir.
        pub fn por_do_jogo(&mut self, _amostras: &[[i16; CANAIS_DO_JOGO]], _ganho: f32) {}

        /// Nunca há som do jogo.
        pub fn sem_jogo(&mut self) {}

        /// Nunca há som.
        pub fn tocando(&self) -> bool {
            false
        }

        /// Nunca há quadro.
        ///
        /// # Errors
        ///
        /// Nunca.
        pub fn proximo_quadro(
            &mut self,
            _agora: Instant,
            _volume: u8,
            _continuo: bool,
        ) -> Result<Option<Pronto>, Parada> {
            Ok(None)
        }

        /// Nunca há quadro.
        ///
        /// # Errors
        ///
        /// Sempre.
        pub fn silencio(&mut self) -> Result<Pronto, Parada> {
            Err(Parada::Falha(crate::idioma::t().sem_som.to_owned()))
        }
    }

    /// Fora do Windows a voz não é descomprimida.
    pub struct Escuta;

    impl Escuta {
        /// Sempre falha.
        ///
        /// # Errors
        ///
        /// Sempre.
        pub fn nova() -> Result<Self, String> {
            Err(crate::idioma::t().so_windows_medidor.to_owned())
        }

        /// Nunca há nível.
        pub fn pico(&mut self, _pacote: &[u8; BYTES_DO_PACOTE]) -> Option<f32> {
            None
        }
    }

    /// Fora do Windows não se sabe.
    pub fn steam_aberta() -> bool {
        false
    }
}

/// Substituto do controle virtual para os jogos, que ainda não existe aqui.
pub mod controle_virtual {
    use ds_virtual::dualsense::Espelho;

    use crate::controle_virtual::{Painel, ParaJogos, Situacao};

    /// Aqui o próprio sistema lê o relatório completo do DualSense.
    pub const SO_ENTENDE_O_SIMPLES: bool = false;

    /// Sem valor possível: é o que garante que nenhum [`Virtual`] existe.
    enum Nunca {}

    /// Fora do Windows não há controle virtual ainda: [`Virtual::ligar`]
    /// sempre falha, e por isso nunca há um valor deste tipo.
    pub struct Virtual(Nunca);

    /// Fora do Windows, sempre falta.
    ///
    /// # Errors
    ///
    /// Sempre.
    pub fn ferramentas_instaladas() -> Result<(), String> {
        Err(crate::idioma::t().so_windows_virtual.to_owned())
    }

    /// Nada a desfazer.
    pub fn desfazer_o_que_ficou() {}

    /// Sempre neutro.
    pub fn espelho_do_controle(_controle: &ds_hid::Controle) -> Espelho {
        Espelho::neutro()
    }

    impl Virtual {
        /// Sempre falha.
        ///
        /// # Errors
        ///
        /// Sempre.
        pub fn ligar(_tipo: ParaJogos, _espelho: Espelho) -> Result<Self, String> {
            Err(crate::idioma::t().so_windows_virtual.to_owned())
        }

        /// Nunca chega aqui.
        pub fn tipo(&self) -> ParaJogos {
            match self.0 {}
        }

        /// Nunca chega aqui.
        pub fn painel(&self) -> &Painel {
            match self.0 {}
        }

        /// Nunca chega aqui.
        pub fn situacao(&mut self) -> Situacao {
            match self.0 {}
        }

        /// Nunca chega aqui.
        pub fn caiu(&self) -> bool {
            match self.0 {}
        }
    }
}

/// O código comum do som do PC e do controle virtual que, por ora, só o
/// Windows usa. Citado aqui para o compilador não o dar por morto no Linux e
/// no macOS enquanto os substitutos acima não viram código de verdade
/// (issues 7 e 8).
#[allow(dead_code)]
fn comum_que_so_o_windows_usa() {
    use crate::controle_virtual::{
        Escondidos, Painel, Situacao, do_bluetooth, porta_da_saida, recurso_para_usb,
    };
    use crate::som_do_pc::{
        CANAIS_DO_JOGO, Fila, Parada, QUADROS_ATE_DORMIR, Ritmo, TAXA_DO_JOGO, amostras_do_jogo,
        ganho, haptica_do_jogo, misturar, pico,
    };
    let _ = (Fila::<1>::nova, Fila::<1>::acordar, Fila::<1>::tirar);
    let _ = Fila::<CANAIS_DO_JOGO>::tirar_com_margem;
    let _ = |fila: &mut Fila<CANAIS_DO_JOGO>| fila.por(amostras_do_jogo(&[], 0.0));
    let _ = (TAXA_DO_JOGO, haptica_do_jogo, misturar);
    let _ = (
        Ritmo::comecar,
        Ritmo::na_hora,
        ganho,
        |quadro: &[[f32; 1]]| pico(quadro),
        QUADROS_ATE_DORMIR,
    );
    let _ = Parada::Reabrir;
    let _ = (
        Escondidos::para_texto,
        Escondidos::de_texto,
        Escondidos::vazio,
    );
    let _ = (do_bluetooth, porta_da_saida, recurso_para_usb::<1>);
    let _ = (Situacao::Ligando, Situacao::Ligado, Situacao::Falhou);
    let _ = (Painel::Xbox, Painel::DualSense);
}

#[cfg(test)]
mod testes {
    use std::fs;

    use super::*;
    use crate::sistema::testes::Pasta;

    #[test]
    fn o_desktop_poe_o_caminho_entre_aspas_e_escapa_o_que_precisa() {
        let texto = texto_desktop("/home/a b/$x%/dsr");
        assert!(texto.starts_with("[Desktop Entry]\n"));
        assert!(texto.contains("Exec=\"/home/a b/\\\\$x%%/dsr\"\n"));
        assert!(texto_desktop(r"/a\b").contains(r#"Exec="/a\\\\b""#));
    }

    #[test]
    fn o_plist_leva_o_caminho_escapado_e_abre_ao_entrar() {
        let texto = texto_plist("/Applications/A&B.app/Contents/MacOS/dsr");
        assert!(texto.contains("<string>/Applications/A&amp;B.app/Contents/MacOS/dsr</string>"));
        assert!(texto.contains("<key>RunAtLoad</key>\n\t<true/>"));
    }

    #[test]
    fn arquivo_liga_desliga_e_respeita_o_desligado_de_fora() {
        let pasta = Pasta::nova("arquivo");
        for formato in [arquivo::Formato::Desktop, arquivo::Formato::Plist] {
            let lugar = arquivo::Lugar {
                arquivo: pasta.0.join("autostart/entrada"),
                formato,
            };
            assert_eq!(arquivo::ligado(&lugar), Ok(false));
            arquivo::ligar(&lugar, "/opt/dsr").expect("ligar");
            assert_eq!(arquivo::ligado(&lugar), Ok(true));
            // Desligado pelo ambiente gráfico, sem apagar o arquivo.
            let desligado = match formato {
                arquivo::Formato::Desktop => "[Desktop Entry]\nHidden=true\n",
                arquivo::Formato::Plist => "<dict><key>Disabled</key>\n<true/></dict>",
            };
            fs::write(&lugar.arquivo, desligado).expect("escrever");
            assert_eq!(arquivo::ligado(&lugar), Ok(false));
            arquivo::desligar(&lugar).expect("desligar");
            arquivo::desligar(&lugar).expect("desligar de novo");
            assert_eq!(arquivo::ligado(&lugar), Ok(false));
        }
    }
}

/// Os monitores: ainda não há o que trocar fora do Windows.
pub mod monitores {
    use crate::monitores::troca::Maquina;

    /// Nunca há.
    pub fn maquina() -> Option<Box<dyn Maquina>> {
        None
    }
}
