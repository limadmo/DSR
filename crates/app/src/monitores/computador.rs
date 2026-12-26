//! O que o computador tem ligado agora (monitores e saídas de som) e o que uma
//! cena quer dizer nele.

use super::cenas::{Cena, Cenas, Imagem, MesaDeAgora, Modo, SaidaEscolhida, Som};

/// Um monitor ligado ao computador, com ou sem imagem.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tela {
    /// O que o identifica no sistema.
    pub id: String,
    /// O nome que ele diz ter. Vazio se não diz.
    pub nome: String,
    /// Diagonal em polegadas, se ele a diz.
    pub polegadas: Option<u32>,
    /// É a tela do próprio computador.
    pub interna: bool,
    /// Há imagem nele.
    pub ativa: bool,
    /// Mostra a mesma imagem de outro.
    pub espelhada: bool,
    /// A resolução em uso, com imagem.
    pub modo: Option<Modo>,
    /// As resoluções que aceita, da maior para a menor. Só com imagem.
    pub modos: Vec<Modo>,
    /// O HDR ligado ou não. `None` se não tem, ou está sem imagem.
    pub hdr: Option<bool>,
}

/// Uma saída de som do sistema.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Saida {
    /// O que a identifica no sistema.
    pub id: String,
    /// O nome, como o painel de som do sistema o mostra.
    pub nome: String,
    /// O nome do monitor, quando o som sai pelo cabo de vídeo.
    pub do_monitor: Option<String>,
}

/// O computador num instante.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Computador {
    /// Os monitores ligados.
    pub telas: Vec<Tela>,
    /// As saídas de som ligadas.
    pub saidas: Vec<Saida>,
    /// A saída em uso.
    pub saida_em_uso: Option<String>,
}

impl Computador {
    /// A TV: o maior dos monitores, quando há mais de um. O que não diz o
    /// tamanho é um projetor, e conta como o maior. A tela do próprio
    /// computador nunca é a TV.
    ///
    /// Só conta o que não muda numa troca de cena (nem quem tem imagem, nem
    /// quem é o principal), para a TV ser sempre a mesma.
    pub fn tv(&self) -> Option<&Tela> {
        if self.telas.len() < 2 {
            return None;
        }
        self.telas
            .iter()
            .filter(|tela| !tela.interna)
            .max_by_key(|tela| (tela.polegadas.unwrap_or(u32::MAX), tela.id.as_str()))
    }

    /// Os monitores da mesa: todos menos a TV.
    pub fn mesa(&self) -> impl Iterator<Item = &Tela> {
        let tv = self.tv().map(|tv| tv.id.as_str());
        self.telas
            .iter()
            .filter(move |tela| Some(tela.id.as_str()) != tv)
    }

    /// O monitor da mesa, o que dá nome a ela: o primeiro.
    pub fn da_mesa(&self) -> Option<&Tela> {
        self.mesa().next()
    }

    /// A saída de som da TV, se o sistema a mostra. Isso só acontece com a TV
    /// acesa, e alguns segundos depois.
    pub fn saida_da_tv(&self) -> Option<&Saida> {
        let tv = self.tv()?;
        self.saidas
            .iter()
            .find(|saida| saida.do_monitor.as_deref() == Some(tv.nome.as_str()))
            .or_else(|| {
                // Há TV que diz um nome para a imagem e outro para o som: vale
                // a única saída de vídeo que não é de um monitor da mesa.
                let mut sobram = self.saidas.iter().filter(|saida| {
                    saida
                        .do_monitor
                        .as_ref()
                        .is_some_and(|nome| self.mesa().all(|tela| tela.nome != *nome))
                });
                sobram.next().filter(|_| sobram.next().is_none())
            })
    }

    /// Como a mesa está agora, para a cena dela começar igual.
    pub fn mesa_de_agora(&self) -> MesaDeAgora {
        let da_tv = self.saida_da_tv().map(|saida| saida.id.as_str());
        MesaDeAgora {
            som: self
                .saidas
                .iter()
                .find(|saida| Some(&saida.id) == self.saida_em_uso.as_ref())
                .filter(|saida| Some(saida.id.as_str()) != da_tv)
                .map(|saida| SaidaEscolhida::nova(&saida.id, &saida.nome)),
            hdr: self.mesa().any(|tela| tela.hdr == Some(true)),
        }
    }

    /// Os monitores que a cena acende. `None` se falta a TV.
    fn telas_da(&self, imagem: Imagem) -> Option<Vec<&Tela>> {
        let tv = self.tv();
        match imagem {
            Imagem::Mesa => Some(self.mesa().collect()),
            Imagem::Tv => tv.map(|tv| vec![tv]),
            Imagem::LadoALado => tv.map(|tv| self.mesa().chain([tv]).collect()),
            Imagem::Igual => tv.and_then(|tv| Some(vec![self.da_mesa()?, tv])),
        }
        .filter(|telas| !telas.is_empty())
    }

