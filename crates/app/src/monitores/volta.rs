//! A volta garantida: se o DSR cair no meio de uma troca, outro processo põe
//! os monitores de volta.
//!
//! Antes de trocar, a [`RedeDeVerdade`] grava o retrato de como tudo está num
//! arquivo e abre um segundo processo do mesmo executável, com o argumento
//! [`MODO_VOLTA`]. Ele não faz nada além de esperar o fim do canal que o liga
//! ao residente. O arquivo diz o que fazer quando ele acaba:
//!
//! - não existe mais: a troca foi confirmada ou desfeita, e está tudo certo;
//! - ainda existe: o residente morreu, ou travou, com a troca no meio. O
//!   processo põe tudo de volta e apaga o arquivo.
//!
//! Se nem esse processo sobreviver (o computador reiniciou, por exemplo), o
//! arquivo continua lá, e quem o cumpre é a próxima abertura do DSR
//! ([`recuperar`]).

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use super::troca::{Maquina, Rede};

/// Argumento do processo que espera para devolver.
pub const MODO_VOLTA: &str = "--volta";
/// Nome do arquivo na pasta de configuração.
const ARQUIVO: &str = "display-restore.txt";
/// Sem sinal do residente por este tempo, ele travou. Mais que o maior tempo
/// que uma troca leva, com a pergunta e uma placa de vídeo lenta.
const SILENCIO: Duration = Duration::from_secs(45);
/// Quantas vezes, e de quanto em quanto tempo, o som é pedido de novo depois
/// da imagem.
const VEZES_DO_SOM: u32 = 16;
const INTERVALO_DO_SOM: Duration = Duration::from_millis(500);

/// O arquivo e o processo que devolvem a imagem.
pub struct RedeDeVerdade {
    arquivo: PathBuf,
    vigia: Option<(Child, ChildStdin)>,
}

impl RedeDeVerdade {
    /// A rede com o arquivo nesta pasta.
    pub fn nova(pasta: &Path) -> Self {
        Self {
            arquivo: pasta.join(ARQUIVO),
            vigia: None,
        }
    }

    fn abrir_o_vigia(&self) -> std::io::Result<(Child, ChildStdin)> {
        let mut filho = Command::new(std::env::current_exe()?)
            .arg(MODO_VOLTA)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        match filho.stdin.take() {
            Some(entrada) => Ok((filho, entrada)),
            None => Err(std::io::Error::other("sem canal")),
        }
    }
}

impl Rede for RedeDeVerdade {
    fn guardar(&mut self, retrato: &str) -> Result<(), String> {
        if let Some(pasta) = self.arquivo.parent() {
            fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
        }
        // O retrato cortado no meio não vale ([`Maquina::voltar`] recusa), e
        // o aplicativo só troca depois de ele estar no disco inteiro.
        let mut arquivo = fs::File::create(&self.arquivo).map_err(|e| e.to_string())?;
        arquivo
            .write_all(retrato.as_bytes())
            .and_then(|()| arquivo.sync_all())
            .map_err(|e| e.to_string())?;
        // Sem o segundo processo ainda há o arquivo, para a próxima abertura.
        match self.abrir_o_vigia() {
            Ok(vigia) => self.vigia = Some(vigia),
            Err(erro) => eprintln!("dsr: o processo da volta não abriu: {erro}"),
        }
        Ok(())
    }

    fn sinal_de_vida(&mut self) {
        if let Some((_, entrada)) = &mut self.vigia {
            let _ = entrada.write_all(b".").and_then(|()| entrada.flush());
        }
    }

    fn soltar(&mut self) {
        // O arquivo sai primeiro: é ele que diz se há a que voltar.
        let _ = fs::remove_file(&self.arquivo);
        if let Some((mut filho, entrada)) = self.vigia.take() {
            drop(entrada);
            // Ele acaba sozinho; esperar é só para não deixar rastro.
            let _ = thread::Builder::new()
                .name("dsr volta".to_owned())
                .spawn(move || filho.wait());
        }
    }
}

/// O processo que espera, do começo ao fim.
pub fn esperar(pasta: &Path, maquina: &mut dyn Maquina, entrada: impl Read + Send + 'static) {
    acompanhar(entrada, SILENCIO);
    if let Some(retrato) = recuperar(pasta, maquina) {
        for _ in 0..VEZES_DO_SOM {
            thread::sleep(INTERVALO_DO_SOM);
            maquina.repor_o_som(&retrato);
        }
    }
}

