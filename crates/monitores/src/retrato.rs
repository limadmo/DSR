//! O retrato: monitores, HDR e som como estavam, para voltar igual.

use std::collections::HashMap;
use std::fmt::Write as _;

use windows::Win32::Devices::Display::{
    QDC_ALL_PATHS, QDC_ONLY_ACTIVE_PATHS, SDC_ALLOW_CHANGES, SDC_APPLY, SDC_TOPOLOGY_EXTEND,
    SDC_USE_SUPPLIED_DISPLAY_CONFIG,
};

use crate::ccd::{self, Caminho, ModoCru, Placa, SoNumeros};
use crate::erro::Erro;
use crate::som::Padrao;
use crate::telas;

/// Primeira linha do texto de um retrato, com a versão dele.
const CABECALHO: &str = "dsr-retrato 1";

/// Tudo como estava num instante.
#[derive(Clone)]
pub struct Retrato {
    caminhos: Vec<Caminho>,
    modos: Vec<ModoCru>,
    /// O número de cada placa e o caminho dela no sistema: o número muda
    /// quando o computador reinicia, o caminho não.
    placas: Vec<(u64, String)>,
    /// Os monitores com imagem.
    acesos: Vec<String>,
    /// O HDR dos que têm.
    hdr: Vec<(String, bool)>,
    som: Padrao,
}

/// Como foi a volta, parte por parte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volta {
    /// A imagem voltou aos monitores de antes.
    pub imagem: Result<(), Erro>,
    /// O HDR voltou.
    pub hdr: Result<(), Erro>,
    /// O som voltou.
    pub som: Result<(), Erro>,
}

impl Retrato {
    /// Como tudo está agora. Não muda nada.
    ///
    /// # Errors
    ///
    /// O Windows não disse como estão os monitores: sem isso não há volta, e
    /// não se deve trocar nada. Sem o som, o retrato sai sem ele.
    pub fn de_agora() -> Result<Self, Erro> {
        let (caminhos, modos) = ccd::consultar(QDC_ONLY_ACTIVE_PATHS)?;
        if caminhos.is_empty() {
            return Err(Erro::SemTela);
        }
        let mut placas: Vec<(u64, String)> = Vec::new();
        for caminho in &caminhos {
            for luid in [caminho.sourceInfo.adapterId, caminho.targetInfo.adapterId] {
                let placa = Placa::de(luid);
                if placas.iter().all(|(numero, _)| *numero != placa.0) {
                    placas.push((placa.0, ccd::nome_da_placa(placa)?));
                }
            }
        }
        let (mut acesos, mut hdr) = (Vec::new(), Vec::new());
        for caminho in &caminhos {
            let (placa, numero) = (
                Placa::de(caminho.targetInfo.adapterId),
                caminho.targetInfo.id,
            );
            let (_, id) = ccd::nome_do_monitor(placa, numero)?;
            if let Some(ligado) = ccd::hdr(placa, numero) {
                hdr.push((id.clone(), ligado));
            }
            acesos.push(id);
        }
        Ok(Self {
            caminhos,
            modos,
            placas,
            acesos,
            hdr,
            som: Padrao::de_agora().unwrap_or_default(),
        })
    }

    /// Os monitores que tinham imagem.
    #[must_use]
    pub fn acesos(&self) -> &[String] {
        &self.acesos
    }

    /// As saídas de som padrão que havia.
    #[must_use]
    pub const fn som(&self) -> &Padrao {
        &self.som
    }

    /// Põe tudo de volta. Cada parte é tentada mesmo que a outra falhe.
    #[must_use]
    pub fn voltar(&self) -> Volta {
        let imagem = self.voltar_a_imagem();
        let mut hdr = Ok(());
        for (id, ligado) in &self.hdr {
            if let Err(erro) = telas::mudar_o_hdr(id, *ligado) {
                hdr = Err(erro);
            }
        }
        Volta {
            imagem,
            hdr,
            som: self.som.repor(),
        }
    }

