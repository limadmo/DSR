//! O computador de mentira do modo demonstração e dos testes: um monitor na
//! mesa, uma TV e três saídas de som. Trocar de cena nele não mexe em nada de
//! verdade.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::cenas::Modo;
use super::computador::{Computador, Saida, Tela};
use super::troca::{Maquina, Rede};

/// Quanto a saída de som da TV demora a aparecer depois da imagem.
const SOM_DA_TV: Duration = Duration::from_secs(2);

/// O que há no computador de mentira, e como ele se comporta.
#[derive(Debug, Clone, Default)]
pub struct Mundo {
    /// Como ele está.
    pub computador: Computador,
    /// O arranjo ficou gravado.
    pub firmado: bool,
    /// Quantas vezes a imagem foi trocada.
    pub ligadas: u32,
    /// O sistema recusa trocar a imagem.
    pub recusar_a_troca: bool,
    /// O sistema recusa voltar ao retrato.
    pub recusar_a_volta: bool,
    /// O som da TV aparece sozinho neste instante.
    som_da_tv_em: Option<Instant>,
    /// O som da TV aparece sozinho, como na vida.
    com_relogio: bool,
    retratos: HashMap<String, Computador>,
}

const fn modo(largura: u32, altura: u32, hz: u32) -> Modo {
    Modo {
        largura,
        altura,
        hz,
    }
}

const DA_MESA: [Modo; 4] = [
    modo(2560, 1440, 165),
    modo(2560, 1440, 60),
    modo(1920, 1080, 120),
    modo(1920, 1080, 60),
];
const DA_TV: [Modo; 5] = [
    modo(3840, 2160, 120),
    modo(3840, 2160, 60),
    modo(2560, 1440, 120),
    modo(1920, 1080, 120),
    modo(1920, 1080, 60),
];

impl Mundo {
    fn novo() -> Self {
        let tela = |id: &str, nome: &str, polegadas| Tela {
            id: id.to_owned(),
            nome: nome.to_owned(),
            polegadas: Some(polegadas),
            ..Tela::default()
        };
        let mut mundo = Self {
            computador: Computador {
                telas: vec![tela("mesa", "Monitor", 27), tela("tv", "TV", 65)],
                saidas: vec![
                    Saida {
                        id: "fone".to_owned(),
                        nome: "Headset".to_owned(),
                        do_monitor: None,
                    },
                    Saida {
                        id: "som da mesa".to_owned(),
                        nome: "Monitor (HDMI)".to_owned(),
                        do_monitor: Some("Monitor".to_owned()),
                    },
                ],
                saida_em_uso: Some("fone".to_owned()),
            },
            ..Self::default()
        };
        mundo.acender(&["mesa".to_owned()], false);
        mundo
    }

    fn acender(&mut self, telas: &[String], iguais: bool) {
        for tela in &mut self.computador.telas {
            let modos: &[Modo] = if tela.id == "tv" { &DA_TV } else { &DA_MESA };
            tela.ativa = telas.contains(&tela.id);
            tela.espelhada = tela.ativa && iguais;
            tela.modo = tela.ativa.then(|| modos[0]);
            tela.modos = if tela.ativa {
                modos.to_vec()
            } else {
                Vec::new()
            };
            tela.hdr = tela.ativa.then_some(false);
        }
        if telas.iter().any(|tela| tela == "tv") {
            self.som_da_tv_em = Some(Instant::now() + SOM_DA_TV);
        } else {
            self.som_da_tv_em = None;
            self.computador.saidas.retain(|s| s.id != "som da tv");
        }
        self.acertar_o_som();
    }

    /// Uma saída que some deixa de estar em uso.
    fn acertar_o_som(&mut self) {
        let saidas = &self.computador.saidas;
        let existe = |id: &String| saidas.iter().any(|saida| saida.id == *id);
        if !self.computador.saida_em_uso.as_ref().is_some_and(existe) {
            self.computador.saida_em_uso = saidas.first().map(|saida| saida.id.clone());
        }
    }

    /// A TV acesa mostra a saída de som dela.
    pub fn mostrar_o_som_da_tv(&mut self) {
        self.som_da_tv_em = None;
        self.computador.saidas.push(Saida {
            id: "som da tv".to_owned(),
            nome: "TV (HDMI)".to_owned(),
            do_monitor: Some("TV".to_owned()),
        });
    }

