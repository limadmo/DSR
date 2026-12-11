//! O DualSense modelado em 3D, por código.
//!
//! O corpo nasce do contorno medido para o desenho 2D: o contorno ganha
//! espessura, bordas redondas e empunhaduras que descem para o jogador. O
//! miolo escuro fica um pouco abaixo da casca, os analógicos ficam em poços
//! e os botões de ação, em rebaixos rasos. As teclas são peças separadas,
//! para poderem afundar, inclinar e girar sozinhas.
//!
//! As medidas estão em milímetros. O controle de verdade tem cerca de
//! 160 × 106 × 66 mm; o modelo segue essas proporções, sem copiar nenhum
//! arquivo de modelo de terceiros.

use super::campo::{Campo, em_mm};
use super::malha::{
    Grade, Malha, distancia_ao_poligono, extrusao, subtracao_suave, superficie, uniao_suave,
};
use super::vetor::{V3, suave, v3};
use crate::dualsense::{
    ACAO, AFASTAMENTO_DA_ACAO, ANALOGICOS, BOTAO_DO_MUDO, BOTAO_PS, BRACO, CREATE, DIRECIONAL,
    OMBRO_ESQUERDO, OPTIONS,
};

/// Quanto o miolo escuro fica abaixo da casca.
const REBAIXO_DO_MIOLO: f32 = 1.4;
/// Quanto o touchpad fica acima da casca.
const RELEVO_DO_TOUCHPAD: f32 = 0.5;
/// Raio do poço de cada analógico.
pub const RAIO_DO_POCO: f32 = 12.0;
/// Fundo do poço, abaixo do topo do corpo.
pub const FUNDO_DO_POCO: f32 = 4.5;
/// Raio de cada botão de ação.
const RAIO_DO_BOTAO: f32 = 5.0;
/// Ponto em torno do qual o analógico inclina, abaixo do topo do corpo.
pub const PIVO_DO_ANALOGICO: f32 = 14.0;
/// Eixo do gatilho L2, no plano yz (y, z): no alto, dentro da carcaça.
pub const DOBRADICA_DO_GATILHO: [f32; 2] = [4.0, -46.0];
/// Ângulo do gatilho no fim do curso, em radianos.
pub const CURSO_DO_GATILHO: f32 = 0.45;
/// Folga do vão do gatilho no corpo, em volta da lâmina.
const FOLGA_DO_VAO: f32 = 0.5;
/// Quantas posições da lâmina, do repouso ao fim do curso, cavam o vão.
const POSICOES_DO_VAO: u16 = 24;
/// Fundo da carcaça dos gatilhos, nas laterais de trás do corpo.
const FUNDO_DA_CARCACA: f32 = -22.0;
/// Altura do topo do gatilho, logo abaixo do ombro.
const TOPO_DO_GATILHO: f32 = 4.2;
/// Altura da ponta do gatilho.
const PONTA_DO_GATILHO: f32 = -20.0;
/// Faixa de altura do ombro.
const ALTURA_DO_OMBRO: [f32; 2] = [5.6, 11.2];

/// Centro da espessura do corpo: reto na frente e descendo nas empunhaduras.
pub fn meio(z: f32) -> f32 {
    4.0 - 30.0 * suave(-5.0, 60.0, z).powf(1.4)
}

/// Metade da espessura do corpo: as empunhaduras são mais grossas.
pub fn meia_espessura(z: f32) -> f32 {
    12.0 + 6.0 * suave(0.0, 40.0, z)
}

/// Raio das bordas: mais redondo nas empunhaduras.
fn raio_da_borda(z: f32) -> f32 {
    8.0 + 8.0 * suave(5.0, 40.0, z)
}

/// Fundo do corpo em (x, z). Nas laterais de trás ele desce até o fundo da
/// carcaça dos gatilhos e segue reto até emendar nas empunhaduras; no meio,
/// entre os gatilhos, o corpo fica fino.
fn fundo(x: f32, z: f32) -> f32 {
    let normal = meio(z) - meia_espessura(z);
    let lado = suave(28.0, 42.0, x.abs());
    // Quanto o fundo normal fica acima do fundo da carcaça, numa rampa sem
    // quina onde os dois se cruzam.
    let acima = normal - FUNDO_DA_CARCACA;
    let acima = 0.5 * (acima + acima.hypot(4.0));
    normal - lado * acima
}

