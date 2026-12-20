//! Começar junto com o sistema.
//!
//! Na primeira vez que o aplicativo abre (fora da demonstração), ele se põe
//! para abrir sozinho quando a pessoa entra no sistema: ligado de início,
//! decisão do dono registrada na issue 19. Depois disso vale a chave da página
//! Configurações, e quem guarda a escolha é o próprio sistema:
//!
//! - Windows: o valor `DSR` na chave `Run` do usuário, no registro. Se
//!   a pessoa desligar pelo Gerenciador de Tarefas, o Windows anota isso em
//!   `StartupApproved` sem apagar o valor, e a chave do aplicativo mostra
//!   desligado.
//! - Linux: o arquivo `dsr.desktop` em `~/.config/autostart` (padrão
//!   XDG, que GNOME, KDE e os outros seguem).
//! - macOS: um LaunchAgent em `~/Library/LaunchAgents`.
//!
//! O sistema abre o programa sem argumentos, então ele começa escondido na
//! bandeja. Para saber se é a primeira vez, fica um arquivo de marca na pasta
//! de configuração do aplicativo.

use std::fs;
use std::path::{Path, PathBuf};

/// Nome da entrada no sistema.
#[cfg_attr(not(windows), allow(dead_code))]
const NOME: &str = "DSR";
/// Nome que o aplicativo teve até a issue 48. Só no Windows ele chegou a ser
/// instalado com esse nome, então só lá há o que trazer dele.
#[cfg(windows)]
const NOME_ANTIGO: &str = "PS5-REVENGE";
/// Arquivo que marca que o padrão "ligado" já foi aplicado uma vez.
const MARCA: &str = "inicio-com-o-sistema";

/// Na primeira vez, liga o começo com o sistema. Nas outras, se estiver
/// ligado, garante que a entrada aponta para este programa, que pode ter
/// mudado de lugar. Devolve se está ligado.
///
/// # Errors
///
/// O sistema não deixou ler ou gravar a entrada, ou não se achou a pasta de
/// configuração.
pub fn preparar() -> Result<bool, String> {
    let marca = pasta_de_configuracao()?.join(MARCA);
    preparar_com(&marca, &lugar()?, &programa()?)
}

/// Se o aplicativo está para começar com o sistema.
///
/// # Errors
///
/// O sistema não deixou ler a entrada.
pub fn ligado() -> Result<bool, String> {
    sistema::ligado(&lugar()?)
}

/// Liga ou desliga o começo com o sistema.
///
/// # Errors
///
/// O sistema não deixou gravar ou apagar a entrada.
pub fn escolher(ligar: bool) -> Result<(), String> {
    let lugar = lugar()?;
    if ligar {
        sistema::ligar(&lugar, &programa()?)
    } else {
        sistema::desligar(&lugar)
    }
}

/// Traz para o nome novo o que ficou guardado com o nome antigo do aplicativo
/// (issue 48): a pasta de configuração e a entrada de começar com o sistema.
/// Sem nada do nome antigo, não faz nada. Tem de rodar antes de qualquer
/// leitura da pasta de configuração.
///
/// # Errors
///
/// O sistema não deixou mover a pasta ou mexer na entrada.
pub fn trazer_do_nome_antigo() -> Result<(), String> {
    #[cfg(windows)]
    {
        let nova = pasta_de_configuracao()?;
        let antiga = nova.with_file_name(NOME_ANTIGO);
        let antigo = sistema::Lugar {
            nome: NOME_ANTIGO,
            ..sistema::Lugar::DO_USUARIO
        };
        trazer_com(&antiga, &nova, &antigo, &lugar()?, &programa()?)?;
    }
    Ok(())
}

#[cfg(windows)]
fn trazer_com(
    pasta_antiga: &Path,
    pasta_nova: &Path,
    antigo: &sistema::Lugar,
    novo: &sistema::Lugar,
    programa: &str,
) -> Result<(), String> {
    // A pasta só vem se a nova ainda não existe: depois da primeira abertura
    // com o nome novo, vale o que estiver nela.
    let pasta = if pasta_antiga.is_dir() && !pasta_nova.exists() {
        fs::rename(pasta_antiga, pasta_nova)
            .map_err(|e| format!("pasta de configuração do nome antigo: {e}"))
    } else {
        Ok(())
    };
    // A entrada antiga abriria o programa antigo. Se estava ligada, a nova
    // fica ligada no lugar dela; se estava desligada, a escolha continua.
    if sistema::ligado(antigo)? {
        sistema::ligar(novo, programa)?;
    }
    sistema::desligar(antigo)?;
    pasta
}

