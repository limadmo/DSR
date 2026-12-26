//! Os monitores ligados ao computador, e a troca de onde há imagem.

use std::collections::HashSet;

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EXTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
    DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY, QDC_ALL_PATHS, QDC_ONLY_ACTIVE_PATHS, SDC_ALLOW_CHANGES,
    SDC_ALLOW_PATH_ORDER_CHANGES, SDC_APPLY, SDC_SAVE_TO_DATABASE, SDC_TOPOLOGY_SUPPLIED,
    SDC_USE_SUPPLIED_DISPLAY_CONFIG, SDC_VALIDATE,
};
use windows::Win32::Graphics::Gdi::DISPLAYCONFIG_PATH_ACTIVE;

use crate::ccd::{self, Caminho, Placa};
use crate::edid;
use crate::erro::Erro;

/// Uma resolução.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Modo {
    /// Pixels na largura.
    pub largura: u32,
    /// Pixels na altura.
    pub altura: u32,
    /// Quadros por segundo.
    pub hz: u32,
}

/// Por onde o monitor está ligado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ligacao {
    /// A tela do próprio computador.
    Interna,
    /// HDMI, que é o das TVs.
    Hdmi,
    /// DisplayPort.
    DisplayPort,
    /// Outra.
    Outra,
}

/// Um monitor ligado ao computador, com ou sem imagem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tela {
    /// O que o identifica: o caminho dele no sistema.
    pub id: String,
    /// O nome que ele diz ter. Vazio se não diz.
    pub nome: String,
    /// Diagonal, se ele a diz.
    pub polegadas: Option<u32>,
    /// Por onde está ligado.
    pub ligacao: Ligacao,
    /// Há imagem nele.
    pub ativa: bool,
    /// É o principal: o que tem a barra de tarefas.
    pub principal: bool,
    /// Mostra a mesma imagem de outro.
    pub espelhada: bool,
    /// A resolução em uso, com imagem.
    pub modo: Option<Modo>,
    /// As resoluções que aceita, da maior para a menor. Só com imagem.
    pub modos: Vec<Modo>,
    /// O HDR ligado ou não. `None` se não tem HDR ou está sem imagem.
    pub hdr: Option<bool>,
}

/// Um monitor como a placa de vídeo o conhece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Alvo {
    placa: Placa,
    numero: u32,
}

fn alvo_de(caminho: &Caminho) -> Alvo {
    Alvo {
        placa: Placa::de(caminho.targetInfo.adapterId),
        numero: caminho.targetInfo.id,
    }
}

/// A área da placa de onde sai a imagem de um caminho.
fn area_de(caminho: &Caminho) -> (u64, u32) {
    (
        Placa::de(caminho.sourceInfo.adapterId).0,
        caminho.sourceInfo.id,
    )
}

const fn ativo(caminho: &Caminho) -> bool {
    caminho.flags & DISPLAYCONFIG_PATH_ACTIVE != 0
}

fn ligacao(tecnologia: DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY) -> Ligacao {
    if tecnologia == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI {
        Ligacao::Hdmi
    } else if tecnologia == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EXTERNAL {
        Ligacao::DisplayPort
    } else if tecnologia == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
        || tecnologia == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
    {
        Ligacao::Interna
    } else {
        Ligacao::Outra
    }
}

/// Os monitores ligados agora, com o caminho no sistema de cada um. As telas
/// inventadas por programas (de acesso remoto, por exemplo) ficam de fora.
fn ligados(caminhos: &[Caminho]) -> Vec<(Alvo, String, String, Ligacao)> {
    let mut vistos = Vec::new();
    let mut achados = Vec::new();
    for caminho in caminhos {
        let alvo = alvo_de(caminho);
        let tecnologia = caminho.targetInfo.outputTechnology;
        if !caminho.targetInfo.targetAvailable.as_bool()
            || tecnologia == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INDIRECT_VIRTUAL
            || vistos.contains(&alvo)
        {
            continue;
        }
        vistos.push(alvo);
        if let Ok((nome, id)) = ccd::nome_do_monitor(alvo.placa, alvo.numero)
            && !id.is_empty()
        {
            achados.push((alvo, nome.trim().to_owned(), id, ligacao(tecnologia)));
        }
    }
    achados
}