/// Altura do topo do corpo em (x, z), longe das bordas.
pub fn topo(campo: &Campo, x: f32, z: f32) -> f32 {
    let [_, d_miolo, d_touchpad, _] = campo.amostrar(x, z);
    meio(z) + meia_espessura(z) - REBAIXO_DO_MIOLO * suave(1.1, -1.1, d_miolo)
        + RELEVO_DO_TOUCHPAD * suave(0.4, -0.4, d_touchpad)
}

/// As formas que viram malha. Cada peça do controle usa uma delas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forma {
    /// O corpo inteiro, com casca, miolo, touchpad e barra de luz.
    Corpo,
    /// Um braço do direcional, apontando para +x.
    Braco,
    /// Um botão de ação.
    Acao,
    /// Um analógico, com a haste.
    Analogico,
    /// O botão PS.
    Ps,
    /// O botão do mudo.
    Mudo,
    /// Create ou Options.
    Pilula,
    /// O ombro L1 (o R1 é o espelho).
    Ombro,
    /// O gatilho L2 (o R2 é o espelho).
    Gatilho,
}

impl Forma {
    /// Todas, na ordem em que ficam no modelo.
    pub const TODAS: [Self; 9] = [
        Self::Corpo,
        Self::Braco,
        Self::Acao,
        Self::Analogico,
        Self::Ps,
        Self::Mudo,
        Self::Pilula,
        Self::Ombro,
        Self::Gatilho,
    ];
}

/// Onde cada tecla fica sobre o corpo, já na altura do topo.
#[derive(Debug, Clone, Copy)]
pub struct Encaixes {
    /// Centro do direcional.
    pub direcional: V3,
    /// Centro dos botões de ação.
    pub acao: V3,
    /// Afastamento de cada botão de ação até o centro.
    pub afastamento_da_acao: f32,
    /// Centro dos dois analógicos.
    pub analogicos: [V3; 2],
    /// Botão PS.
    pub ps: V3,
    /// Botão do mudo.
    pub mudo: V3,
    /// Create e Options.
    pub create_e_options: [V3; 2],
}

/// Nível de detalhe das malhas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detalhe {
    /// Para a tela.
    Final,
    /// Grosso e rápido, para os testes.
    #[cfg_attr(not(test), allow(dead_code))]
    Rascunho,
}

/// O modelo inteiro, pronto para ir à placa de vídeo.
#[derive(Debug, Clone)]
pub struct Modelo {
    /// Campo de distâncias visto de cima.
    pub campo: Campo,
    /// Uma malha por [`Forma`], na ordem de [`Forma::TODAS`].
    pub malhas: Vec<Malha>,
    /// Onde as teclas ficam.
    pub encaixes: Encaixes,
    /// Pontos da casca de fora, para a câmera enquadrar o controle inteiro.
    pub casco: Vec<V3>,
}

impl Modelo {
    /// Malha de uma forma.
    #[cfg(test)]
    pub fn malha(&self, forma: Forma) -> &Malha {
        &self.malhas[forma as usize]
    }
}

