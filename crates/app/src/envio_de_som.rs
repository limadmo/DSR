//! O envio dos quadros de som ao controle, numa thread só para isso.
//!
//! O Bluetooth faz pausas: a escrita de um quadro, que costuma levar menos de
//! um milissegundo, às vezes fica presa por 50 a 100. Se quem escreve é o
//! laço do serviço, ele para de recolher o som do jogo nesse tempo, a fila
//! esvazia e o controle recebe quadros de silêncio no meio da música
//! (issue 33). Aqui o laço só entrega o quadro e segue: quem espera é a
//! thread, e o que se juntou na pausa sai logo depois dela.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use crate::som_do_pc::Pronto;

/// Quadros à espera, no máximo: uns 170 ms. Numa pausa maior, os mais velhos
/// saem, para o som não ficar atrasado dali em diante.
const QUADROS_A_ESPERA: usize = 16;

/// Um quadro a mandar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Envio {
    /// O som, a háptica e o contador.
    pub quadro: Pronto,
    /// Mantém o microfone do controle ligado.
    pub microfone: bool,
}

/// O que o laço e a thread dividem.
#[derive(Debug, Default)]
struct Situacao {
    quadros: VecDeque<Envio>,
    /// Um quadro saiu da fila e a escrita dele ainda não voltou.
    escrevendo: bool,
    /// O laço não manda mais nada: a thread termina.
    fechado: bool,
    /// Por que a escrita falhou. A thread já terminou.
    falha: Option<String>,
}

#[derive(Debug, Default)]
struct Dividido {
    situacao: Mutex<Situacao>,
    mudou: Condvar,
}

impl Dividido {
    fn travar(&self) -> MutexGuard<'_, Situacao> {
        self.situacao.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A thread que manda os quadros. Ao ser largada, o que ainda esperava é
/// descartado.
#[derive(Debug)]
pub struct EnvioDeSom(Arc<Dividido>);

impl EnvioDeSom {
    /// Começa a thread. `escrever` manda um quadro ao controle e pode
    /// demorar.
    ///
    /// # Errors
    ///
    /// O sistema não criou a thread.
    pub fn comecar(
        mut escrever: impl FnMut(&Envio) -> Result<(), String> + Send + 'static,
    ) -> Result<Self, String> {
        let dividido = Arc::new(Dividido::default());
        let da_thread = Arc::clone(&dividido);
        thread::Builder::new()
            .name("envio-de-som".to_owned())
            .spawn(move || mandar_ate_fechar(&da_thread, &mut escrever))
            .map_err(|e| e.to_string())?;
        Ok(Self(dividido))
    }

    /// Entrega um quadro, sem esperar o envio.
    ///
    /// # Errors
    ///
    /// Uma escrita anterior falhou: este envio não serve mais.
    pub fn mandar(&self, envio: Envio) -> Result<(), String> {
        let mut situacao = self.0.travar();
        if let Some(falha) = &situacao.falha {
            return Err(falha.clone());
        }
        if situacao.quadros.len() >= QUADROS_A_ESPERA {
            situacao.quadros.pop_front();
        }
        situacao.quadros.push_back(envio);
        self.0.mudou.notify_all();
        Ok(())
    }

    /// Espera o que já foi entregue sair, até o `prazo`.
    pub fn esvaziar(&self, prazo: Duration) {
        let situacao = self.0.travar();
        drop(self.0.mudou.wait_timeout_while(situacao, prazo, |s| {
            s.falha.is_none() && (s.escrevendo || !s.quadros.is_empty())
        }));
    }
}

impl Drop for EnvioDeSom {
    fn drop(&mut self) {
        // Não espera a thread: a escrita dela pode estar presa numa pausa.
        self.0.travar().fechado = true;
        self.0.mudou.notify_all();
    }
}

fn mandar_ate_fechar(dividido: &Dividido, escrever: &mut impl FnMut(&Envio) -> Result<(), String>) {
    let mut situacao = dividido.travar();
    loop {
        if situacao.fechado {
            return;
        }
        let Some(envio) = situacao.quadros.pop_front() else {
            situacao = dividido
                .mudou
                .wait(situacao)
                .unwrap_or_else(PoisonError::into_inner);
            continue;
        };
        situacao.escrevendo = true;
        drop(situacao);
        let resultado = escrever(&envio);
        situacao = dividido.travar();
        situacao.escrevendo = false;
        if let Err(falha) = resultado {
            situacao.falha = Some(falha);
            situacao.quadros.clear();
        }
        dividido.mudou.notify_all();
        if situacao.falha.is_some() {
            return;
        }
    }
}

#[cfg(test)]
mod testes {
    use std::sync::mpsc;
    use std::time::Instant;

