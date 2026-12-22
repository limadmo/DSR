//! Os textos do aplicativo, em mais de um idioma (issue 62).
//!
//! Por enquanto são dois: inglês, que é o padrão, e português. A pessoa
//! escolhe o idioma na tela Sistema, e a escolha fica guardada no
//! `config.ini`. Sem escolha, vale o automático: o idioma do sistema, se o
//! aplicativo o tem, em qualquer variante (`pt`, `pt-BR`, `pt-PT`); senão, o
//! inglês. O argumento `--idioma=en` ou `--idioma=pt` passa por cima de tudo
//! nesta abertura, para testar.
//!
//! Para pôr um idioma novo: um valor em [`Idioma`] (com o código, o nome e
//! os textos) e a entrada em [`Idioma::TODOS`]. A detecção pelo sistema, o
//! `config.ini` e a lista da tela saem dessa lista sozinhos.
//!
//! Todo texto que a pessoa lê fica em [`Textos`], com um valor por idioma
//! ([`en`] e [`pt`]). Faltar um texto num idioma não compila. O código pede o
//! texto com [`t`]: `t().sair`. O texto com valores no meio leva `{}` em cada
//! lugar, e [`com`] os preenche na ordem.
//!
//! O residente e a interface são processos do mesmo programa e descobrem o
//! idioma do mesmo jeito. A escolha da tela vai ao residente com os outros
//! ajustes, e a bandeja troca de idioma na hora.

mod en;
mod pt;
mod textos;

use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

pub use textos::Textos;

/// Os idiomas do aplicativo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Idioma {
    /// Inglês: o padrão.
    #[default]
    Ingles,
    /// Português, de qualquer país.
    Portugues,
}

impl Idioma {
    /// Todos os idiomas.
    pub const TODOS: [Self; 2] = [Self::Ingles, Self::Portugues];

    /// O código da língua, como o sistema a chama e como ela fica no
    /// `config.ini`.
    pub const fn codigo(self) -> &'static str {
        match self {
            Self::Ingles => "en",
            Self::Portugues => "pt",
        }
    }

    /// O nome do idioma, escrito nele mesmo: é assim que aparece na lista,
    /// seja qual for o idioma da tela.
    pub const fn nome(self) -> &'static str {
        match self {
            Self::Ingles => "English",
            Self::Portugues => "Português",
        }
    }

    /// O idioma de um código, se o aplicativo o tem.
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        Self::TODOS
            .into_iter()
            .find(|idioma| idioma.codigo().eq_ignore_ascii_case(codigo.trim()))
    }

    /// O idioma de uma etiqueta do sistema, como `pt-BR`, `pt_PT.UTF-8` ou
    /// `en-US`. Só a língua conta: o país e o resto são ignorados. Língua
    /// que o aplicativo não tem vira o padrão, o inglês.
    pub fn da_etiqueta(etiqueta: &str) -> Self {
        let lingua = etiqueta
            .trim()
            .split(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or_default();
        Self::do_codigo(lingua).unwrap_or_default()
    }

    /// Os textos deste idioma.
    pub const fn textos(self) -> &'static Textos {
        match self {
            Self::Ingles => &en::EN,
            Self::Portugues => &pt::PT,
        }
    }
}

/// O idioma do argumento `--idioma=`, que vale por cima de tudo nesta
/// abertura.
static DO_ARGUMENTO: OnceLock<Option<Idioma>> = OnceLock::new();

/// A escolha da pessoa: zero é o automático, e os outros são a posição em
/// [`Idioma::TODOS`] mais um.
static DA_PESSOA: AtomicUsize = AtomicUsize::new(0);

/// O idioma do sistema, visto uma vez por processo.
static DO_SISTEMA: OnceLock<Idioma> = OnceLock::new();

/// Guarda o idioma do argumento `--idioma=`, se veio. Roda ao abrir, antes
/// do primeiro texto.
pub fn escolher(argumentos: &[String]) {
    let pedido = argumentos
        .iter()
        .find_map(|a| a.strip_prefix("--idioma="))
        .map(Idioma::da_etiqueta);
    let _ = DO_ARGUMENTO.set(pedido);
}

/// Passa a usar a escolha da pessoa: um idioma, ou `None` para o automático,
/// que segue o sistema. Vale na hora para todo texto pedido depois.
pub fn usar(escolha: Option<Idioma>) {
    let posicao = escolha
        .and_then(|idioma| Idioma::TODOS.iter().position(|i| *i == idioma))
        .map_or(0, |posicao| posicao + 1);
    DA_PESSOA.store(posicao, Ordering::Relaxed);
}