    /// A cena precisa da TV, e ela não está ligada.
    pub fn falta_a_tv(&self, cena: &Cena) -> bool {
        self.telas_da(cena.imagem).is_none()
    }

    /// O que fazer para ir a uma cena. `None` se falta a TV.
    pub fn plano(&self, cena: &Cena) -> Option<Plano> {
        let telas = self.telas_da(cena.imagem)?;
        let ids: Vec<String> = telas.iter().map(|tela| tela.id.clone()).collect();
        Some(Plano {
            iguais: cena.imagem == Imagem::Igual,
            // Numa mesa com vários monitores, a resolução é a do primeiro.
            modo: cena
                .modo
                .and_then(|modo| Some((ids.first()?.clone(), modo))),
            hdr: cena.hdr,
            som: cena.som.clone(),
            telas: ids,
        })
    }

    /// A imagem está nos monitores desta cena, e do jeito dela.
    fn imagem_e_a_da(&self, cena: &Cena) -> bool {
        let Some(telas) = self.telas_da(cena.imagem) else {
            return false;
        };
        let iguais = cena.imagem == Imagem::Igual;
        self.telas.iter().all(|tela| {
            let devia = telas.iter().any(|t| t.id == tela.id);
            tela.ativa == devia && (!devia || tela.espelhada == iguais)
        })
    }

    /// Ir para a cena mexe na imagem: nos monitores ou na resolução. Mudar só
    /// o HDR ou o som não apaga a tela, e não precisa de pergunta.
    pub fn muda_a_imagem(&self, cena: &Cena, plano: &Plano) -> bool {
        !self.imagem_e_a_da(cena) || !self.modo_e_o_do(plano)
    }

    fn modo_e_o_do(&self, plano: &Plano) -> bool {
        plano.modo.as_ref().is_none_or(|(id, modo)| {
            self.telas
                .iter()
                .any(|tela| tela.id == *id && tela.modo == Some(*modo))
        })
    }

    /// Tudo está como a cena pede: imagem, resolução, HDR e som.
    pub fn esta_na(&self, cena: &Cena) -> bool {
        let Some(plano) = self.plano(cena) else {
            return false;
        };
        let som = match &plano.som {
            Som::Continua => true,
            Som::DaTv => {
                self.saida_da_tv().map(|saida| saida.id.as_str()) == self.saida_em_uso.as_deref()
            }
            Som::Saida(saida) => Some(&saida.id) == self.saida_em_uso.as_ref(),
        };
        som && self.imagem_e_a_da(cena)
            && self
                .telas
                .iter()
                .filter(|tela| tela.ativa)
                .all(|tela| tela.hdr.is_none_or(|hdr| hdr == plano.hdr))
            && self.modo_e_o_do(&plano)
    }

    /// Em que cena o computador está. Várias podem ter a mesma imagem: vale a
    /// `ultima` a que se foi, depois a que bate em tudo, depois a primeira.
    pub fn cena_de_agora(&self, cenas: &Cenas, ultima: Option<u32>) -> Option<u32> {
        let possiveis = || cenas.lista().iter().filter(|cena| self.imagem_e_a_da(cena));
        possiveis()
            .find(|cena| Some(cena.id) == ultima)
            .or_else(|| possiveis().find(|cena| self.esta_na(cena)))
            .or_else(|| possiveis().next())
            .map(|cena| cena.id)
    }

    /// As resoluções que vale a pena oferecer para uma imagem: em cada
    /// tamanho, os quadros mais altos, 120 e 60. Sem imagem nesse monitor o
    /// sistema não diz quais ele aceita, e a lista vem vazia.
    pub fn resolucoes(&self, imagem: Imagem) -> Vec<Modo> {
        const MENOR_ALTURA: u32 = 720;
        let tela = match imagem {
            Imagem::Mesa => self.da_mesa(),
            Imagem::Tv => self.tv(),
            Imagem::LadoALado | Imagem::Igual => None,
        };
        let Some(tela) = tela else {
            return Vec::new();
        };
        // Só a proporção do próprio monitor: a do maior modo que ele aceita.
        let Some(maior) = tela.modos.first() else {
            return Vec::new();
        };
        let mesma_proporcao = |modo: &Modo| {
            let (a, b) = (
                u64::from(modo.largura) * u64::from(maior.altura),
                u64::from(modo.altura) * u64::from(maior.largura),
            );
            a.abs_diff(b) * 100 <= a.max(b)
        };
        let mut lista: Vec<Modo> = Vec::new();
        for modo in &tela.modos {
            let mais_alto = !lista
                .iter()
                .any(|m| (m.largura, m.altura) == (modo.largura, modo.altura));
            if modo.altura >= MENOR_ALTURA
                && mesma_proporcao(modo)
                && (mais_alto || matches!(modo.hz, 60 | 120))
            {
                lista.push(*modo);
            }
        }
        lista
    }
}

