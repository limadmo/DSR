//! Escolhas da pessoa que valem entre aberturas.
//!
//! Cada escolha é um arquivo de marca, vazio, na pasta de configuração do
//! aplicativo (a mesma do [`crate::inicio`]): existir ou não é a escolha.
//! Sem a pasta, ou sem a marca, vale o padrão.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// Marca de "fechar a janela encerra o aplicativo". Sem ela, fechar deixa o
/// aplicativo na bandeja, que é o padrão (issue 19).
const FECHAR_ENCERRA: &str = "fechar-encerra";

/// Fechar a janela deixa o aplicativo na bandeja?
pub fn manter_na_bandeja() -> bool {
    match crate::inicio::pasta_de_configuracao() {
        Ok(pasta) => !pasta.join(FECHAR_ENCERRA).exists(),
        Err(_) => true,
    }
}

/// Guarda se fechar a janela deixa o aplicativo na bandeja.
///
/// # Errors
///
/// Não se achou a pasta de configuração, ou o sistema não deixou gravar ou
/// apagar a marca.
pub fn escolher_manter_na_bandeja(manter: bool) -> Result<(), String> {
    let pasta = crate::inicio::pasta_de_configuracao()?;
    marcar(&pasta, FECHAR_ENCERRA, !manter)
}

/// Cria (`ligada`) ou apaga a marca `nome` em `pasta`. Fazer de novo o que
/// já está feito não é erro.
fn marcar(pasta: &Path, nome: &str, ligada: bool) -> Result<(), String> {
    let arquivo = pasta.join(nome);
    if ligada {
        fs::create_dir_all(pasta).map_err(|e| format!("não deu para criar a pasta: {e}"))?;
        fs::write(&arquivo, b"").map_err(|e| format!("não deu para gravar a escolha: {e}"))
    } else {
        match fs::remove_file(&arquivo) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("não deu para apagar a escolha: {e}")),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::path::PathBuf;

    /// Pasta temporária só deste teste, apagada no fim.
    struct PastaDeTeste(PathBuf);

    impl Drop for PastaDeTeste {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_marca_liga_desliga_e_repetir_nao_e_erro() {
        let pasta = PastaDeTeste(
            std::env::temp_dir().join(format!("ps5-revenge-teste-marca-{}", std::process::id())),
        );
        let arquivo = pasta.0.join(FECHAR_ENCERRA);
        // A pasta ainda não existe: marcar cria.
        assert_eq!(marcar(&pasta.0, FECHAR_ENCERRA, true), Ok(()));
        assert!(arquivo.exists());
        assert_eq!(marcar(&pasta.0, FECHAR_ENCERRA, true), Ok(()));
        assert_eq!(marcar(&pasta.0, FECHAR_ENCERRA, false), Ok(()));
        assert!(!arquivo.exists());
        assert_eq!(marcar(&pasta.0, FECHAR_ENCERRA, false), Ok(()));
    }
}