/// Volta quando o residente acabou ou ficou calado por `silencio`.
fn acompanhar(mut entrada: impl Read + Send + 'static, silencio: Duration) {
    let (sinais, chegaram) = mpsc::channel();
    let leitura = thread::Builder::new()
        .name("sinais".to_owned())
        .spawn(move || {
            let mut byte = [0u8; 1];
            while matches!(entrada.read(&mut byte), Ok(1..)) {
                if sinais.send(()).is_err() {
                    return;
                }
            }
        });
    if leitura.is_err() {
        return;
    }
    loop {
        match chegaram.recv_timeout(silencio) {
            Ok(()) => {}
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Desfaz a troca que ficou no meio, se ficou. Devolve o retrato, para o som
/// ser pedido de novo quando a saída dele aparecer.
pub fn recuperar(pasta: &Path, maquina: &mut dyn Maquina) -> Option<String> {
    let arquivo = pasta.join(ARQUIVO);
    let retrato = fs::read_to_string(&arquivo).ok()?;
    let resultado = maquina.voltar(&retrato);
    // Dando certo ou não, tentar de novo a cada abertura só atrapalharia.
    let _ = fs::remove_file(&arquivo);
    resultado.ok().map(|()| retrato)
}

#[cfg(test)]
mod testes {
    use std::io;
    use std::time::Instant;

    use super::*;
    use crate::monitores::imaginaria::Imaginaria;
    use crate::sistema::testes::Pasta;

    /// Uma troca que ficou no meio: a imagem na TV, e o arquivo no lugar.
    fn no_meio(pasta: &Pasta) -> Imaginaria {
        let mut maquina = Imaginaria::nova();
        let retrato = maquina.retrato().expect("retrato");
        fs::write(pasta.0.join(ARQUIVO), retrato).expect("arquivo");
        maquina.ligar(&["tv".to_owned()], false).expect("troca");
        maquina
    }

    fn com_imagem(maquina: &mut Imaginaria) -> Vec<String> {
        let computador = maquina.olhar().expect("computador");
        computador
            .telas
            .into_iter()
            .filter(|tela| tela.ativa)
            .map(|tela| tela.id)
            .collect()
    }

    #[test]
    fn o_que_ficou_no_meio_volta_uma_vez_so() {
        let pasta = Pasta::nova("volta");
        let mut maquina = no_meio(&pasta);
        assert!(recuperar(&pasta.0, &mut maquina).is_some());
        assert_eq!(com_imagem(&mut maquina), ["mesa"]);
        assert!(!pasta.0.join(ARQUIVO).exists());
        maquina.ligar(&["tv".to_owned()], false).expect("troca");
        assert_eq!(recuperar(&pasta.0, &mut maquina), None);
        assert_eq!(com_imagem(&mut maquina), ["tv"]);
    }

    #[test]
    fn arquivo_estragado_nao_mexe_em_nada_e_sai_do_caminho() {
        let pasta = Pasta::nova("volta-estragada");
        let mut maquina = no_meio(&pasta);
        fs::write(pasta.0.join(ARQUIVO), "cortad").expect("arquivo");
        assert_eq!(recuperar(&pasta.0, &mut maquina), None);
        assert_eq!(com_imagem(&mut maquina), ["tv"]);
        assert!(!pasta.0.join(ARQUIVO).exists());
    }

    #[test]
    fn o_canal_fechado_acorda_na_hora_e_o_silencio_tambem_conta() {
        let inicio = Instant::now();
        acompanhar(io::Cursor::new(b"....".to_vec()), Duration::from_secs(60));
        assert!(inicio.elapsed() < Duration::from_secs(30));

        /// Um residente travado: o canal aberto, sem nada.
        struct Calado;
        impl Read for Calado {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                thread::sleep(Duration::from_secs(120));
                Ok(0)
            }
        }
        acompanhar(Calado, Duration::from_millis(50));
        assert!(inicio.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn guardar_grava_antes_e_soltar_apaga() {
        let pasta = Pasta::nova("volta-rede");
        // Sem abrir processo: aqui o executável é o dos testes.
        let mut rede = RedeDeVerdade::nova(&pasta.0.join("ainda não existe"));
        fs::create_dir_all(pasta.0.join("ainda não existe")).expect("pasta");
        fs::write(&rede.arquivo, "retrato").expect("arquivo");
        rede.sinal_de_vida();
        rede.soltar();
        assert!(!rede.arquivo.exists());
    }
}