/// O que fazer para ir a uma cena, já com os monitores de verdade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plano {
    /// Os monitores que ficam com imagem. Os outros apagam.
    pub telas: Vec<String>,
    /// Todos com a mesma imagem.
    pub iguais: bool,
    /// O monitor e a resolução dele, se a cena pede uma.
    pub modo: Option<(String, Modo)>,
    /// HDR nos que o têm.
    pub hdr: bool,
    /// Por onde sai o som.
    pub som: Som,
}

#[cfg(test)]
pub mod testes {
    use super::*;
    use crate::monitores::cenas::MESA;

    pub const fn modo(largura: u32, altura: u32, hz: u32) -> Modo {
        Modo {
            largura,
            altura,
            hz,
        }
    }

    /// Um monitor de 27 polegadas com imagem e uma TV de 65 sem.
    pub fn mesa_e_tv() -> Computador {
        Computador {
            telas: vec![
                Tela {
                    id: "mesa".to_owned(),
                    nome: "Monitor".to_owned(),
                    polegadas: Some(27),
                    ativa: true,
                    modo: Some(modo(2560, 1440, 165)),
                    modos: vec![modo(2560, 1440, 165), modo(1920, 1080, 60)],
                    hdr: Some(false),
                    ..Tela::default()
                },
                Tela {
                    id: "tv".to_owned(),
                    nome: "TV".to_owned(),
                    polegadas: Some(65),
                    ..Tela::default()
                },
            ],
            saidas: vec![
                Saida {
                    id: "fone".to_owned(),
                    nome: "Fone".to_owned(),
                    do_monitor: None,
                },
                Saida {
                    id: "som da mesa".to_owned(),
                    nome: "Monitor (placa)".to_owned(),
                    do_monitor: Some("Monitor".to_owned()),
                },
            ],
            saida_em_uso: Some("fone".to_owned()),
        }
    }

    fn cenas() -> Cenas {
        Cenas::padrao(&mesa_e_tv().mesa_de_agora())
    }

    #[test]
    fn a_tv_e_o_maior_monitor_com_ou_sem_imagem() {
        let mut c = mesa_e_tv();
        assert_eq!(c.tv().map(|t| t.id.as_str()), Some("tv"));
        for tela in &mut c.telas {
            tela.ativa = !tela.ativa;
        }
        assert_eq!(c.tv().map(|t| t.id.as_str()), Some("tv"));
        assert_eq!(c.da_mesa().map(|t| t.id.as_str()), Some("mesa"));
        // Projetor não diz o tamanho.
        c.telas[0].polegadas = None;
        assert_eq!(c.tv().map(|t| t.id.as_str()), Some("mesa"));
        // A tela do notebook nunca é a TV.
        c.telas[0].interna = true;
        assert_eq!(c.tv().map(|t| t.id.as_str()), Some("tv"));
        c.telas.truncate(1);
        assert_eq!(c.tv(), None);
    }

    #[test]
    fn cada_imagem_acende_os_monitores_dela() {
        let c = mesa_e_tv();
        let telas = |imagem| {
            let mut cenas = cenas();
            cenas.mudar(3, |cena| cena.imagem = imagem);
            let plano = c.plano(cenas.cena(3)?)?;
            Some((plano.telas.join(" "), plano.iguais))
        };
        let certo = |ids: &str, iguais| Some((ids.to_owned(), iguais));
        assert_eq!(telas(Imagem::Mesa), certo("mesa", false));
        assert_eq!(telas(Imagem::Tv), certo("tv", false));
        assert_eq!(telas(Imagem::LadoALado), certo("mesa tv", false));
        assert_eq!(telas(Imagem::Igual), certo("mesa tv", true));
    }

    #[test]
    fn com_tres_monitores_a_mesa_sao_os_outros_dois() {
        let mut c = mesa_e_tv();
        c.telas.push(Tela {
            id: "segundo".to_owned(),
            polegadas: Some(24),
            ..Tela::default()
        });
        let cenas = cenas();
        let plano = c.plano(&cenas.lista()[0]).expect("a mesa");
        assert_eq!(plano.telas, ["mesa", "segundo"]);
    }

    #[test]
    fn sem_a_tv_so_a_mesa_da_para_escolher() {
        let mut c = mesa_e_tv();
        c.telas.truncate(1);
        let cenas = cenas();
        let falta: Vec<bool> = cenas.lista().iter().map(|x| c.falta_a_tv(x)).collect();
        assert_eq!(falta, [false, true, true]);
        assert!(c.plano(&cenas.lista()[2]).is_none());
    }

