//! O arquivo das cenas, na pasta de configuração.

use std::fs;
use std::path::Path;

use super::cenas::{ARQUIVO, Cenas};

/// Marca de que este computador já teve uma TV ligada nele.
const TV_VISTA: &str = "tv-vista";

/// Este computador já teve uma TV?
pub fn tv_vista(pasta: &Path) -> bool {
    pasta.join(TV_VISTA).exists()
}

/// Anota que este computador já teve uma TV.
pub fn marcar_a_tv(pasta: &Path) {
    // Sem a marca, a tela só volta a esconder as cenas da TV com ela longe.
    let _ = fs::create_dir_all(pasta).and_then(|()| fs::write(pasta.join(TV_VISTA), ""));
}

/// As cenas guardadas. `None` se nunca foram, ou se o arquivo não se lê.
pub fn ler(pasta: &Path) -> Option<Cenas> {
    Cenas::de_texto(&fs::read_to_string(pasta.join(ARQUIVO)).ok()?)
}

/// Grava as cenas. O arquivo antigo só sai quando o novo está inteiro.
///
/// # Errors
///
/// O sistema não deixou gravar.
pub fn gravar(pasta: &Path, cenas: &Cenas) -> std::io::Result<()> {
    fs::create_dir_all(pasta)?;
    let provisorio = pasta.join(format!("{ARQUIVO}.novo"));
    fs::write(&provisorio, cenas.para_texto())?;
    fs::rename(&provisorio, pasta.join(ARQUIVO))
}