fn preparar_com(marca: &Path, lugar: &sistema::Lugar, programa: &str) -> Result<bool, String> {
    if !marca.exists() {
        sistema::ligar(lugar, programa)?;
        if let Some(pasta) = marca.parent() {
            fs::create_dir_all(pasta).map_err(|e| format!("pasta de configuração: {e}"))?;
        }
        fs::write(marca, "ligado na primeira abertura\n")
            .map_err(|e| format!("pasta de configuração: {e}"))?;
        return Ok(true);
    }
    let ligado = sistema::ligado(lugar)?;
    if ligado {
        sistema::ligar(lugar, programa)?;
    }
    Ok(ligado)
}

/// Caminho deste programa, como texto.
fn programa() -> Result<String, String> {
    let caminho = std::env::current_exe().map_err(|e| format!("caminho do programa: {e}"))?;
    caminho
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| "o caminho do programa não é texto válido".to_owned())
}

/// Variável de ambiente com um caminho absoluto.
#[cfg_attr(windows, allow(dead_code))]
fn caminho_do_ambiente(nome: &str) -> Option<PathBuf> {
    std::env::var_os(nome)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// Pasta onde o aplicativo guarda o que é dele.
pub(crate) fn pasta_de_configuracao() -> Result<PathBuf, String> {
    #[cfg(windows)]
    let pasta = std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("DSR"));
    #[cfg(target_os = "macos")]
    let pasta =
        caminho_do_ambiente("HOME").map(|casa| casa.join("Library/Application Support/DSR"));
    #[cfg(not(any(windows, target_os = "macos")))]
    let pasta = caminho_de_configuracao_xdg().map(|p| p.join("dsr"));
    pasta.ok_or_else(|| "não achei a pasta de configuração do usuário".to_owned())
}

/// `$XDG_CONFIG_HOME`, ou `~/.config` sem ela.
#[cfg(not(any(windows, target_os = "macos")))]
fn caminho_de_configuracao_xdg() -> Option<PathBuf> {
    caminho_do_ambiente("XDG_CONFIG_HOME")
        .or_else(|| caminho_do_ambiente("HOME").map(|casa| casa.join(".config")))
}

/// Onde fica a entrada no sistema.
fn lugar() -> Result<sistema::Lugar, String> {
    #[cfg(windows)]
    let lugar = Some(sistema::Lugar::DO_USUARIO);
    #[cfg(target_os = "macos")]
    let lugar = caminho_do_ambiente("HOME").map(|casa| arquivo::Lugar {
        arquivo: casa.join("Library/LaunchAgents/dsr.plist"),
        formato: arquivo::Formato::Plist,
    });
    #[cfg(not(any(windows, target_os = "macos")))]
    let lugar = caminho_de_configuracao_xdg().map(|pasta| arquivo::Lugar {
        arquivo: pasta.join("autostart/dsr.desktop"),
        formato: arquivo::Formato::Desktop,
    });
    lugar.ok_or_else(|| "não achei a pasta do usuário".to_owned())
}

#[cfg(not(windows))]
use arquivo as sistema;

/// Windows: a chave `Run` do usuário no registro.
#[cfg(windows)]
mod sistema {
    use windows_registry::CURRENT_USER;

    use super::NOME;

    /// Chaves do registro, abaixo de `HKEY_CURRENT_USER`.
    pub struct Lugar {
        /// Programas que abrem ao entrar no sistema.
        pub run: &'static str,
        /// Onde o Gerenciador de Tarefas anota os que a pessoa desligou.
        pub aprovado: &'static str,
        /// Nome do valor nas duas chaves.
        pub nome: &'static str,
    }

    impl Lugar {
        /// As chaves de verdade do Windows.
        pub const DO_USUARIO: Self = Self {
            run: r"Software\Microsoft\Windows\CurrentVersion\Run",
            aprovado: r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
            nome: NOME,
        };
    }

    /// Erro do Windows para "não existe" (`ERROR_FILE_NOT_FOUND`).
    const NAO_EXISTE: u32 = 0x8007_0002;

    fn nao_existe(erro: &windows_registry::Result<()>) -> bool {
        erro.as_ref()
            .is_err_and(|e| e.code().0.cast_unsigned() == NAO_EXISTE)
    }