    /// Só a imagem: igual a como estava; se não dá mais, os mesmos monitores
    /// do jeito que o Windows lembra; se nem isso, imagem em todos os que
    /// houver, para ninguém ficar no escuro.
    fn voltar_a_imagem(&self) -> Result<(), Erro> {
        let igual = self.nas_placas_de_agora().and_then(|(caminhos, modos)| {
            let opcoes = SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG;
            ccd::configurar(&caminhos, &modos, opcoes)
                .or_else(|_| ccd::configurar(&caminhos, &modos, opcoes | SDC_ALLOW_CHANGES))
        });
        let Err(erro) = igual else { return Ok(()) };
        let ids: Vec<&str> = self.acesos.iter().map(String::as_str).collect();
        if telas::ligar(&ids, false).is_ok() {
            return Ok(());
        }
        ccd::configurar(&[], &[], SDC_APPLY | SDC_TOPOLOGY_EXTEND)?;
        Err(erro)
    }

    /// Os caminhos e os modos com o número que cada placa tem agora.
    fn nas_placas_de_agora(&self) -> Result<(Vec<Caminho>, Vec<ModoCru>), Erro> {
        let (todos, _) = ccd::consultar(QDC_ALL_PATHS)?;
        let mut agora = HashMap::new();
        for caminho in &todos {
            let placa = Placa::de(caminho.targetInfo.adapterId);
            if !agora.values().any(|p| *p == placa)
                && let Ok(nome) = ccd::nome_da_placa(placa)
            {
                agora.insert(nome, placa);
            }
        }
        let novas = self
            .placas
            .iter()
            .map(|(numero, nome)| agora.get(nome).map(|placa| (*numero, *placa)))
            .collect::<Option<HashMap<u64, Placa>>>()
            .ok_or(Erro::SemTela)?;
        Ok(renumerar(&self.caminhos, &self.modos, &novas))
    }

    /// O retrato em texto, uma informação por linha.
    #[must_use]
    pub fn para_texto(&self) -> String {
        let mut texto = format!("{CABECALHO}\n");
        for (numero, nome) in &self.placas {
            let _ = writeln!(texto, "placa {numero:x} {nome}");
        }
        for caminho in &self.caminhos {
            let _ = writeln!(texto, "caminho {}", em_hexa(caminho));
        }
        for modo in &self.modos {
            let _ = writeln!(texto, "modo {}", em_hexa(modo));
        }
        for id in &self.acesos {
            let _ = writeln!(texto, "aceso {id}");
        }
        for (id, ligado) in &self.hdr {
            let _ = writeln!(texto, "hdr {} {id}", u8::from(*ligado));
        }
        for (papel, id) in self.som.ids.iter().enumerate() {
            if let Some(id) = id {
                let _ = writeln!(texto, "som {papel} {id}");
            }
        }
        // Texto cortado no meio não tem esta linha, e não vale.
        texto.push_str("fim\n");
        texto
    }

    /// O retrato de um texto.
    ///
    /// # Errors
    ///
    /// O texto não é de um retrato, ou está cortado.
    pub fn de_texto(texto: &str) -> Result<Self, Erro> {
        Self::ler(texto).ok_or(Erro::TextoEstranho)
    }

    fn ler(texto: &str) -> Option<Self> {
        let mut linhas = texto.lines();
        if linhas.next()? != CABECALHO {
            return None;
        }
        let mut retrato = Self {
            caminhos: Vec::new(),
            modos: Vec::new(),
            placas: Vec::new(),
            acesos: Vec::new(),
            hdr: Vec::new(),
            som: Padrao::default(),
        };
        for linha in linhas {
            if linha == "fim" {
                return (!retrato.caminhos.is_empty()).then_some(retrato);
            }
            let (que, resto) = linha.split_once(' ')?;
            match que {
                "placa" => {
                    let (numero, nome) = resto.split_once(' ')?;
                    let numero = u64::from_str_radix(numero, 16).ok()?;
                    retrato.placas.push((numero, nome.to_owned()));
                }
                "caminho" => retrato.caminhos.push(de_hexa(resto)?),
                "modo" => retrato.modos.push(de_hexa(resto)?),
                "aceso" => retrato.acesos.push(resto.to_owned()),
                "hdr" => {
                    let (ligado, id) = resto.split_once(' ')?;
                    retrato.hdr.push((id.to_owned(), ligado == "1"));
                }
                "som" => {
                    let (papel, id) = resto.split_once(' ')?;
                    *retrato.som.ids.get_mut(papel.parse::<usize>().ok()?)? = Some(id.to_owned());
                }
                _ => return None,
            }
        }
        None
    }
}

