//! Começar junto com o sistema, no Windows: o valor `DSR` na chave `Run` do
//! usuário, no registro. Se a pessoa desligar pelo Gerenciador de Tarefas, o
//! Windows anota isso em `StartupApproved` sem apagar o valor.
//!
//! A regra (ligar na primeira vez, acompanhar o programa que mudou de lugar,
//! trazer do nome antigo) fica em [`crate::inicio`].

use std::path::PathBuf;

use windows_registry::CURRENT_USER;

use crate::idioma::{com, t};

/// Nome da entrada no sistema.
const NOME: &str = "DSR";
/// Nome que o aplicativo teve até a issue 48. Só no Windows ele chegou a ser
/// instalado com esse nome, então só lá há o que trazer dele.
const NOME_ANTIGO: &str = "PS5-REVENGE";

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

/// Pasta onde o aplicativo guarda o que é dele: `%APPDATA%\DSR`.
pub fn pasta_de_configuracao() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("DSR"))
}

/// Onde fica a entrada no sistema.
pub fn lugar() -> Option<Lugar> {
    Some(Lugar::DO_USUARIO)
}

/// O nome antigo do aplicativo (issue 48), que é também o nome da pasta de
/// configuração antiga, e o lugar da entrada com esse nome.
pub fn nome_antigo() -> Option<(&'static str, Lugar)> {
    Some((
        NOME_ANTIGO,
        Lugar {
            nome: NOME_ANTIGO,
            ..Lugar::DO_USUARIO
        },
    ))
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
        .map_err(|e| com(t().erro_registro_run, &[&e]))?;
    if run.get_string(lugar.nome).ok().as_deref() != Some(comando.as_str()) {
        run.set_string(lugar.nome, &comando)
            .map_err(|e| com(t().erro_registro_run, &[&e]))?;
    }
    // Desfaz um "desligado" do Gerenciador de Tarefas, se houver.
    if let Ok(aprovado) = CURRENT_USER.options().read().write().open(lugar.aprovado) {
        let removido = aprovado.remove_value(lugar.nome);
        if removido.is_err() && !nao_existe(&removido) {
            return removido.map_err(|e| com(t().erro_registro_aprovado, &[&e]));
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
    removido.map_err(|e| com(t().erro_registro_run, &[&e]))
}

#[cfg(test)]
mod testes {
    use std::fs;

    use super::*;
    use crate::inicio::{MARCA, preparar_com, trazer_com};
    use crate::sistema::testes::Pasta;

    /// Chaves de teste, abaixo de `HKEY_CURRENT_USER\Software`, fora das de
    /// verdade do Windows. Cada teste usa a sua, porque os testes rodam em
    /// paralelo; a chave é apagada antes e depois.
    struct ChavesDeTeste {
        raiz: &'static str,
        lugar: Lugar,
    }

    impl ChavesDeTeste {
        fn novas(raiz: &'static str, run: &'static str, aprovado: &'static str) -> Self {
            let _ = windows_registry::CURRENT_USER.remove_tree(raiz);
            Self {
                raiz,
                lugar: Lugar {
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

    impl Drop for ChavesDeTeste {
        fn drop(&mut self) {
            let _ = windows_registry::CURRENT_USER.remove_tree(self.raiz);
        }
    }

    #[test]
    fn registro_liga_desliga_e_respeita_o_gerenciador_de_tarefas() {
        use windows_registry::{CURRENT_USER, Type};
        let chaves = ChavesDeTeste::novas(
            r"Software\DSR-teste-registro",
            r"Software\DSR-teste-registro\Run",
            r"Software\DSR-teste-registro\StartupApproved",
        );
        let lugar = &chaves.lugar;

        assert_eq!(ligado(lugar), Ok(false));
        ligar(lugar, r"C:\Program Files\DSR\dsr.exe").expect("ligar");
        assert_eq!(ligado(lugar), Ok(true));
        assert_eq!(chaves.valor(), r#""C:\Program Files\DSR\dsr.exe""#);

        // Desligado pelo Gerenciador de Tarefas: primeiro byte ímpar.
        let aprovado = CURRENT_USER.create(lugar.aprovado).expect("chave");
        let mut desligado = [0u8; 12];
        desligado[0] = 3;
        aprovado
            .set_bytes(lugar.nome, Type::Bytes, &desligado)
            .expect("anotar");
        assert_eq!(ligado(lugar), Ok(false));
        // Ligar pelo aplicativo desfaz a anotação.
        ligar(lugar, r"C:\outro\dsr.exe").expect("religar");
        assert_eq!(ligado(lugar), Ok(true));

        desligar(lugar).expect("desligar");
        desligar(lugar).expect("desligar de novo");
        assert_eq!(ligado(lugar), Ok(false));
    }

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
        let antigo = &Lugar {
            run: novo.run,
            aprovado: novo.aprovado,
            nome: NOME_ANTIGO,
        };

        // Ligado com o nome antigo: a pasta muda de nome, a entrada nova fica
        // ligada e a antiga some.
        ligar(antigo, r"C:\a\ps5-revenge.exe").expect("ligar o antigo");
        trazer_com(&antiga, &nova, antigo, novo, r"C:\b\dsr.exe").expect("trazer");
        assert!(!antiga.exists());
        assert_eq!(
            fs::read_to_string(nova.join("ajustes.txt")).expect("ajustes"),
            "tema = Escuro\n"
        );
        assert_eq!(ligado(antigo), Ok(false));
        assert_eq!(chaves.valor(), r#""C:\b\dsr.exe""#);

        // Sem nada do nome antigo, nada muda.
        trazer_com(&antiga, &nova, antigo, novo, r"C:\c\dsr.exe").expect("trazer de novo");
        assert_eq!(chaves.valor(), r#""C:\b\dsr.exe""#);

        // Desligado com o nome antigo: a entrada nova não é ligada. E a pasta
        // nova, que já existe, não é trocada pela antiga.
        desligar(novo).expect("desligar");
        fs::create_dir_all(&antiga).expect("pasta antiga");
        trazer_com(&antiga, &nova, antigo, novo, r"C:\b\dsr.exe").expect("trazer");
        assert!(antiga.exists());
        assert!(nova.join("ajustes.txt").exists());
        assert_eq!(ligado(novo), Ok(false));
    }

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
        desligar(lugar).expect("desligar");
        assert_eq!(preparar_com(&marca, lugar, r"C:\a\dsr.exe"), Ok(false));
        assert_eq!(ligado(lugar), Ok(false));
        // Ligado, e o programa mudou de lugar: a entrada acompanha.
        ligar(lugar, r"C:\a\dsr.exe").expect("ligar");
        assert_eq!(preparar_com(&marca, lugar, r"C:\b\dsr.exe"), Ok(true));
        assert_eq!(chaves.valor(), r#""C:\b\dsr.exe""#);
        // Sem a marca, volta a ser a primeira vez.
        fs::remove_file(&marca).expect("apagar a marca");
        desligar(lugar).expect("desligar");
        assert_eq!(preparar_com(&marca, lugar, r"C:\a\dsr.exe"), Ok(true));
    }
}