    fn acesa(&mut self, id: &str) -> Result<&mut Tela, String> {
        self.computador
            .telas
            .iter_mut()
            .find(|tela| tela.id == id && tela.ativa)
            .ok_or_else(|| format!("{id} sem imagem"))
    }
}

/// O computador de mentira.
#[derive(Debug)]
pub struct Imaginaria(Arc<Mutex<Mundo>>);

impl Imaginaria {
    /// Imagem na mesa, som no fone. Nos testes, o som da TV só aparece quando
    /// o teste manda.
    pub fn nova() -> Self {
        Self(Arc::new(Mutex::new(Mundo::novo())))
    }

    /// Como [`Imaginaria::nova`], com o som da TV aparecendo sozinho.
    pub fn da_demonstracao() -> Self {
        let nova = Self::nova();
        nova.travar().com_relogio = true;
        nova
    }

    /// Por onde o teste mexe no computador.
    #[cfg(test)]
    pub fn mundo(&self) -> Arc<Mutex<Mundo>> {
        Arc::clone(&self.0)
    }

    fn travar(&self) -> MutexGuard<'_, Mundo> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Maquina for Imaginaria {
    fn olhar(&mut self) -> Result<Computador, String> {
        let mut mundo = self.travar();
        if mundo.com_relogio && mundo.som_da_tv_em.is_some_and(|q| Instant::now() >= q) {
            mundo.mostrar_o_som_da_tv();
        }
        Ok(mundo.computador.clone())
    }

    fn retrato(&mut self) -> Result<String, String> {
        let mut mundo = self.travar();
        let nome = format!("retrato {}", mundo.retratos.len());
        let computador = mundo.computador.clone();
        mundo.retratos.insert(nome.clone(), computador);
        Ok(nome)
    }

    fn ligar(&mut self, telas: &[String], iguais: bool) -> Result<(), String> {
        let mut mundo = self.travar();
        let faltam = telas
            .iter()
            .any(|id| mundo.computador.telas.iter().all(|tela| tela.id != *id));
        if faltam || mundo.recusar_a_troca {
            return Err("recusado".to_owned());
        }
        mundo.ligadas += 1;
        mundo.firmado = false;
        mundo.acender(telas, iguais);
        Ok(())
    }

    fn mudar_o_modo(&mut self, tela: &str, modo: Modo) -> Result<(), String> {
        let mut mundo = self.travar();
        let tela = mundo.acesa(tela)?;
        if !tela.modos.contains(&modo) {
            return Err("o monitor não aceita".to_owned());
        }
        tela.modo = Some(modo);
        Ok(())
    }

    fn mudar_o_hdr(&mut self, tela: &str, ligado: bool) -> Result<(), String> {
        self.travar().acesa(tela)?.hdr = Some(ligado);
        Ok(())
    }

    fn mudar_o_som(&mut self, saida: &str) -> Result<(), String> {
        self.travar().computador.saida_em_uso = Some(saida.to_owned());
        Ok(())
    }

    fn firmar(&mut self) -> Result<(), String> {
        self.travar().firmado = true;
        Ok(())
    }

    fn voltar(&mut self, retrato: &str) -> Result<(), String> {
        let mut mundo = self.travar();
        if mundo.recusar_a_volta {
            return Err("recusado".to_owned());
        }
        let Some(antes) = mundo.retratos.get(retrato).cloned() else {
            return Err("retrato desconhecido".to_owned());
        };
        // Só o que se escolhe volta: o que foi tirado da tomada não.
        for tela in &mut mundo.computador.telas {
            if let Some(era) = antes.telas.iter().find(|era| era.id == tela.id) {
                *tela = era.clone();
            }
        }
        mundo.computador.saida_em_uso = antes.saida_em_uso;
        mundo.acertar_o_som();
        Ok(())
    }

    fn repor_o_som(&mut self, retrato: &str) {
        let mut mundo = self.travar();
        if let Some(antes) = mundo.retratos.get(retrato).cloned() {
            mundo.computador.saida_em_uso = antes.saida_em_uso;
            mundo.acertar_o_som();
        }
    }
}

/// Na demonstração não há a que voltar: nada foi mexido.
#[derive(Debug, Default)]
pub struct SemRede;

impl Rede for SemRede {
    fn guardar(&mut self, _retrato: &str) -> Result<(), String> {
        Ok(())
    }

    fn sinal_de_vida(&mut self) {}

    fn soltar(&mut self) {}
}