/// Monta o modelo. Na qualidade final leva alguns décimos de segundo; por
/// isso a interface monta numa thread à parte.
pub fn montar(detalhe: Detalhe) -> Modelo {
    let (passo_do_campo, passo_do_corpo, passo_das_pecas) = match detalhe {
        Detalhe::Final => (0.4, 0.6, 0.2),
        Detalhe::Rascunho => (2.0, 3.0, 0.8),
    };
    let campo = Campo::montar(passo_do_campo);
    let no_topo = |p: eframe::egui::Pos2| {
        let [x, z] = em_mm(p);
        v3(x, topo(&campo, x, z), z)
    };
    let encaixes = Encaixes {
        direcional: no_topo(DIRECIONAL),
        acao: no_topo(ACAO),
        afastamento_da_acao: AFASTAMENTO_DA_ACAO / super::campo::UNIDADES_POR_MM,
        analogicos: ANALOGICOS.map(no_topo),
        ps: no_topo(BOTAO_PS),
        mudo: no_topo(BOTAO_DO_MUDO),
        create_e_options: [no_topo(CREATE), no_topo(OPTIONS)],
    };

    let corpo = {
        let sdf = |p: V3| distancia_ao_corpo(&campo, &encaixes, p);
        let mut malha = superficie(
            &sdf,
            &Grade {
                minimo: v3(-80.0, -46.0, -55.0),
                maximo: v3(80.0, 20.0, 56.0),
                passo: passo_do_corpo,
            },
            Some(6.0),
        );
        for v in &mut malha.vertices {
            v.altura = v.posicao.y - meio(v.posicao.z);
        }
        malha
    };

    let peca = |sdf: &dyn Fn(V3) -> f32, minimo: V3, maximo: V3| {
        superficie(
            sdf,
            &Grade {
                minimo,
                maximo,
                passo: passo_das_pecas,
            },
            None,
        )
    };

    let braco: Vec<[f32; 2]> = BRACO
        .iter()
        .map(|[u, w]| {
            [
                u / super::campo::UNIDADES_POR_MM,
                w / super::campo::UNIDADES_POR_MM,
            ]
        })
        .collect();
    let ombro: Vec<[f32; 2]> = OMBRO_ESQUERDO
        .iter()
        .map(|&[x, y]| {
            let [x, z] = em_mm(eframe::egui::pos2(x, y));
            [x, z - 4.5]
        })
        .collect();

    let malhas = vec![
        corpo,
        peca(
            &|p| extrusao(distancia_ao_poligono(&braco, p.x, p.z), p.y, -1.5, 2.2, 1.0),
            v3(1.5, -2.2, -5.6),
            v3(13.2, 3.0, 5.6),
        ),
        peca(&botao_de_acao, v3(-5.8, -2.2, -5.8), v3(5.8, 3.0, 5.8)),
        peca(&analogico, v3(-9.4, -5.8, -9.4), v3(9.4, 8.4, 9.4)),
        peca(
            &|p| extrusao(p.x.hypot(p.z) - 4.3, p.y, -1.0, 1.6, 0.9),
            v3(-5.0, -1.8, -5.0),
            v3(5.0, 2.4, 5.0),
        ),
        peca(
            &|p| extrusao(capsula(p.x, p.z, 3.3) - 1.7, p.y, -1.0, 1.3, 0.9),
            v3(-5.8, -1.8, -2.5),
            v3(5.8, 2.1, 2.5),
        ),
        peca(
            &|p| extrusao(capsula(p.z, p.x, 1.4) - 1.25, p.y, -1.0, 1.4, 0.9),
            v3(-2.1, -1.8, -3.5),
            v3(2.1, 2.2, 3.5),
        ),
        peca(
            &|p| {
                let [baixo, alto] = ALTURA_DO_OMBRO;
                extrusao(
                    distancia_ao_poligono(&ombro, p.x, p.z),
                    p.y,
                    baixo,
                    alto,
                    2.4,
                )
            },
            v3(-70.0, 4.6, -57.5),
            v3(-30.0, 12.2, -42.0),
        ),
        peca(&gatilho, v3(-62.0, -22.0, -59.5), v3(-39.0, 6.0, -36.0)),
    ];
    debug_assert_eq!(malhas.len(), Forma::TODAS.len());
    let casco = casco(&malhas, &encaixes);
    Modelo {
        campo,
        malhas,
        encaixes,
        casco,
    }
}

/// Uns 600 pontos da casca: corpo, ombros e gatilhos dos dois lados e o topo
/// dos analógicos.
fn casco(malhas: &[Malha], encaixes: &Encaixes) -> Vec<V3> {
    let mut pontos = Vec::new();
    let mut pegar = |malha: &Malha, quantos: usize, espelhar: bool| {
        let passo = (malha.vertices.len() / quantos.max(1)).max(1);
        for v in malha.vertices.iter().step_by(passo) {
            pontos.push(v.posicao);
            if espelhar {
                pontos.push(v3(-v.posicao.x, v.posicao.y, v.posicao.z));
            }
        }
    };
    pegar(&malhas[Forma::Corpo as usize], 400, false);
    pegar(&malhas[Forma::Ombro as usize], 40, true);
    pegar(&malhas[Forma::Gatilho as usize], 60, true);
    for centro in encaixes.analogicos {
        for (dx, dz) in [(-8.4, 0.0), (8.4, 0.0), (0.0, -8.4), (0.0, 8.4)] {
            pontos.push(centro + v3(dx, 7.6, dz));
        }
    }
    pontos
}