/// O idioma em uso.
pub fn atual() -> Idioma {
    // Nos testes o idioma não depende da máquina: vale o português, em que
    // os testes conferem os textos.
    if cfg!(test) {
        return Idioma::Portugues;
    }
    if let Some(Some(idioma)) = DO_ARGUMENTO.get() {
        return *idioma;
    }
    DA_PESSOA
        .load(Ordering::Relaxed)
        .checked_sub(1)
        .and_then(|posicao| Idioma::TODOS.get(posicao).copied())
        .unwrap_or_else(|| *DO_SISTEMA.get_or_init(do_sistema))
}

/// Os textos do idioma em uso.
pub fn t() -> &'static Textos {
    atual().textos()
}

/// O idioma do sistema: o primeiro da lista de idiomas da pessoa. No Windows
/// e no macOS é o idioma de exibição; no Linux, o das variáveis de ambiente.
/// Sem resposta do sistema, vale o inglês.
fn do_sistema() -> Idioma {
    sys_locale::get_locale().map_or(Idioma::Ingles, |etiqueta| Idioma::da_etiqueta(&etiqueta))
}

/// Preenche os `{}` de `modelo` com `valores`, na ordem. Valor que sobra é
/// ignorado, e `{}` sem valor fica vazio.
pub fn com(modelo: &str, valores: &[&dyn Display]) -> String {
    let mut texto = String::with_capacity(modelo.len() + 16 * valores.len());
    let mut valores = valores.iter();
    let mut resto = modelo;
    while let Some((antes, depois)) = resto.split_once("{}") {
        texto.push_str(antes);
        if let Some(valor) = valores.next() {
            texto.push_str(&valor.to_string());
        }
        resto = depois;
    }
    texto.push_str(resto);
    texto
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn qualquer_portugues_e_portugues_e_o_resto_e_ingles() {
        for etiqueta in [
            "pt",
            "pt-BR",
            "pt-PT",
            "pt_BR",
            "pt_BR.UTF-8",
            "PT-br",
            "pt-AO",
            " pt-BR ",
        ] {
            assert_eq!(
                Idioma::da_etiqueta(etiqueta),
                Idioma::Portugues,
                "{etiqueta}"
            );
        }
        for etiqueta in [
            "en", "en-US", "es-ES", "fr", "de-DE", "ja-JP", "", "C", "POSIX", "ptx", "p", "x-pt",
        ] {
            assert_eq!(Idioma::da_etiqueta(etiqueta), Idioma::Ingles, "{etiqueta}");
        }
    }

    #[test]
    fn todo_idioma_tem_codigo_e_nome_so_seus() {
        for idioma in Idioma::TODOS {
            assert_eq!(Idioma::do_codigo(idioma.codigo()), Some(idioma));
            assert_eq!(Idioma::da_etiqueta(idioma.codigo()), idioma);
            assert!(!idioma.nome().is_empty());
            // "auto" é o automático no `config.ini`.
            assert_ne!(idioma.codigo(), "auto");
            for outro in Idioma::TODOS {
                if outro != idioma {
                    assert_ne!(outro.codigo(), idioma.codigo());
                    assert_ne!(outro.nome(), idioma.nome());
                }
            }
        }
        assert_eq!(Idioma::do_codigo("xx"), None);
    }

    #[test]
    fn o_padrao_e_o_ingles() {
        assert_eq!(Idioma::default(), Idioma::Ingles);
    }

    #[test]
    fn os_valores_entram_na_ordem() {
        assert_eq!(com("sem nada", &[]), "sem nada");
        assert_eq!(com("{}%", &[&50]), "50%");
        assert_eq!(com("{} e {}", &[&"a", &2]), "a e 2");
        assert_eq!(com("{} e {}", &[&"a"]), "a e ");
        assert_eq!(com("{}", &[&"a", &"b"]), "a");
    }

    #[test]
    fn nenhum_texto_falta_e_os_valores_batem_entre_os_idiomas() {
        let ingles = Idioma::Ingles.textos().todos();
        for idioma in Idioma::TODOS {
            let textos = idioma.textos().todos();
            assert_eq!(textos.len(), ingles.len());
            for ((nome, texto), (_, em_ingles)) in textos.iter().zip(&ingles) {
                assert!(!texto.trim().is_empty(), "{idioma:?}: {nome} vazio");
                assert_eq!(
                    texto.matches("{}").count(),
                    em_ingles.matches("{}").count(),
                    "{idioma:?}: {nome} com outra quantidade de valores"
                );
            }
        }
    }

    #[test]
    fn os_idiomas_nao_sao_copia_um_do_outro() {
        let ingles = Idioma::Ingles.textos().todos();
        let portugues = Idioma::Portugues.textos().todos();
        let diferentes = ingles
            .iter()
            .zip(&portugues)
            .filter(|((_, a), (_, b))| a != b)
            .count();
        // Nomes próprios e siglas são iguais nos dois; o resto, não.
        assert!(diferentes * 10 >= ingles.len() * 8);
    }
}