/// As resoluções sem repetição, da maior para a menor. O Windows conta 59 e 60
/// quadros como dois modos do mesmo monitor (59,94 e 60): fica o redondo.
fn sem_repetir(modos: Vec<Modo>) -> Vec<Modo> {
    let todos: HashSet<Modo> = modos.into_iter().collect();
    let mut unicos: Vec<Modo> = todos
        .iter()
        .filter(|m| {
            !todos.contains(&Modo {
                hz: m.hz + 1,
                ..**m
            }) || (m.hz + 1) % 10 != 0 && (m.hz + 1) % 24 != 0
        })
        .copied()
        .collect();
    unicos.sort_by_key(|m| {
        std::cmp::Reverse((u64::from(m.largura) * u64::from(m.altura), m.largura, m.hz))
    });
    unicos
}

/// Os monitores ligados ao computador, com e sem imagem.
///
/// # Errors
///
/// O Windows não respondeu.
pub fn telas() -> Result<Vec<Tela>, Erro> {
    let (caminhos, modos) = ccd::consultar(QDC_ALL_PATHS)?;
    let telas = ligados(&caminhos)
        .into_iter()
        .map(|(alvo, nome, id, ligacao)| {
            let aceso = caminhos.iter().find(|c| ativo(c) && alvo_de(c) == alvo);
            let nome_da_area = aceso.and_then(|c| {
                ccd::nome_da_area(Placa::de(c.sourceInfo.adapterId), c.sourceInfo.id).ok()
            });
            Tela {
                polegadas: edid::polegadas(&id),
                id,
                nome,
                ligacao,
                ativa: aceso.is_some(),
                principal: aceso.and_then(|c| ccd::posicao(c, &modos)) == Some((0, 0)),
                espelhada: aceso.is_some_and(|c| {
                    caminhos
                        .iter()
                        .filter(|o| ativo(o) && area_de(o) == area_de(c))
                        .count()
                        > 1
                }),
                modo: nome_da_area.as_deref().and_then(ccd::modo_de_agora),
                modos: nome_da_area
                    .as_deref()
                    .map(|area| sem_repetir(ccd::modos_da_area(area)))
                    .unwrap_or_default(),
                hdr: aceso.and_then(|_| ccd::hdr(alvo.placa, alvo.numero)),
            }
        })
        .collect();
    Ok(telas)
}

/// Monta os caminhos que põem imagem em cada um dos `alvos` e em mais nenhum.
/// Lado a lado, cada um sai de uma área diferente da placa; `iguais`, todos da
/// mesma. `None` se as placas não têm como.
fn montar(caminhos: &[Caminho], alvos: &[Alvo], iguais: bool) -> Option<Vec<Caminho>> {
    fn escolher(
        caminhos: &[&Caminho],
        alvos: &[Alvo],
        iguais: bool,
        escolhidos: &mut Vec<Caminho>,
    ) -> bool {
        let Some((alvo, resto)) = alvos.split_first() else {
            return true;
        };
        for caminho in caminhos.iter().filter(|c| alvo_de(c) == *alvo) {
            let area = area_de(caminho);
            let serve = if iguais {
                escolhidos.iter().all(|e| area_de(e) == area)
            } else {
                escolhidos.iter().all(|e| area_de(e) != area)
            };
            if !serve {
                continue;
            }
            escolhidos.push(**caminho);
            if escolher(caminhos, resto, iguais, escolhidos) {
                return true;
            }
            escolhidos.pop();
        }
        false
    }

    // Os que já têm imagem primeiro: eles seguem na área em que estão, e os
    // programas não mudam de monitor sem precisar.
    let mut em_ordem: Vec<&Caminho> = caminhos.iter().collect();
    em_ordem.sort_by_key(|c| !ativo(c));
    let mut escolhidos = Vec::with_capacity(alvos.len());
    if alvos.is_empty() || !escolher(&em_ordem, alvos, iguais, &mut escolhidos) {
        return None;
    }
    for caminho in &mut escolhidos {
        caminho.flags = DISPLAYCONFIG_PATH_ACTIVE;
        ccd::sem_modo(caminho);
    }
    Some(escolhidos)
}