/// Distância até o corpo do controle.
pub fn distancia_ao_corpo(campo: &Campo, encaixes: &Encaixes, p: V3) -> f32 {
    let [d, d_miolo, d_touchpad, _] = campo.amostrar(p.x, p.z);
    let topo = meio(p.z) + meia_espessura(p.z) - REBAIXO_DO_MIOLO * suave(1.1, -1.1, d_miolo)
        + RELEVO_DO_TOUCHPAD * suave(0.4, -0.4, d_touchpad);
    let mut s = extrusao(d, p.y, fundo(p.x, p.z), topo, raio_da_borda(p.z));
    // Poços dos analógicos.
    for centro in encaixes.analogicos {
        let raio = (p.x - centro.x).hypot(p.z - centro.z);
        let poco = (raio - RAIO_DO_POCO).max(centro.y - FUNDO_DO_POCO - p.y);
        s = subtracao_suave(s, poco, 2.0);
    }
    // Rebaixos rasos em volta dos botões de ação.
    let a = encaixes.afastamento_da_acao;
    for (dx, dz) in [(0.0, -a), (a, 0.0), (0.0, a), (-a, 0.0)] {
        let raio = (p.x - encaixes.acao.x - dx).hypot(p.z - encaixes.acao.z - dz);
        let rebaixo = (raio - RAIO_DO_BOTAO - 0.7).max(encaixes.acao.y - 0.8 - p.y);
        s = subtracao_suave(s, rebaixo, 0.5);
    }
    // Vão por onde os gatilhos entram no corpo ao serem apertados.
    match vao_do_gatilho(p) {
        Some(vao) => subtracao_suave(s, vao - FOLGA_DO_VAO, 0.8),
        None => s,
    }
}

/// Distância ao volume que a lâmina do L2 (e, espelhada, a do R2) varre do
/// repouso ao fim do curso. O corpo perde esse volume: sem ele, a ponta da
/// lâmina entra na empunhadura ao ser apertada, e o corpo aparece por cima
/// dela como um buraco (issue 36). `None` longe dos gatilhos.
fn vao_do_gatilho(p: V3) -> Option<f32> {
    // O R2 é o espelho do L2.
    let q = v3(-p.x.abs(), p.y, p.z);
    // Longe dos gatilhos, nada a cavar.
    if !(-65.0..=-35.0).contains(&q.x)
        || !(-27.0..=10.0).contains(&q.y)
        || !(-65.0..=-16.0).contains(&q.z)
    {
        return None;
    }
    let [dy, dz] = DOBRADICA_DO_GATILHO;
    (0..=POSICOES_DO_VAO)
        .map(|i| {
            // Desfaz o giro do gatilho apertado (ver `pose::instancias`).
            let (s, c) = (CURSO_DO_GATILHO * f32::from(i) / f32::from(POSICOES_DO_VAO)).sin_cos();
            let (y, z) = (q.y - dy, q.z - dz);
            gatilho(v3(q.x, dy + c * y - s * z, dz + s * y + c * z))
        })
        .reduce(f32::min)
}

/// Botão de ação: baixo, com o topo levemente abaulado.
fn botao_de_acao(p: V3) -> f32 {
    const TOPO: f32 = 2.2;
    const RAIO_DA_CUPULA: f32 = 24.0;
    let cilindro = extrusao(p.x.hypot(p.z) - RAIO_DO_BOTAO, p.y, -1.5, TOPO, 1.0);
    let cupula = (p - v3(0.0, TOPO - RAIO_DA_CUPULA, 0.0)).length() - RAIO_DA_CUPULA;
    intersecao_suave(cilindro, cupula, 0.6)
}