/// Troca o número das placas nos caminhos e nos modos.
fn renumerar(
    caminhos: &[Caminho],
    modos: &[ModoCru],
    novas: &HashMap<u64, Placa>,
) -> (Vec<Caminho>, Vec<ModoCru>) {
    let nova = |luid| {
        novas
            .get(&Placa::de(luid).0)
            .map_or(luid, |placa| placa.luid())
    };
    let caminhos = caminhos
        .iter()
        .map(|caminho| {
            let mut caminho = *caminho;
            caminho.sourceInfo.adapterId = nova(caminho.sourceInfo.adapterId);
            caminho.targetInfo.adapterId = nova(caminho.targetInfo.adapterId);
            caminho
        })
        .collect();
    let modos = modos
        .iter()
        .map(|modo| {
            let mut modo = *modo;
            modo.adapterId = nova(modo.adapterId);
            modo
        })
        .collect();
    (caminhos, modos)
}

fn em_hexa<T: SoNumeros>(valor: &T) -> String {
    ccd::em_bytes(valor)
        .iter()
        .fold(String::new(), |mut texto, byte| {
            let _ = write!(texto, "{byte:02x}");
            texto
        })
}

fn de_hexa<T: SoNumeros>(texto: &str) -> Option<T> {
    if !texto.len().is_multiple_of(2) || !texto.is_ascii() {
        return None;
    }
    let bytes = (0..texto.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&texto[i..i + 2], 16).ok())
        .collect::<Option<Vec<u8>>>()?;
    ccd::de_bytes(&bytes)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn exemplo() -> Retrato {
        let mut caminho = Caminho::default();
        caminho.sourceInfo.adapterId = Placa(0x1_0000_0002).luid();
        caminho.targetInfo.adapterId = Placa(0x1_0000_0002).luid();
        caminho.targetInfo.id = 4352;
        caminho.flags = 1;
        let modo = ModoCru {
            id: 4352,
            adapterId: Placa(0x1_0000_0002).luid(),
            ..Default::default()
        };
        Retrato {
            caminhos: vec![caminho],
            modos: vec![modo, ModoCru::default()],
            placas: vec![(
                0x1_0000_0002,
                r"\\?\PCI#VEN_0000&DEV_0000#4&0#{0}".to_owned(),
            )],
            acesos: vec![r"\\?\DISPLAY#MESA#1#{0}".to_owned()],
            hdr: vec![(r"\\?\DISPLAY#MESA#1#{0}".to_owned(), true)],
            som: Padrao {
                ids: [Some("{0.0.0}.{a b}".to_owned()), None, Some("c".to_owned())],
            },
        }
    }

    #[test]
    fn o_retrato_vira_texto_e_volta_igual() {
        let texto = exemplo().para_texto();
        let volta = Retrato::de_texto(&texto).expect("texto bom");
        assert_eq!(volta.para_texto(), texto);
        assert_eq!(volta.acesos(), exemplo().acesos());
        assert_eq!(volta.hdr, exemplo().hdr);
        assert_eq!(volta.som(), exemplo().som());
        assert_eq!(volta.placas, exemplo().placas);
    }

    #[test]
    fn texto_cortado_ou_de_outra_coisa_nao_vale() {
        let texto = exemplo().para_texto();
        for (corte, _) in texto.char_indices() {
            // Sem a última quebra de linha o texto ainda está inteiro.
            if corte < texto.len() - 1 {
                assert!(Retrato::de_texto(&texto[..corte]).is_err(), "{corte}");
            }
        }
        assert!(Retrato::de_texto("").is_err());
        assert!(Retrato::de_texto(&texto.replace("retrato 1", "retrato 9")).is_err());
        assert!(Retrato::de_texto(&texto.replace("som 0", "som 7")).is_err());
        assert!(Retrato::de_texto("dsr-retrato 1\nfim\n").is_err());
    }

    #[test]
    fn a_placa_com_numero_novo_entra_nos_caminhos_e_nos_modos() {
        let antes = exemplo();
        let novas = HashMap::from([(0x1_0000_0002, Placa(99))]);
        let (caminhos, modos) = renumerar(&antes.caminhos, &antes.modos, &novas);
        assert_eq!(Placa::de(caminhos[0].sourceInfo.adapterId), Placa(99));
        assert_eq!(Placa::de(caminhos[0].targetInfo.adapterId), Placa(99));
        assert_eq!(Placa::de(modos[0].adapterId), Placa(99));
        // A que não está na lista fica como veio.
        assert_eq!(Placa::de(modos[1].adapterId), Placa(0));
        assert_eq!(caminhos[0].targetInfo.id, 4352);
    }
}