/// Os caminhos para pôr imagem nos monitores `ids`, e os alvos deles.
fn caminhos_para(ids: &[&str], iguais: bool) -> Result<(Vec<Caminho>, Vec<Alvo>), Erro> {
    let (caminhos, _) = ccd::consultar(QDC_ALL_PATHS)?;
    let ligados = ligados(&caminhos);
    let alvos = ids
        .iter()
        .map(|id| {
            ligados
                .iter()
                .find(|(_, _, este, _)| este == id)
                .map(|(alvo, ..)| *alvo)
                .ok_or(Erro::SemTela)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let montados = montar(&caminhos, &alvos, iguais).ok_or(Erro::SemCaminho)?;
    Ok((montados, alvos))
}

/// Pergunta ao Windows se dá para pôr imagem nos monitores `ids`, e só neles.
/// **Não troca nada.**
///
/// # Errors
///
/// Não dá: um dos monitores não está ligado, ou o Windows recusou.
pub fn conferir(ids: &[&str], iguais: bool) -> Result<(), Erro> {
    let (caminhos, _) = caminhos_para(ids, iguais)?;
    ccd::configurar(
        &caminhos,
        &[],
        SDC_VALIDATE | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES,
    )
}

/// Põe imagem nos monitores `ids`, e só neles: lado a lado, ou todos com a
/// mesma imagem se `iguais`.
///
/// O Windows lembra como cada combinação de monitores estava da última vez
/// (resolução, posição, qual é o principal), e é isso que volta. Numa
/// combinação nunca usada, ele escolhe.
///
/// Vale até o computador reiniciar, ou até [`firmar`].
///
/// # Errors
///
/// Um dos monitores não está ligado, ou o Windows recusou. Nesse caso nada
/// mudou, a não ser em [`Erro::FicouDiferente`].
pub fn ligar(ids: &[&str], iguais: bool) -> Result<(), Erro> {
    let (caminhos, alvos) = caminhos_para(ids, iguais)?;
    ccd::configurar(
        &caminhos,
        &[],
        SDC_APPLY | SDC_TOPOLOGY_SUPPLIED | SDC_ALLOW_PATH_ORDER_CHANGES,
    )
    .or_else(|_| {
        ccd::configurar(
            &caminhos,
            &[],
            SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES,
        )
    })?;
    // Com `SDC_ALLOW_CHANGES` o Windows pode aceitar e fazer outra coisa.
    let (agora, _) = ccd::consultar(QDC_ONLY_ACTIVE_PATHS)?;
    let acesos: Vec<Alvo> = agora.iter().map(alvo_de).collect();
    if acesos.len() == alvos.len() && alvos.iter().all(|a| acesos.contains(a)) {
        Ok(())
    } else {
        Err(Erro::FicouDiferente)
    }
}

/// O caminho com imagem do monitor `id`.
fn caminho_aceso(id: &str) -> Result<Caminho, Erro> {
    let (caminhos, _) = ccd::consultar(QDC_ONLY_ACTIVE_PATHS)?;
    caminhos
        .into_iter()
        .find(|c| {
            let alvo = alvo_de(c);
            ccd::nome_do_monitor(alvo.placa, alvo.numero).is_ok_and(|(_, este)| este == id)
        })
        .ok_or(Erro::SemTela)
}

/// Troca a resolução de um monitor com imagem.
///
/// # Errors
///
/// Ele está sem imagem, ou não aceita essa resolução. Nada mudou.
pub fn mudar_o_modo(id: &str, modo: Modo) -> Result<(), Erro> {
    let caminho = caminho_aceso(id)?;
    let area = ccd::nome_da_area(
        Placa::de(caminho.sourceInfo.adapterId),
        caminho.sourceInfo.id,
    )?;
    if ccd::modo_de_agora(&area) == Some(modo) {
        return Ok(());
    }
    ccd::mudar_o_modo(&area, modo)
}

/// Liga ou desliga o HDR de um monitor com imagem. Num monitor sem HDR,
/// desligar não faz nada.
///
/// # Errors
///
/// Ele está sem imagem ou não tem HDR, ou o Windows recusou.
pub fn mudar_o_hdr(id: &str, ligado: bool) -> Result<(), Erro> {
    let alvo = alvo_de(&caminho_aceso(id)?);
    match ccd::hdr(alvo.placa, alvo.numero) {
        Some(como_esta) if como_esta == ligado => Ok(()),
        None if !ligado => Ok(()),
        None => Err(Erro::SemTela),
        Some(_) => ccd::mudar_o_hdr(alvo.placa, alvo.numero, ligado),
    }
}

/// A troca ficou: o Windows passa a lembrar dela, como em "Manter alterações".
/// Não muda nada na tela.
///
/// # Errors
///
/// O Windows recusou. A imagem segue como está.
pub fn firmar() -> Result<(), Erro> {
    let (caminhos, modos) = ccd::consultar(QDC_ONLY_ACTIVE_PATHS)?;
    ccd::configurar(
        &caminhos,
        &modos,
        SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_SAVE_TO_DATABASE,
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Um caminho da área `area` ao monitor `monitor`, na placa `placa`.
    fn caminho(placa: u64, area: u32, monitor: u32, ativo: bool) -> Caminho {
        let mut c = Caminho::default();
        c.sourceInfo.adapterId = Placa(placa).luid();
        c.sourceInfo.id = area;
        c.targetInfo.adapterId = Placa(placa).luid();
        c.targetInfo.id = monitor;
        c.flags = if ativo { DISPLAYCONFIG_PATH_ACTIVE } else { 0 };
        c
    }

    /// Uma placa com duas áreas e os monitores 10 e 20: todas as combinações,
    /// com imagem só da área 0 no monitor 10.
    fn placa_de_duas_areas() -> Vec<Caminho> {
        vec![
            caminho(7, 0, 20, false),
            caminho(7, 0, 10, true),
            caminho(7, 1, 10, false),
            caminho(7, 1, 20, false),
        ]
    }

    const fn alvo(placa: u64, numero: u32) -> Alvo {
        Alvo {
            placa: Placa(placa),
            numero,
        }
    }

    fn resumo(caminhos: &[Caminho]) -> Vec<(u32, u32)> {
        caminhos
            .iter()
            .map(|c| (c.sourceInfo.id, c.targetInfo.id))
            .collect()
    }

    #[test]
    fn a_placa_vira_luid_e_volta() {
        for numero in [0, 1, 0xFFFF_FFFF, 0x8000_0001_0000_0002, u64::MAX] {
            assert_eq!(Placa::de(Placa(numero).luid()), Placa(numero));
        }
    }

    #[test]
    fn um_monitor_so_fica_na_area_em_que_ja_esta() {
        let caminhos = placa_de_duas_areas();
        let mesa = montar(&caminhos, &[alvo(7, 10)], false).expect("dá");
        assert_eq!(resumo(&mesa), [(0, 10)]);
        assert!(mesa.iter().all(ativo));
        let tv = montar(&caminhos, &[alvo(7, 20)], false).expect("dá");
        assert_eq!(resumo(&tv), [(0, 20)]);
    }

    #[test]
    fn lado_a_lado_sao_areas_diferentes_e_iguais_e_a_mesma() {
        let caminhos = placa_de_duas_areas();
        let alvos = [alvo(7, 10), alvo(7, 20)];
        let lado = montar(&caminhos, &alvos, false).expect("dá");
        assert_eq!(resumo(&lado), [(0, 10), (1, 20)]);
        let iguais = montar(&caminhos, &alvos, true).expect("dá");
        assert_eq!(resumo(&iguais), [(0, 10), (0, 20)]);
    }

    #[test]
    fn a_ordem_dos_caminhos_nao_prende_a_escolha() {
        // O monitor 10 aceita as duas áreas, e o 20 só a primeira: escolher a
        // primeira para o 10 deixaria o 20 sem nenhuma.
        let caminhos = [
            caminho(7, 0, 10, true),
            caminho(7, 1, 10, false),
            caminho(7, 0, 20, false),
        ];
        let lado = montar(&caminhos, &[alvo(7, 10), alvo(7, 20)], false).expect("dá");
        assert_eq!(resumo(&lado), [(1, 10), (0, 20)]);
    }

    #[test]
    fn a_mesma_imagem_nao_passa_de_uma_placa_para_outra() {
        let caminhos = [caminho(7, 0, 10, true), caminho(8, 0, 20, false)];
        let alvos = [alvo(7, 10), alvo(8, 20)];
        assert!(montar(&caminhos, &alvos, true).is_none());
        // Lado a lado dá: a área 0 de cada placa é outra área.
        assert!(montar(&caminhos, &alvos, false).is_some());
        assert!(montar(&caminhos, &[], false).is_none());
        assert!(montar(&caminhos, &[alvo(9, 1)], false).is_none());
    }

    #[test]
    fn as_resolucoes_saem_da_maior_para_a_menor_sem_as_quase_iguais() {
        let modo = |largura, altura, hz| Modo {
            largura,
            altura,
            hz,
        };
        let lista = sem_repetir(vec![
            modo(1920, 1080, 60),
            modo(3840, 2160, 59),
            modo(3840, 2160, 60),
            modo(3840, 2160, 119),
            modo(3840, 2160, 120),
            modo(3840, 2160, 60),
            modo(2560, 1440, 143),
            modo(2560, 1440, 144),
            modo(1920, 1080, 59),
            modo(1280, 720, 59),
        ]);
        assert_eq!(
            lista,
            [
                modo(3840, 2160, 120),
                modo(3840, 2160, 60),
                modo(2560, 1440, 144),
                modo(1920, 1080, 60),
                // Só o 59 existe: ele fica.
                modo(1280, 720, 59),
            ]
        );
    }
}