    #[test]
    fn a_mesa_comeca_com_o_som_em_uso_menos_se_for_o_da_tv() {
        let mut c = mesa_e_tv();
        assert_eq!(c.mesa_de_agora().som.map(|s| s.id).as_deref(), Some("fone"));
        c.saidas.push(Saida {
            id: "som da tv".to_owned(),
            nome: "TV (placa)".to_owned(),
            do_monitor: Some("TV".to_owned()),
        });
        c.saida_em_uso = Some("som da tv".to_owned());
        assert_eq!(c.mesa_de_agora().som, None);
    }

    #[test]
    fn a_saida_da_tv_se_acha_pelo_nome_ou_por_ser_a_que_sobra() {
        let mut c = mesa_e_tv();
        assert_eq!(c.saida_da_tv(), None);
        c.saidas.push(Saida {
            id: "som da tv".to_owned(),
            nome: "AV receiver".to_owned(),
            do_monitor: Some("Outro nome".to_owned()),
        });
        assert_eq!(c.saida_da_tv().map(|s| s.id.as_str()), Some("som da tv"));
        // Duas que sobram: não dá para saber.
        c.saidas.push(Saida {
            id: "mais uma".to_owned(),
            nome: String::new(),
            do_monitor: Some("Terceiro".to_owned()),
        });
        assert_eq!(c.saida_da_tv(), None);
    }

    #[test]
    fn a_cena_de_agora_e_a_da_imagem_e_a_ultima_escolhida_desempata() {
        let mut c = mesa_e_tv();
        let mut cenas = cenas();
        assert_eq!(c.cena_de_agora(&cenas, None), Some(MESA));
        // Outra cena com a mesma imagem e outro som.
        let trabalho = cenas.nova(MESA).expect("cabe");
        cenas.mudar(trabalho, |x| {
            x.som = Som::Saida(SaidaEscolhida::nova("som da mesa", ""))
        });
        assert_eq!(c.cena_de_agora(&cenas, None), Some(MESA));
        assert_eq!(c.cena_de_agora(&cenas, Some(trabalho)), Some(trabalho));
        c.saida_em_uso = Some("som da mesa".to_owned());
        assert_eq!(c.cena_de_agora(&cenas, None), Some(trabalho));
        // A última não vale se a imagem não é mais a dela.
        assert_eq!(c.cena_de_agora(&cenas, Some(3)), Some(trabalho));
        // Um arranjo que nenhuma cena tem: os dois com a mesma imagem.
        for tela in &mut c.telas {
            tela.ativa = true;
            tela.espelhada = true;
        }
        assert_eq!(c.cena_de_agora(&cenas, None), None);
        for tela in &mut c.telas {
            tela.espelhada = false;
        }
        assert_eq!(c.cena_de_agora(&cenas, None), Some(2));
    }

    #[test]
    fn estar_na_cena_e_bater_em_tudo() {
        let c = mesa_e_tv();
        let mut cenas = cenas();
        let bate = |cenas: &Cenas| c.esta_na(&cenas.lista()[0]);
        assert!(bate(&cenas));
        cenas.mudar(MESA, |x| x.hdr = true);
        assert!(!bate(&cenas));
        cenas.mudar(MESA, |x| {
            x.hdr = false;
            x.modo = Some(modo(1920, 1080, 60));
        });
        assert!(!bate(&cenas));
        cenas.mudar(MESA, |x| x.modo = Some(modo(2560, 1440, 165)));
        assert!(bate(&cenas));
        cenas.mudar(MESA, |x| {
            x.som = Som::Saida(SaidaEscolhida::nova("som da mesa", ""))
        });
        assert!(!bate(&cenas));
    }

    #[test]
    fn as_resolucoes_oferecidas_sao_poucas_e_da_proporcao_do_monitor() {
        let mut c = mesa_e_tv();
        c.telas[0].modos = vec![
            modo(2560, 1440, 165),
            modo(2560, 1440, 144),
            modo(2560, 1440, 120),
            modo(2560, 1440, 60),
            modo(1920, 1200, 60),
            modo(1920, 1080, 165),
            modo(1920, 1080, 75),
            modo(1366, 768, 60),
            modo(1024, 768, 60),
            modo(800, 450, 60),
        ];
        assert_eq!(
            c.resolucoes(Imagem::Mesa),
            [
                modo(2560, 1440, 165),
                modo(2560, 1440, 120),
                modo(2560, 1440, 60),
                modo(1920, 1080, 165),
                modo(1366, 768, 60),
            ]
        );
        assert!(c.resolucoes(Imagem::Tv).is_empty());
        assert!(c.resolucoes(Imagem::LadoALado).is_empty());
    }
}
