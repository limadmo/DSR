//! Som do PC no alto-falante do controle e medidor da voz do microfone, pelo
//! Bluetooth (issues 30, 31 e 15).
//!
//! Com a chave ligada, o aplicativo capta o que sai na saída de som padrão
//! do sistema e manda ao controle, comprimido em Opus, dentro do relatório
//! 0x36 ([`ds_nucleo::som`]). Não há driver: o controle não aparece como
//! saída de som no sistema, e o som continua saindo também na saída do PC.
//!
//! O caminho de cada quadro:
//!
//! 1. A captura recebe blocos do sistema, mistura os canais em um só e põe
//!    as amostras na [`Fila`].
//! 2. A cada 10,667 ms o [`Ritmo`] libera um quadro. O controle toca 480
//!    amostras nesse tempo, ou seja, 45 000 por segundo, e o sistema entrega
//!    48 000 (ou outra taxa): a fila reamostra por interpolação linear.
//! 3. O Opus comprime o quadro nos 200 bytes que o controle espera.
//!
//! Sem som por [`QUADROS_ATE_DORMIR`] quadros, o envio para, para não gastar
//! bateria nem ocupar o Bluetooth à toa, e volta sozinho quando o PC toca
//! algo.
//!
//! O mesmo fluxo mantém o microfone ligado ([`ds_nucleo::microfone`]): com o
//! medidor ligado, o envio não dorme no silêncio, e sem o som do PC cada
//! quadro é silêncio. A [`Escuta`] descomprime a voz que volta, só para medir.
//!
//! O som que o jogo manda ao DualSense de cabo virtual (issue 33) entra no
//! mesmo fluxo, por outra [`Fila`], de [`CANAIS_DO_JOGO`] canais: os dois
//! primeiros vão ao alto-falante, somados ao som do PC se ele estiver ligado,
//! e os dois últimos viram a háptica do mesmo relatório.
//!
//! Aqui fica a regra, igual em todo sistema: a fila, o ritmo, o ganho e o
//! silêncio. A captura, a compressão e a [`Escuta`] são de cada sistema e vêm
//! de [`crate::sistema::som_do_pc`]. Por ora só no Windows, onde a captura da
//! saída (loopback) não pede nenhuma instalação. Nos outros sistemas a
//! [`Transmissao`] não abre.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use ds_nucleo::haptica::{self, Amostra, Quadro as QuadroDeHaptica};
use ds_nucleo::som::{AMOSTRAS_POR_QUADRO, BYTES_DO_QUADRO, NANOSSEGUNDOS_POR_QUADRO};

/// Canais do som que o jogo manda ao DualSense de cabo: alto-falante esquerdo
/// e direito, atuador esquerdo e direito.
pub const CANAIS_DO_JOGO: usize = 4;
/// Amostras por segundo do som do jogo.
pub(crate) const TAXA_DO_JOGO: u32 = 48_000;
/// Amostras de som, já no ritmo do controle, em uma amostra de háptica.
const AMOSTRAS_POR_AMOSTRA_DE_HAPTICA: usize = AMOSTRAS_POR_QUADRO / haptica::AMOSTRAS_POR_QUADRO;

/// Maior volume que a interface oferece.
pub const VOLUME_MAXIMO: u8 = 100;

/// Tempo entre dois quadros.
const PERIODO: Duration = Duration::from_nanos(NANOSSEGUNDOS_POR_QUADRO);
/// Quadros de silêncio mandados de uma vez ao começar. Deixam o controle
/// adiantado em relação ao relógio, para o som não falhar quando um envio
/// atrasa alguns milissegundos.
pub(crate) const QUADROS_ADIANTADOS: u32 = 2;
/// Atraso a partir do qual o que ficou para trás é abandonado, em quadros.
/// Cobre as pausas do Bluetooth, que passam de 100 ms com um jogo aberto.
const ATRASO_MAXIMO_EM_QUADROS: u32 = 16;
/// Quadros que ficam na fila como margem: a captura entrega em blocos.
const QUADROS_DE_MARGEM: f64 = 2.0;
/// Quadros a partir dos quais a fila é cortada de volta à margem: a margem
/// mais o atraso que o ritmo ainda recupera.
const QUADROS_NO_MAXIMO: f64 = QUADROS_DE_MARGEM + ATRASO_MAXIMO_EM_QUADROS as f64;
/// Abaixo deste valor (de 0 a 1) a amostra conta como silêncio: -66 dB.
pub(crate) const LIMIAR_DE_SILENCIO: f32 = 0.0005;
/// Quadros seguidos de silêncio até o envio parar: uns 2 segundos.
pub(crate) const QUADROS_ATE_DORMIR: u32 = 188;