    pub fn ligado(lugar: &Lugar) -> Result<bool, String> {
        let registrado = CURRENT_USER
            .open(lugar.run)
            .and_then(|run| run.get_string(lugar.nome))
            .is_ok();
        // O Gerenciador de Tarefas desliga sem apagar: grava um valor binário
        // cujo primeiro byte é ímpar.
        let desligado_pelo_windows = CURRENT_USER
            .open(lugar.aprovado)
            .and_then(|chave| chave.get_bytes(lugar.nome))
            .is_ok_and(|bytes| bytes.first().is_some_and(|b| b % 2 == 1));
        Ok(registrado && !desligado_pelo_windows)
    }

    pub fn ligar(lugar: &Lugar, programa: &str) -> Result<(), String> {
        let comando = format!("\"{programa}\"");
        let run = CURRENT_USER
            .create(lugar.run)
            .map_err(|e| format!("registro (Run): {e}"))?;
        if run.get_string(lugar.nome).ok().as_deref() != Some(comando.as_str()) {
            run.set_string(lugar.nome, &comando)
                .map_err(|e| format!("registro (Run): {e}"))?;
        }
        // Desfaz um "desligado" do Gerenciador de Tarefas, se houver.
        if let Ok(aprovado) = CURRENT_USER.options().read().write().open(lugar.aprovado) {
            let removido = aprovado.remove_value(lugar.nome);
            if removido.is_err() && !nao_existe(&removido) {
                return removido.map_err(|e| format!("registro (StartupApproved): {e}"));
            }
        }
        Ok(())
    }

    pub fn desligar(lugar: &Lugar) -> Result<(), String> {
        let Ok(run) = CURRENT_USER.options().read().write().open(lugar.run) else {
            return Ok(());
        };
        let removido = run.remove_value(lugar.nome);
        if nao_existe(&removido) {
            return Ok(());
        }
        removido.map_err(|e| format!("registro (Run): {e}"))
    }
}

/// Linux e macOS: um arquivo numa pasta que o sistema lê ao entrar.
#[cfg(any(not(windows), test))]
mod arquivo {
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
#[cfg(any(not(windows), test))]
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
#[cfg(any(not(windows), test))]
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

#[cfg(test)]
mod testes {
    use super::*;

    /// Pasta temporária só deste teste, apagada no fim.
    struct Pasta(PathBuf);

