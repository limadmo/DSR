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
//! Aqui fica só a regra, igual nos três. Onde cada sistema guarda a entrada,
//! a pasta de configuração e o nome antigo vêm de [`crate::sistema::inicio`].
//!
//! O sistema abre o programa sem argumentos, então ele começa escondido na
//! bandeja. Para saber se é a primeira vez, fica um arquivo de marca na pasta
//! de configuração do aplicativo.

use std::fs;
use std::path::{Path, PathBuf};

use crate::sistema::inicio as sistema;

/// Arquivo que marca que o padrão "ligado" já foi aplicado uma vez.
pub(crate) const MARCA: &str = "inicio-com-o-sistema";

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
    if let Some((nome_antigo, antigo)) = sistema::nome_antigo() {
        let nova = pasta_de_configuracao()?;
        let antiga = nova.with_file_name(nome_antigo);
        trazer_com(&antiga, &nova, &antigo, &lugar()?, &programa()?)?;
    }
    Ok(())
}

pub(crate) fn trazer_com(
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

pub(crate) fn preparar_com(
    marca: &Path,
    lugar: &sistema::Lugar,
    programa: &str,
) -> Result<bool, String> {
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

/// Pasta onde o aplicativo guarda o que é dele.
pub(crate) fn pasta_de_configuracao() -> Result<PathBuf, String> {
    sistema::pasta_de_configuracao()
        .ok_or_else(|| "não achei a pasta de configuração do usuário".to_owned())
}

/// Onde fica a entrada no sistema.
fn lugar() -> Result<sistema::Lugar, String> {
    sistema::lugar().ok_or_else(|| "não achei a pasta do usuário".to_owned())
}