/// Um quadro pronto para o relatório 0x36.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pronto {
    /// Avança de um em um a cada quadro.
    pub contador: u8,
    /// O som, comprimido.
    pub som: [u8; BYTES_DO_QUADRO],
    /// A háptica do mesmo trecho.
    pub haptica: QuadroDeHaptica,
}

/// Por que a transmissão parou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parada {
    /// A saída de som padrão do sistema mudou: é só abrir de novo.
    Reabrir,
    /// Não deu para captar ou comprimir.
    Falha(String),
}

/// Amostras de entrada por amostra tocada, para uma captura a `taxa`
/// amostras por segundo.
fn passo_da_taxa(taxa: u32) -> f64 {
    let tocadas_por_segundo = AMOSTRAS_POR_QUADRO as f64 * 1e9 / NANOSSEGUNDOS_POR_QUADRO as f64;
    f64::from(taxa) / tocadas_por_segundo
}

/// Amostras à espera de envio, em `C` canais, com a reamostragem para o ritmo
/// do controle.
#[derive(Debug)]
pub(crate) struct Fila<const C: usize> {
    amostras: VecDeque<[f32; C]>,
    /// Amostras de entrada por amostra de saída.
    passo: f64,
    /// Onde cai a próxima amostra de saída, de 0 a 1, depois da primeira
    /// amostra da fila.
    fase: f64,
    /// Amostras que ficam como margem ao acordar e ao cortar.
    margem: usize,
    /// Acima disto, a fila é cortada de volta à margem.
    maximo: usize,
    /// Esperando a margem encher ([`Fila::tirar_com_margem`]).
    enchendo: bool,
}

impl<const C: usize> Fila<C> {
    pub(crate) fn nova(taxa: u32) -> Self {
        let passo = passo_da_taxa(taxa);
        let por_quadro = passo * AMOSTRAS_POR_QUADRO as f64;
        Self {
            amostras: VecDeque::new(),
            passo,
            fase: 0.0,
            margem: (por_quadro * QUADROS_DE_MARGEM) as usize,
            maximo: (por_quadro * QUADROS_NO_MAXIMO) as usize,
            enchendo: true,
        }
    }

    /// Guarda as amostras novas. Se ninguém está tirando (envio dormindo ou
    /// atrasado), as mais velhas saem.
    pub(crate) fn por(&mut self, novas: impl Iterator<Item = [f32; C]>) {
        self.amostras.extend(novas);
        if self.amostras.len() > self.maximo {
            self.cortar();
        }
    }

    /// Deixa só as amostras mais novas, do tamanho da margem.
    fn cortar(&mut self) {
        let sobra = self.amostras.len().saturating_sub(self.margem);
        self.amostras.drain(..sobra);
        self.fase = 0.0;
    }

    /// Diz se há som na fila. Se houver, deixa só o trecho mais novo, para o
    /// envio começar sem atraso; se não, esvazia.
    pub(crate) fn acordar(&mut self) -> bool {
        let com_som = pico(&self.amostras) > LIMIAR_DE_SILENCIO;
        self.enchendo = true;
        if com_som {
            self.cortar();
        } else {
            self.amostras.clear();
            self.fase = 0.0;
        }
        com_som
    }