    impl Pasta {
        fn nova(nome: &str) -> Self {
            let pasta =
                std::env::temp_dir().join(format!("dsr-teste-{nome}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&pasta);
            fs::create_dir_all(&pasta).expect("pasta temporária");
            Self(pasta)
        }
    }

    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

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

    /// Chaves de teste, abaixo de `HKEY_CURRENT_USER\Software`, fora das de
    /// verdade do Windows. Cada teste usa a sua, porque os testes rodam em
    /// paralelo; a chave é apagada antes e depois.
    #[cfg(windows)]
    struct ChavesDeTeste {
        raiz: &'static str,
        lugar: sistema::Lugar,
    }

    #[cfg(windows)]
    impl ChavesDeTeste {
        fn novas(raiz: &'static str, run: &'static str, aprovado: &'static str) -> Self {
            let _ = windows_registry::CURRENT_USER.remove_tree(raiz);
            Self {
                raiz,
                lugar: sistema::Lugar {
                    run,
                    aprovado,
                    nome: "DSR",
                },
            }
        }

        fn valor(&self) -> String {
            windows_registry::CURRENT_USER
                .open(self.lugar.run)
                .and_then(|k| k.get_string(self.lugar.nome))
                .expect("valor no registro")
        }
    }

    #[cfg(windows)]
    impl Drop for ChavesDeTeste {
        fn drop(&mut self) {
            let _ = windows_registry::CURRENT_USER.remove_tree(self.raiz);
        }
    }

    #[cfg(windows)]
    #[test]
    fn registro_liga_desliga_e_respeita_o_gerenciador_de_tarefas() {
        use windows_registry::{CURRENT_USER, Type};
        let chaves = ChavesDeTeste::novas(
            r"Software\DSR-teste-registro",
            r"Software\DSR-teste-registro\Run",
            r"Software\DSR-teste-registro\StartupApproved",
        );
        let lugar = &chaves.lugar;

        assert_eq!(sistema::ligado(lugar), Ok(false));
        sistema::ligar(lugar, r"C:\Program Files\DSR\dsr.exe").expect("ligar");
        assert_eq!(sistema::ligado(lugar), Ok(true));
        assert_eq!(chaves.valor(), r#""C:\Program Files\DSR\dsr.exe""#);

        // Desligado pelo Gerenciador de Tarefas: primeiro byte ímpar.
        let aprovado = CURRENT_USER.create(lugar.aprovado).expect("chave");
        let mut desligado = [0u8; 12];
        desligado[0] = 3;
        aprovado
            .set_bytes(lugar.nome, Type::Bytes, &desligado)
            .expect("anotar");
        assert_eq!(sistema::ligado(lugar), Ok(false));
        // Ligar pelo aplicativo desfaz a anotação.
        sistema::ligar(lugar, r"C:\outro\dsr.exe").expect("religar");
        assert_eq!(sistema::ligado(lugar), Ok(true));

        sistema::desligar(lugar).expect("desligar");
        sistema::desligar(lugar).expect("desligar de novo");
        assert_eq!(sistema::ligado(lugar), Ok(false));
    }

    #[cfg(windows)]
    #[test]
    fn o_nome_antigo_entrega_a_pasta_e_a_entrada_ao_novo() {
        let pasta = Pasta::nova("nome-antigo");
        let (antiga, nova) = (pasta.0.join(NOME_ANTIGO), pasta.0.join(NOME));
        fs::create_dir_all(&antiga).expect("pasta antiga");
        fs::write(antiga.join("ajustes.txt"), "tema = Escuro\n").expect("ajustes");
        let chaves = ChavesDeTeste::novas(
            r"Software\DSR-teste-nome-antigo",
            r"Software\DSR-teste-nome-antigo\Run",
            r"Software\DSR-teste-nome-antigo\StartupApproved",
        );
        let novo = &chaves.lugar;
        let antigo = &sistema::Lugar {
            run: novo.run,
            aprovado: novo.aprovado,
            nome: NOME_ANTIGO,
        };

        // Ligado com o nome antigo: a pasta muda de nome, a entrada nova fica
        // ligada e a antiga some.
        sistema::ligar(antigo, r"C:\a\ps5-revenge.exe").expect("ligar o antigo");
        trazer_com(&antiga, &nova, antigo, novo, r"C:\b\dsr.exe").expect("trazer");
        assert!(!antiga.exists());
        assert_eq!(
            fs::read_to_string(nova.join("ajustes.txt")).expect("ajustes"),
            "tema = Escuro\n"
        );
        assert_eq!(sistema::ligado(antigo), Ok(false));
        assert_eq!(chaves.valor(), r#""C:\b\dsr.exe""#);

        // Sem nada do nome antigo, nada muda.
        trazer_com(&antiga, &nova, antigo, novo, r"C:\c\dsr.exe").expect("trazer de novo");
        assert_eq!(chaves.valor(), r#""C:\b\dsr.exe""#);

        // Desligado com o nome antigo: a entrada nova não é ligada. E a pasta
        // nova, que já existe, não é trocada pela antiga.
        sistema::desligar(novo).expect("desligar");
        fs::create_dir_all(&antiga).expect("pasta antiga");
        trazer_com(&antiga, &nova, antigo, novo, r"C:\b\dsr.exe").expect("trazer");
        assert!(antiga.exists());
        assert!(nova.join("ajustes.txt").exists());
        assert_eq!(sistema::ligado(novo), Ok(false));
    }

    #[cfg(windows)]
    #[test]
    fn a_primeira_abertura_liga_e_as_outras_respeitam_a_escolha() {
        let pasta = Pasta::nova("marca");
        let marca = pasta.0.join("config").join(MARCA);
        let chaves = ChavesDeTeste::novas(
            r"Software\DSR-teste-marca",
            r"Software\DSR-teste-marca\Run",
            r"Software\DSR-teste-marca\StartupApproved",
        );
        let lugar = &chaves.lugar;

        // Primeira vez: liga e deixa a marca.
        assert_eq!(preparar_com(&marca, lugar, r"C:\a\dsr.exe"), Ok(true));
        assert!(marca.exists());
        // A pessoa desligou: as próximas aberturas não religam.
        sistema::desligar(lugar).expect("desligar");
        assert_eq!(preparar_com(&marca, lugar, r"C:\a\dsr.exe"), Ok(false));
        assert_eq!(sistema::ligado(lugar), Ok(false));
        // Ligado, e o programa mudou de lugar: a entrada acompanha.
        sistema::ligar(lugar, r"C:\a\dsr.exe").expect("ligar");
        assert_eq!(preparar_com(&marca, lugar, r"C:\b\dsr.exe"), Ok(true));
        assert_eq!(chaves.valor(), r#""C:\b\dsr.exe""#);
        // Sem a marca, volta a ser a primeira vez.
        fs::remove_file(&marca).expect("apagar a marca");
        sistema::desligar(lugar).expect("desligar");
        assert_eq!(preparar_com(&marca, lugar, r"C:\a\dsr.exe"), Ok(true));
    }
}