/// Analógico: haste fina e cabeça com o topo côncavo. A origem é o centro do
/// poço, na altura do topo do corpo.
fn analogico(p: V3) -> f32 {
    let raio = p.x.hypot(p.z);
    let cabeca = extrusao(raio - 8.4, p.y, 2.2, 7.6, 2.2);
    let covinha = (p - v3(0.0, 7.6 + 30.0 - 1.1, 0.0)).length() - 30.0;
    let cabeca = subtracao_suave(cabeca, covinha, 0.6);
    let haste = extrusao(raio - 3.4, p.y, -5.0, 3.5, 0.5);
    uniao_suave(cabeca, haste, 1.0)
}

/// Gatilho L2: uma lâmina maciça que sai de dentro da carcaça, logo abaixo do
/// ombro. Vista de lado, a face de trás é côncava, para o dedo, e a ponta se
/// abre um pouco para trás. A parte da frente fica escondida no corpo; ao
/// apertar, a lâmina gira para dentro dele.
fn gatilho(p: V3) -> f32 {
    // Círculo da face de trás, no plano yz (y, z).
    const CENTRO: [f32; 2] = [-6.0, -86.0];
    const RAIO: f32 = 32.0;
    let face = RAIO - (p.y - CENTRO[0]).hypot(p.z - CENTRO[1]);
    let ponta = PONTA_DO_GATILHO - p.y;
    let topo = p.y - TOPO_DO_GATILHO;
    let dentro = p.z + 38.0;
    let perfil = intersecao_suave(face, ponta, 5.0);
    let perfil = intersecao_suave(perfil, topo, 1.2).max(dentro);
    // A lâmina afina um pouco para a ponta.
    let meia_largura = 10.5 - 1.5 * suave(TOPO_DO_GATILHO, PONTA_DO_GATILHO, p.y);
    extrusao(perfil, p.x + 50.5, -meia_largura, meia_largura, 3.5)
}

/// Interseção suave: o que está dentro de `a` e de `b`, com a quina
/// arredondada em `k`.
fn intersecao_suave(a: f32, b: f32, k: f32) -> f32 {
    subtracao_suave(a, -b, k)
}