    /// Tira um quadro, reamostrado. `false` se faltam amostras: aí nada é
    /// tirado e o quadro fica como estava.
    pub(crate) fn tirar(&mut self, quadro: &mut [[f32; C]; AMOSTRAS_POR_QUADRO]) -> bool {
        let ultima = self.fase + (AMOSTRAS_POR_QUADRO - 1) as f64 * self.passo;
        if self.amostras.len() < ultima as usize + 2 {
            return false;
        }
        for (i, saida) in quadro.iter_mut().enumerate() {
            let posicao = self.fase + i as f64 * self.passo;
            let antes = posicao as usize;
            let entre = (posicao - antes as f64) as f32;
            let a = self.amostras.get(antes).copied().unwrap_or([0.0; C]);
            let b = self.amostras.get(antes + 1).copied().unwrap_or(a);
            *saida = std::array::from_fn(|c| a[c] + (b[c] - a[c]) * entre);
        }
        let fim = self.fase + AMOSTRAS_POR_QUADRO as f64 * self.passo;
        let consumidas = (fim as usize).min(self.amostras.len());
        self.fase = fim - fim.floor();
        self.amostras.drain(..consumidas);
        true
    }

    /// Como [`Fila::tirar`], mas quem ficou sem amostras espera a margem
    /// encher antes de voltar. Sem isso, um atraso de quem põe viraria uma
    /// fileira de cortes curtos em vez de um só.
    pub(crate) fn tirar_com_margem(
        &mut self,
        quadro: &mut [[f32; C]; AMOSTRAS_POR_QUADRO],
    ) -> bool {
        if self.enchendo && self.amostras.len() < self.margem {
            return false;
        }
        self.enchendo = !self.tirar(quadro);
        !self.enchendo
    }
}

/// O som do jogo, das amostras do controle virtual para a [`Fila`]. O
/// `ganho` é o volume da placa de som virtual e vale só para o alto-falante:
/// baixar o som no Windows não tira a vibração.
pub(crate) fn amostras_do_jogo(
    amostras: &[[i16; CANAIS_DO_JOGO]],
    ganho: f32,
) -> impl Iterator<Item = [f32; CANAIS_DO_JOGO]> {
    amostras.iter().map(move |canais| {
        let [esquerda, direita, atuador_e, atuador_d] =
            canais.map(|a| f32::from(a) / -f32::from(i16::MIN));
        [esquerda * ganho, direita * ganho, atuador_e, atuador_d]
    })
}

/// Junta o som do PC com o do jogo num canal só. Do jogo vai a média dos dois
/// canais do alto-falante: o controle tem um só.
pub(crate) fn misturar(
    pc: &[[f32; 1]; AMOSTRAS_POR_QUADRO],
    ganho_do_pc: f32,
    jogo: &[[f32; CANAIS_DO_JOGO]; AMOSTRAS_POR_QUADRO],
) -> [f32; AMOSTRAS_POR_QUADRO] {
    let mut som = [0.0; AMOSTRAS_POR_QUADRO];
    for ((saida, [pc]), [esquerda, direita, ..]) in som.iter_mut().zip(pc).zip(jogo) {
        *saida = pc * ganho_do_pc + (esquerda + direita) / 2.0;
    }
    som
}

/// A háptica do quadro: cada amostra é a média do trecho de som que ela
/// cobre, porque os atuadores recebem 3000 amostras por segundo.
pub(crate) fn haptica_do_jogo(
    jogo: &[[f32; CANAIS_DO_JOGO]; AMOSTRAS_POR_QUADRO],
) -> QuadroDeHaptica {
    let mut amostras = [Amostra::SILENCIO; haptica::AMOSTRAS_POR_QUADRO];
    let (trechos, _) = jogo.as_chunks::<AMOSTRAS_POR_AMOSTRA_DE_HAPTICA>();
    for (amostra, trecho) in amostras.iter_mut().zip(trechos) {
        let media = |canal: fn(&[f32; CANAIS_DO_JOGO]) -> f32| {
            let soma: f32 = trecho.iter().map(canal).sum();
            let media = soma / AMOSTRAS_POR_AMOSTRA_DE_HAPTICA as f32;
            (media.clamp(-1.0, 1.0) * f32::from(i8::MAX)).round() as i8
        };
        *amostra = Amostra {
            esquerda: media(|[_, _, esquerda, _]| *esquerda),
            direita: media(|[_, _, _, direita]| *direita),
        };
    }
    QuadroDeHaptica::novo(amostras)
}

