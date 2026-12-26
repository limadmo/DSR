//! Os monitores e a saída de som do Windows, pelo `ds-monitores`.
//!
//! Aqui só se traduz: do que o `ds-monitores` lê para o que
//! [`crate::monitores`] entende, e dos pedidos dele para as funções do
//! sistema. Regra nenhuma mora neste arquivo.

use ds_monitores::{Ligacao, Retrato, som};

use crate::monitores::cenas::Modo;
use crate::monitores::computador::{Computador, Saida, Tela};
use crate::monitores::troca::Maquina;

/// O computador de verdade. `None` onde não há o que trocar.
pub fn maquina() -> Option<Box<dyn Maquina>> {
    Some(Box::new(Windows { som: None }))
}

/// O Windows.
struct Windows {
    /// Se dá para trocar a saída de som, conferido na primeira vez. A função
    /// que troca não é documentada, e só é usada depois de provar que é a que
    /// conhecemos.
    som: Option<Result<(), ds_monitores::Erro>>,
}

const fn modo_de(modo: ds_monitores::Modo) -> Modo {
    Modo {
        largura: modo.largura,
        altura: modo.altura,
        hz: modo.hz,
    }
}

fn erro(erro: ds_monitores::Erro) -> String {
    erro.to_string()
}

impl Maquina for Windows {
    fn olhar(&mut self) -> Result<Computador, String> {
        let telas = ds_monitores::telas().map_err(erro)?;
        // Sem saída de som, ou sem resposta, os monitores ainda valem.
        let saidas = som::saidas().unwrap_or_default();
        let em_uso = som::Padrao::de_agora().unwrap_or_default();
        Ok(Computador {
            telas: telas
                .into_iter()
                .map(|tela| Tela {
                    interna: tela.ligacao == Ligacao::Interna,
                    id: tela.id,
                    nome: tela.nome,
                    polegadas: tela.polegadas,
                    ativa: tela.ativa,
                    espelhada: tela.espelhada,
                    modo: tela.modo.map(modo_de),
                    modos: tela.modos.into_iter().map(modo_de).collect(),
                    hdr: tela.hdr,
                })
                .collect(),
            saidas: saidas
                .into_iter()
                .map(|saida| Saida {
                    id: saida.id,
                    nome: saida.nome,
                    do_monitor: saida.de_video.then_some(saida.descricao),
                })
                .collect(),
            saida_em_uso: em_uso.principal().map(str::to_owned),
        })
    }

    fn retrato(&mut self) -> Result<String, String> {
        Retrato::de_agora()
            .map(|retrato| retrato.para_texto())
            .map_err(erro)
    }

    fn ligar(&mut self, telas: &[String], iguais: bool) -> Result<(), String> {
        let ids: Vec<&str> = telas.iter().map(String::as_str).collect();
        ds_monitores::ligar(&ids, iguais).map_err(erro)
    }

    fn mudar_o_modo(&mut self, tela: &str, modo: Modo) -> Result<(), String> {
        let modo = ds_monitores::Modo {
            largura: modo.largura,
            altura: modo.altura,
            hz: modo.hz,
        };
        ds_monitores::mudar_o_modo(tela, modo).map_err(erro)
    }

    fn mudar_o_hdr(&mut self, tela: &str, ligado: bool) -> Result<(), String> {
        ds_monitores::mudar_o_hdr(tela, ligado).map_err(erro)
    }

    fn mudar_o_som(&mut self, saida: &str) -> Result<(), String> {
        (*self.som.get_or_insert_with(som::conferir_a_troca))
            .and_then(|()| som::tornar_padrao(saida))
            .map_err(erro)
    }

    fn firmar(&mut self) -> Result<(), String> {
        ds_monitores::firmar().map_err(erro)
    }

    fn voltar(&mut self, retrato: &str) -> Result<(), String> {
        let retrato = Retrato::de_texto(retrato).map_err(erro)?;
        retrato.voltar().imagem.map_err(erro)
    }

    fn repor_o_som(&mut self, retrato: &str) {
        if let Ok(retrato) = Retrato::de_texto(retrato) {
            let _ = retrato.som().repor();
        }
    }
}
