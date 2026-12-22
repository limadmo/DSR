//! Escolhas da pessoa que valem entre aberturas.
//!
//! Cada escolha é um arquivo de marca, vazio, na pasta de configuração do
//! aplicativo (a mesma do [`crate::inicio`]): existir ou não é a escolha.
//! Sem a pasta, ou sem a marca, vale o padrão.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use crate::idioma::{com, t};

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

/// Marcas do tamanho das coisas na janela (issue 56). Sem nenhuma, a janela
/// decide pelo próprio tamanho.
const MODO_TV: &str = "modo-tv";
const MODO_MESA: &str = "modo-mesa";

/// De que distância a janela é usada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Modo {
    /// A janela decide pelo tamanho: grande, amplia; pequena, fica compacta.
    #[default]
    Automatico,
    /// Do sofá: tudo maior, em qualquer tamanho de janela.
    Tv,
    /// Na mesa: compacto, em qualquer tamanho de janela.
    Mesa,
}

impl Modo {
    /// Todos, na ordem da tela.
    pub const TODOS: [Self; 3] = [Self::Automatico, Self::Tv, Self::Mesa];

    /// Nome na tela.
    pub fn nome(self) -> &'static str {
        let t = t();
        match self {
            Self::Automatico => t.modo_automatico,
            // Os nomes dizem o tamanho, e não o lugar (dono, 21/12/2026).
            Self::Tv => t.modo_tv,
            Self::Mesa => t.modo_mesa,
        }
    }

    /// Frase curta sobre o modo.
    pub fn descricao(self) -> &'static str {
        let t = t();
        match self {
            Self::Automatico => t.modo_automatico_nota,
            Self::Tv => t.modo_tv_nota,
            Self::Mesa => t.modo_mesa_nota,
        }
    }
}

/// O modo guardado.
pub fn modo() -> Modo {
    crate::inicio::pasta_de_configuracao().map_or(Modo::Automatico, |pasta| modo_em(&pasta))
}

fn modo_em(pasta: &Path) -> Modo {
    if pasta.join(MODO_TV).exists() {
        Modo::Tv
    } else if pasta.join(MODO_MESA).exists() {
        Modo::Mesa
    } else {
        Modo::Automatico
    }
}

/// Guarda o modo.
///
/// # Errors
///
/// Não se achou a pasta de configuração, ou o sistema não deixou gravar ou
/// apagar a marca.
pub fn escolher_modo(modo: Modo) -> Result<(), String> {
    guardar_modo(&crate::inicio::pasta_de_configuracao()?, modo)
}

fn guardar_modo(pasta: &Path, modo: Modo) -> Result<(), String> {
    marcar(pasta, MODO_TV, modo == Modo::Tv)?;
    marcar(pasta, MODO_MESA, modo == Modo::Mesa)
}

/// Cria (`ligada`) ou apaga a marca `nome` em `pasta`. Fazer de novo o que
/// já está feito não é erro.
fn marcar(pasta: &Path, nome: &str, ligada: bool) -> Result<(), String> {
    let arquivo = pasta.join(nome);
    let t = t();
    if ligada {
        fs::create_dir_all(pasta).map_err(|e| com(t.erro_criar_pasta, &[&e]))?;
        fs::write(&arquivo, b"").map_err(|e| com(t.erro_gravar_escolha, &[&e]))
    } else {
        match fs::remove_file(&arquivo) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(com(t.erro_apagar_escolha, &[&e])),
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
    fn o_modo_guardado_volta_e_trocar_apaga_o_anterior() {
        let pasta = PastaDeTeste(
            std::env::temp_dir().join(format!("dsr-teste-modo-{}", std::process::id())),
        );
        assert_eq!(modo_em(&pasta.0), Modo::Automatico);
        for modo in [Modo::Tv, Modo::Mesa, Modo::Automatico, Modo::Tv] {
            assert_eq!(guardar_modo(&pasta.0, modo), Ok(()));
            assert_eq!(modo_em(&pasta.0), modo);
        }
        assert_eq!(guardar_modo(&pasta.0, Modo::Mesa), Ok(()));
        assert!(!pasta.0.join(MODO_TV).exists());
    }

    #[test]
    fn a_marca_liga_desliga_e_repetir_nao_e_erro() {
        let pasta = PastaDeTeste(
            std::env::temp_dir().join(format!("dsr-teste-marca-{}", std::process::id())),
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