/// Quando sai cada quadro.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ritmo {
    proximo: Instant,
}

impl Ritmo {
    /// Começa adiantado: os primeiros [`QUADROS_ADIANTADOS`] quadros e mais
    /// um já estão na hora.
    pub(crate) fn comecar(agora: Instant) -> Self {
        Self {
            proximo: agora
                .checked_sub(PERIODO * QUADROS_ADIANTADOS)
                .unwrap_or(agora),
        }
    }

    /// Diz se já é hora de mais um quadro e, se for, marca o seguinte. O
    /// alvo anda de período em período a partir do começo, para o atraso de
    /// um envio não se somar ao do outro. Depois de uma parada longa, o que
    /// ficou para trás é abandonado.
    pub(crate) fn na_hora(&mut self, agora: Instant) -> bool {
        if agora < self.proximo {
            return false;
        }
        if agora - self.proximo > PERIODO * ATRASO_MAXIMO_EM_QUADROS {
            self.proximo = agora;
        }
        self.proximo += PERIODO;
        true
    }
}

/// Maior valor absoluto das amostras, em todos os canais.
pub(crate) fn pico<'a, const C: usize>(amostras: impl IntoIterator<Item = &'a [f32; C]>) -> f32 {
    amostras
        .into_iter()
        .flatten()
        .fold(0.0, |maior, a| a.abs().max(maior))
}

/// Ganho do volume da placa de som virtual, que o Windows manda em dB×256.
pub(crate) fn ganho_do_jogo((mudo, volume): (bool, i16)) -> f32 {
    if mudo {
        0.0
    } else {
        10.0_f32.powf(f32::from(volume) / (256.0 * 20.0))
    }
}

/// Ganho, de 0 a 1, para o volume escolhido.
pub(crate) fn ganho(volume: u8) -> f32 {
    f32::from(volume.min(VOLUME_MAXIMO)) / f32::from(VOLUME_MAXIMO)
}

pub use crate::sistema::som_do_pc::{Escuta, Transmissao, steam_aberta};

#[cfg(test)]
mod testes {
    use super::*;

    /// Fila a 48 kHz com `n` amostras de valor crescente: a amostra `i` vale
    /// `i`.
    fn fila_com_rampa(n: usize) -> Fila<1> {
        let mut fila = Fila::nova(48_000);
        fila.maximo = usize::MAX;
        fila.por((0..n).map(|i| [i as f32]));
        fila
    }