/// Distância até um segmento no eixo `a`, de `-metade` a `metade`.
fn capsula(a: f32, b: f32, metade: f32) -> f32 {
    (a.abs() - metade).max(0.0).hypot(b)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::controle3d::vetor::M4;

    #[test]
    fn o_modelo_tem_todas_as_formas() {
        let modelo = montar(Detalhe::Rascunho);
        assert_eq!(modelo.malhas.len(), Forma::TODAS.len());
        for forma in Forma::TODAS {
            let malha = modelo.malha(forma);
            assert!(!malha.indices.is_empty(), "{forma:?} sem triângulos");
            assert!(
                malha
                    .indices
                    .iter()
                    .all(|&i| (i as usize) < malha.vertices.len())
            );
        }
    }

    #[test]
    fn o_corpo_tem_o_tamanho_de_um_dualsense() {
        let modelo = montar(Detalhe::Rascunho);
        let corpo = modelo.malha(Forma::Corpo);
        let (mut minimo, mut maximo) = (
            v3(f32::MAX, f32::MAX, f32::MAX),
            v3(f32::MIN, f32::MIN, f32::MIN),
        );
        for v in &corpo.vertices {
            let p = v.posicao;
            minimo = v3(minimo.x.min(p.x), minimo.y.min(p.y), minimo.z.min(p.z));
            maximo = v3(maximo.x.max(p.x), maximo.y.max(p.y), maximo.z.max(p.z));
        }
        let tamanho = maximo - minimo;
        assert!((150.0..170.0).contains(&tamanho.x), "largura {}", tamanho.x);
        assert!(
            (95.0..112.0).contains(&tamanho.z),
            "profundidade {}",
            tamanho.z
        );
        assert!((40.0..66.0).contains(&tamanho.y), "altura {}", tamanho.y);
        // É simétrico.
        assert!((minimo.x + maximo.x).abs() < 3.0);
    }

    #[test]
    fn as_teclas_ficam_em_cima_do_corpo() {
        let modelo = montar(Detalhe::Rascunho);
        let e = modelo.encaixes;
        for p in [e.direcional, e.acao, e.ps, e.mudo] {
            // Logo abaixo do encaixe é corpo; logo acima, não.
            assert!(distancia_ao_corpo(&modelo.campo, &e, p - v3(0.0, 2.5, 0.0)) < 0.0);
            assert!(distancia_ao_corpo(&modelo.campo, &e, p + v3(0.0, 2.0, 0.0)) > 0.0);
        }
        // O centro de cada analógico é o fundo de um poço.
        for p in e.analogicos {
            assert!(distancia_ao_corpo(&modelo.campo, &e, p - v3(0.0, 2.0, 0.0)) > 0.0);
            assert!(
                distancia_ao_corpo(&modelo.campo, &e, p - v3(0.0, FUNDO_DO_POCO + 1.5, 0.0)) < 0.0
            );
        }
        // O miolo fica abaixo da casca.
        assert!(e.ps.y < e.direcional.y);
        // Os analógicos são simétricos.
        assert!((e.analogicos[0].x + e.analogicos[1].x).abs() < 0.01);
    }

    #[test]
    fn o_gatilho_sai_de_dentro_da_carcaca() {
        let modelo = montar(Detalhe::Rascunho);
        let corpo = |p| distancia_ao_corpo(&modelo.campo, &modelo.encaixes, p);
        // Nada fica pendurado abaixo da carcaça.
        let mais_baixo = modelo
            .malha(Forma::Gatilho)
            .vertices
            .iter()
            .map(|v| v.posicao.y)
            .fold(f32::MAX, f32::min);
        assert!(mais_baixo > FUNDO_DA_CARCACA - 0.5, "{mais_baixo}");
        // A frente da lâmina fica no vão do corpo, com corpo à frente dele; a
        // face de trás fica fora.
        let frente = v3(-50.5, -8.0, -40.0);
        assert!(gatilho(frente) < 0.0 && vao_do_gatilho(frente).is_some_and(|v| v < 0.0));
        assert!(corpo(v3(-50.5, -8.0, -30.0)) < 0.0);
        let face = v3(-50.5, -8.0, -53.0);
        assert!(gatilho(face) < 0.0 && corpo(face) > 0.0);
        // No meio, entre os gatilhos, o corpo continua fino.
        assert!(corpo(v3(0.0, -14.0, -40.0)) > 0.0);
        // Nas laterais de trás, o fundo desce até a carcaça (o vão do
        // gatilho é cavado depois).
        assert!(fundo(-50.5, -40.0) < -14.0);
    }

    #[test]
    fn a_lamina_apertada_nao_fura_no_corpo() {
        // Issue 36: com o curso alto, a ponta entrava na empunhadura e o
        // corpo aparecia por cima da lâmina, como um buraco.
        let modelo = montar(Detalhe::Rascunho);
        let corpo = |p| distancia_ao_corpo(&modelo.campo, &modelo.encaixes, p);
        let [dy, dz] = DOBRADICA_DO_GATILHO;
        let dobradica = v3(0.0, dy, dz);
        let malha = modelo.malha(Forma::Gatilho);
        // A parte da lâmina que se vê em repouso.
        let visiveis: Vec<V3> = malha
            .vertices
            .iter()
            .map(|v| v.posicao)
            .filter(|&p| corpo(p) > FOLGA_DO_VAO)
            .collect();
        assert!(visiveis.len() > 100, "{}", visiveis.len());
        for passo in 0..=20u8 {
            let curso = f32::from(passo) / 20.0;
            let giro = M4::translacao(dobradica)
                * M4::giro_x(-CURSO_DO_GATILHO * curso)
                * M4::translacao(-dobradica);
            for &p in &visiveis {
                for lado in [1.0, -1.0] {
                    let q = giro.ponto(p);
                    let q = v3(q.x * lado, q.y, q.z);
                    assert!(
                        corpo(q) > -0.2,
                        "curso {curso}: {q:?} dentro do corpo ({})",
                        corpo(q)
                    );
                }
            }
        }
    }
}