    use ds_nucleo::haptica::Quadro as QuadroDeHaptica;
    use ds_nucleo::som::BYTES_DO_QUADRO;

    use super::*;

    const PRAZO: Duration = Duration::from_secs(10);

    fn envio(contador: u8) -> Envio {
        Envio {
            quadro: Pronto {
                contador,
                som: [0; BYTES_DO_QUADRO],
                haptica: QuadroDeHaptica::silencio(),
            },
            microfone: false,
        }
    }

    #[test]
    fn uma_escrita_presa_nao_prende_quem_entrega_e_nada_se_perde() {
        let (saiu, saidas) = mpsc::channel();
        let (soltar, solta) = mpsc::channel::<()>();
        let mut presa = true;
        let som = EnvioDeSom::comecar(move |e| {
            if std::mem::take(&mut presa) {
                let _ = solta.recv_timeout(PRAZO);
            }
            saiu.send(e.quadro.contador).map_err(|e| e.to_string())
        })
        .unwrap();
        // Sete quadros são uma pausa de 75 ms. A escrita só solta depois que
        // todos foram entregues: se entregar esperasse, nada sairia.
        for contador in 0..7 {
            som.mandar(envio(contador)).unwrap();
        }
        assert!(saidas.try_recv().is_err());
        soltar.send(()).unwrap();
        som.esvaziar(PRAZO);
        assert_eq!(
            saidas.try_iter().collect::<Vec<_>>(),
            (0..7).collect::<Vec<_>>()
        );
    }

    #[test]
    fn numa_pausa_longa_saem_os_quadros_mais_novos() {
        let (saiu, saidas) = mpsc::channel();
        let (comecou, comeco) = mpsc::channel();
        let (soltar, solta) = mpsc::channel::<()>();
        let mut presa = true;
        let som = EnvioDeSom::comecar(move |e| {
            if std::mem::take(&mut presa) {
                let _ = comecou.send(());
                let _ = solta.recv_timeout(PRAZO);
            }
            saiu.send(e.quadro.contador).map_err(|e| e.to_string())
        })
        .unwrap();
        som.mandar(envio(0)).unwrap();
        comeco.recv_timeout(PRAZO).unwrap();
        for contador in 1..=40 {
            som.mandar(envio(contador)).unwrap();
        }
        soltar.send(()).unwrap();
        som.esvaziar(PRAZO);
        let sairam: Vec<u8> = saidas.try_iter().collect();
        assert_eq!(sairam.len(), 1 + QUADROS_A_ESPERA);
        assert_eq!(sairam.last(), Some(&40));
    }

    #[test]
    fn a_falha_da_escrita_volta_a_quem_entrega() {
        let som = EnvioDeSom::comecar(|_| Err("caiu".to_owned())).unwrap();
        som.mandar(envio(0)).unwrap();
        som.esvaziar(PRAZO);
        assert_eq!(som.mandar(envio(1)), Err("caiu".to_owned()));
    }

    #[test]
    fn largar_o_envio_termina_a_thread() {
        let (vivo, vida) = mpsc::channel::<()>();
        let som = EnvioDeSom::comecar(move |_| {
            let _ = &vivo;
            Ok(())
        })
        .unwrap();
        drop(som);
        let inicio = Instant::now();
        // O canal fecha quando a thread larga a ponta dela.
        assert_eq!(
            vida.recv_timeout(PRAZO),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
        assert!(inicio.elapsed() < PRAZO);
    }
}