    #[test]
    fn a_48_khz_cada_quadro_leva_512_amostras() {
        let passo = passo_da_taxa(48_000);
        assert!((passo * AMOSTRAS_POR_QUADRO as f64 - 512.0).abs() < 1e-3);
        // A 45 kHz o som já está no ritmo do controle.
        assert!((passo_da_taxa(45_000) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn tirar_reamostra_em_linha_reta_e_consome_o_que_usou() {
        let mut fila = fila_com_rampa(2000);
        let mut quadro = [[0.0]; AMOSTRAS_POR_QUADRO];
        assert!(fila.tirar(&mut quadro));
        // Numa rampa, a interpolação linear dá a posição exata.
        let passo = passo_da_taxa(48_000) as f32;
        for (i, [valor]) in quadro.iter().enumerate() {
            assert!((valor - i as f32 * passo).abs() < 0.01, "amostra {i}");
        }
        // Três quadros seguidos consomem 3 × 512 amostras, sem perder a fase.
        assert!(fila.tirar(&mut quadro));
        assert!(fila.tirar(&mut quadro));
        assert_eq!(fila.amostras.len(), 2000 - 1536);
        let [primeira] = quadro.first().copied().unwrap_or([f32::NAN]);
        assert!((primeira - 1024.0).abs() < 0.01, "{primeira}");
    }

    #[test]
    fn sem_amostras_bastantes_nada_sai() {
        let mut fila = fila_com_rampa(500);
        let mut quadro = [[7.0]; AMOSTRAS_POR_QUADRO];
        assert!(!fila.tirar(&mut quadro));
        assert_eq!(fila.amostras.len(), 500);
        assert!(quadro.iter().all(|v| *v == [7.0]));
    }

    #[test]
    fn acordar_so_com_som_e_guarda_o_trecho_mais_novo() {
        let mut fila = Fila::nova(48_000);
        fila.por(std::iter::repeat_n([0.0], 3000));
        assert!(!fila.acordar());
        assert!(fila.amostras.is_empty());

        fila.por(std::iter::repeat_n([0.0], 3000));
        fila.por(std::iter::once([0.5]));
        assert!(fila.acordar());
        assert_eq!(fila.amostras.len(), fila.margem);
        assert_eq!(fila.amostras.back().copied(), Some([0.5]));
    }

    #[test]
    fn a_fila_cheia_perde_as_amostras_mais_velhas() {
        let mut fila = Fila::nova(48_000);
        fila.por((0..10_000).map(|i| [i as f32]));
        assert_eq!(fila.amostras.len(), fila.margem);
        assert_eq!(fila.amostras.back().copied(), Some([9_999.0]));
    }

    #[test]
    fn o_ritmo_comeca_adiantado_e_depois_segue_o_periodo() {
        let inicio = Instant::now() + Duration::from_secs(1);
        let mut ritmo = Ritmo::comecar(inicio);
        let de_uma_vez = (0..10).filter(|_| ritmo.na_hora(inicio)).count();
        assert_eq!(de_uma_vez as u32, QUADROS_ADIANTADOS + 1);
        // Em um segundo saem os quadros de um segundo: 93 ou 94.
        let mut quadros = 0;
        for milissegundo in 1..=1000 {
            let agora = inicio + Duration::from_millis(milissegundo);
            while ritmo.na_hora(agora) {
                quadros += 1;
            }
        }
        assert!((93..=94).contains(&quadros), "{quadros}");
    }

    #[test]
    fn depois_de_uma_parada_longa_o_ritmo_nao_despeja_quadros() {
        let inicio = Instant::now() + Duration::from_secs(1);
        let mut ritmo = Ritmo::comecar(inicio);
        while ritmo.na_hora(inicio) {}
        let depois = inicio + Duration::from_secs(3);
        let de_uma_vez = (0..1000).filter(|_| ritmo.na_hora(depois)).count();
        assert_eq!(de_uma_vez, 1);
    }

    #[test]
    fn ganho_e_pico() {
        assert_eq!(ganho(0), 0.0);
        assert_eq!(ganho(50), 0.5);
        assert_eq!(ganho(VOLUME_MAXIMO), 1.0);
        assert_eq!(ganho(255), 1.0);
        let mut quadro = [[0.0; 2]; AMOSTRAS_POR_QUADRO];
        assert_eq!(pico(&quadro), 0.0);
        quadro[100][1] = -0.25;
        assert_eq!(pico(&quadro), 0.25);
    }

    #[test]
    fn o_volume_do_windows_vira_ganho() {
        assert_eq!(ganho_do_jogo((false, 0)), 1.0);
        assert!((ganho_do_jogo((false, -20 * 256)) - 0.1).abs() < 1e-6);
        assert_eq!(ganho_do_jogo((true, 0)), 0.0);
    }

    #[test]
    fn sem_amostras_a_fila_do_jogo_espera_a_margem() {
        let mut fila = Fila::<CANAIS_DO_JOGO>::nova(TAXA_DO_JOGO);
        let mut quadro = [[0.0; CANAIS_DO_JOGO]; AMOSTRAS_POR_QUADRO];
        // Um quadro só ainda não é a margem.
        fila.por(std::iter::repeat_n([0.5; CANAIS_DO_JOGO], 600));
        assert!(!fila.tirar_com_margem(&mut quadro));
        fila.por(std::iter::repeat_n([0.5; CANAIS_DO_JOGO], 600));
        assert!(fila.tirar_com_margem(&mut quadro));
        assert!(fila.tirar_com_margem(&mut quadro));
        // Acabou: volta só com a margem cheia de novo.
        assert!(!fila.tirar_com_margem(&mut quadro));
        fila.por(std::iter::repeat_n([0.5; CANAIS_DO_JOGO], 600));
        assert!(!fila.tirar_com_margem(&mut quadro));
        fila.por(std::iter::repeat_n([0.5; CANAIS_DO_JOGO], 600));
        assert!(fila.tirar_com_margem(&mut quadro));
    }

    #[test]
    fn no_ritmo_do_windows_a_fila_do_jogo_nao_falha() {
        // O Windows entrega 480 amostras a cada 10 ms, e o controle gasta um
        // quadro a cada 10,667 ms: em um minuto, depois de encher, nenhum
        // quadro falta e nenhuma amostra é jogada fora.
        let inicio = Instant::now() + Duration::from_secs(1);
        let mut ritmo = Ritmo::comecar(inicio);
        let mut fila = Fila::<CANAIS_DO_JOGO>::nova(TAXA_DO_JOGO);
        let mut quadro = [[0.0; CANAIS_DO_JOGO]; AMOSTRAS_POR_QUADRO];
        let (mut comecou, mut faltas, mut maior) = (false, 0, 0);
        for ms in 0..60_000_u64 {
            if ms % 10 == 0 {
                fila.por(std::iter::repeat_n([0.5; CANAIS_DO_JOGO], 480));
            }
            maior = maior.max(fila.amostras.len());
            while ritmo.na_hora(inicio + Duration::from_millis(ms)) {
                let saiu = fila.tirar_com_margem(&mut quadro);
                comecou |= saiu;
                faltas += u32::from(comecou && !saiu);
            }
        }
        assert!(comecou);
        assert_eq!(faltas, 0);
        assert!(maior < fila.maximo, "{maior}");
    }

    #[test]
    fn o_volume_do_jogo_vale_para_o_som_e_nao_para_a_haptica() {
        let cheia = [i16::MIN; CANAIS_DO_JOGO];
        let amostras: Vec<_> = amostras_do_jogo(&[cheia], 0.5).collect();
        assert_eq!(amostras, [[-0.5, -0.5, -1.0, -1.0]]);
    }

    #[test]
    fn a_mistura_soma_o_pc_e_a_media_do_jogo() {
        let pc = [[0.5]; AMOSTRAS_POR_QUADRO];
        let jogo = [[0.5, 0.25, 1.0, 1.0]; AMOSTRAS_POR_QUADRO];
        let som = misturar(&pc, 0.5, &jogo);
        assert!(som.iter().all(|a| *a == 0.625));
    }

    #[test]
    fn a_haptica_leva_cada_atuador_no_seu_lado() {
        let mut jogo = [[1.0, 1.0, 0.0, 0.0]; AMOSTRAS_POR_QUADRO];
        // O som do alto-falante não treme o controle.
        assert_eq!(haptica_do_jogo(&jogo), QuadroDeHaptica::silencio());
        for canais in jogo.iter_mut().skip(AMOSTRAS_POR_AMOSTRA_DE_HAPTICA) {
            canais[2] = 1.0;
            canais[3] = -2.0;
        }
        let quadro = haptica_do_jogo(&jogo);
        let (primeira, resto) = quadro.amostras().split_first().expect("há amostras");
        assert_eq!(*primeira, Amostra::SILENCIO);
        let esperada = Amostra {
            esquerda: 127,
            direita: -127,
        };
        assert!(resto.iter().all(|a| *a == esperada));
    }
}
