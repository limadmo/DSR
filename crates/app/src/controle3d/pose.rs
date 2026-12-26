//! Onde cada peça está a cada quadro, e a câmera que gira até a tecla em uso.

use std::f32::consts::{PI, TAU};

use ds_nucleo::entrada::{Direcional, Entrada};

use super::modelo::{CURSO_DO_GATILHO, DOBRADICA_DO_GATILHO, Encaixes, Forma, PIVO_DO_ANALOGICO};
use super::vetor::{M4, V3, v3};

/// As peças que se mexem, na ordem das instâncias depois do corpo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Peca {
    /// Direcional para cima.
    Cima,
    /// Direcional para a direita.
    Direita,
    /// Direcional para baixo.
    Baixo,
    /// Direcional para a esquerda.
    Esquerda,
    /// Triângulo.
    Triangulo,
    /// Círculo.
    Circulo,
    /// Xis.
    Xis,
    /// Quadrado.
    Quadrado,
    /// Analógico esquerdo (apertar é o L3).
    AnalogicoEsquerdo,
    /// Analógico direito (apertar é o R3).
    AnalogicoDireito,
    /// Botão PS.
    Ps,
    /// Mudo.
    Mudo,
    /// Create.
    Create,
    /// Options.
    Options,
    /// L1.
    L1,
    /// R1.
    R1,
    /// L2 (clique no fim do curso).
    L2,
    /// R2 (clique no fim do curso).
    R2,
}

impl Peca {
    /// Todas, na ordem das instâncias.
    pub const TODAS: [Self; 18] = [
        Self::Cima,
        Self::Direita,
        Self::Baixo,
        Self::Esquerda,
        Self::Triangulo,
        Self::Circulo,
        Self::Xis,
        Self::Quadrado,
        Self::AnalogicoEsquerdo,
        Self::AnalogicoDireito,
        Self::Ps,
        Self::Mudo,
        Self::Create,
        Self::Options,
        Self::L1,
        Self::R1,
        Self::L2,
        Self::R2,
    ];

    /// A peça está apertada nesta entrada?
    pub fn apertada(self, e: &Entrada) -> bool {
        let b = e.botoes;
        let d = e.direcional;
        match self {
            Self::Cima => matches!(
                d,
                Direcional::Cima | Direcional::CimaDireita | Direcional::CimaEsquerda
            ),
            Self::Direita => matches!(
                d,
                Direcional::Direita | Direcional::CimaDireita | Direcional::BaixoDireita
            ),
            Self::Baixo => matches!(
                d,
                Direcional::Baixo | Direcional::BaixoDireita | Direcional::BaixoEsquerda
            ),
            Self::Esquerda => matches!(
                d,
                Direcional::Esquerda | Direcional::CimaEsquerda | Direcional::BaixoEsquerda
            ),
            Self::Triangulo => b.triangulo(),
            Self::Circulo => b.circulo(),
            Self::Xis => b.xis(),
            Self::Quadrado => b.quadrado(),
            Self::AnalogicoEsquerdo => b.l3(),
            Self::AnalogicoDireito => b.r3(),
            Self::Ps => b.ps(),
            Self::Mudo => b.mudo(),
            Self::Create => b.create(),
            Self::Options => b.options(),
            Self::L1 => b.l1(),
            Self::R1 => b.r1(),
            Self::L2 => b.l2(),
            Self::R2 => b.r2(),
        }
    }

    /// Lado do controle para onde a câmera vai quando a peça é usada.
    const fn foco(self) -> Foco {
        match self {
            Self::Cima | Self::Direita | Self::Baixo | Self::Esquerda | Self::AnalogicoEsquerdo => {
                Foco::Esquerda
            }
            Self::Triangulo
            | Self::Circulo
            | Self::Xis
            | Self::Quadrado
            | Self::AnalogicoDireito => Foco::Direita,
            Self::Ps | Self::Mudo | Self::Create | Self::Options => Foco::Centro,
            Self::L1 | Self::L2 => Foco::CostasEsquerda,
            Self::R1 | Self::R2 => Foco::CostasDireita,
        }
    }
}

/// Instâncias de cada forma, na ordem de [`Forma::TODAS`]: o corpo e as
/// peças de [`Peca::TODAS`], com os gatilhos no fim.
pub const INSTANCIAS_POR_FORMA: [(Forma, u32, u32); 9] = [
    (Forma::Corpo, 0, 1),
    (Forma::Braco, 1, 5),
    (Forma::Acao, 5, 9),
    (Forma::Analogico, 9, 11),
    (Forma::Ps, 11, 12),
    (Forma::Mudo, 12, 13),
    (Forma::Pilula, 13, 15),
    (Forma::Ombro, 15, 17),
    (Forma::Gatilho, 17, 19),
];

/// Uma cópia de uma forma, com o lugar, a cor e o jeito de pintar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Instancia {
    /// Do espaço da forma para o espaço do controle.
    pub modelo: M4,
    /// Cor de base (linear), ou a cor do símbolo nos botões de ação.
    pub cor: [f32; 4],
    /// Material, brilho de tecla apertada (0 a 1), símbolo e LED aceso.
    pub parametros: [f32; 4],
}

/// Materiais que o sombreador sabe pintar.
pub mod material {
    /// O corpo, pintado pelo campo visto de cima.
    pub const CORPO: f32 = 0.0;
    /// Plástico liso.
    pub const LISO: f32 = 1.0;
    /// Botão de ação translúcido, com símbolo.
    pub const ACAO: f32 = 2.0;
    /// Borracha do analógico, com a textura de pontos.
    pub const ANALOGICO: f32 = 3.0;
}

/// Símbolos desenhados pelo sombreador no topo das peças.
pub mod simbolo {
    /// Nenhum.
    pub const NENHUM: f32 = 0.0;
    /// Triângulo.
    pub const TRIANGULO: f32 = 1.0;
    /// Círculo.
    pub const CIRCULO: f32 = 2.0;
    /// Xis.
    pub const XIS: f32 = 3.0;
    /// Quadrado.
    pub const QUADRADO: f32 = 4.0;
    /// Seta gravada no braço do direcional.
    pub const SETA: f32 = 5.0;
    /// Faixa do LED do mudo.
    pub const MUDO: f32 = 6.0;
    /// Anel com um X aceso em verde, no estilo do botão Guia do Xbox.
    pub const XBOX: f32 = 7.0;
}

/// Estado das peças num quadro, já animado.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EstadoDasPecas {
    /// Quanto cada peça de [`Peca::TODAS`] está apertada, de 0 a 1.
    pub apertos: [f32; 18],
    /// Analógicos: x (direita positiva) e y (para o jogador positivo), de -1 a 1.
    pub analogicos: [[f32; 2]; 2],
    /// Curso dos gatilhos, de 0 a 1.
    pub gatilhos: [f32; 2],
    /// LED do mudo aceso.
    pub led_do_mudo: bool,
    /// O botão PS no estilo do botão Guia do Xbox.
    pub botao_xbox: bool,
    /// Frente e lados do controle inteiro, em radianos (tela Testar).
    pub inclinacao: [f32; 2],
}

impl EstadoDasPecas {
    /// Tudo solto e parado.
    pub const PARADO: Self = Self {
        apertos: [0.0; 18],
        analogicos: [[0.0; 2]; 2],
        gatilhos: [0.0; 2],
        led_do_mudo: false,
        botao_xbox: false,
        inclinacao: [0.0; 2],
    };
}

/// Cores das peças, lineares.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoresDasPecas {
    /// Direcional, Create, Options e mudo.
    pub tecla: [f32; 4],
    /// Analógicos e botão PS.
    pub analogico: [f32; 4],
    /// Ombros.
    pub ombro: [f32; 4],
    /// Gatilhos.
    pub gatilho: [f32; 4],
    /// Cor de cada símbolo aceso: triângulo, círculo, xis e quadrado.
    pub simbolos: [[f32; 4]; 4],
}

/// Ponto em torno do qual o controle inteiro inclina: o meio do corpo.
const PIVO_DA_INCLINACAO: V3 = V3 {
    x: 0.0,
    y: -12.0,
    z: 0.0,
};
/// Ângulo máximo do analógico, em radianos.
const INCLINACAO_DO_ANALOGICO: f32 = 0.36;

/// Monta as 19 instâncias: o corpo e as peças, na ordem de
/// [`INSTANCIAS_POR_FORMA`].
pub fn instancias(e: &Encaixes, estado: &EstadoDasPecas, cores: &CoresDasPecas) -> Vec<Instancia> {
    let aperto = |peca: Peca| estado.apertos[peca as usize];
    let liso = |modelo: M4, cor: [f32; 4], peca: Peca, simbolo: f32| Instancia {
        modelo,
        cor,
        parametros: [material::LISO, aperto(peca), simbolo, 0.0],
    };
    let mut saida = Vec::with_capacity(19);
    saida.push(Instancia {
        modelo: M4::IDENTIDADE,
        cor: [1.0; 4],
        parametros: [material::CORPO, 0.0, 0.0, 0.0],
    });

    // Direcional: o braço da forma aponta para +x; giramos para cada lado.
    for (peca, angulo) in [
        (Peca::Cima, PI / 2.0),
        (Peca::Direita, 0.0),
        (Peca::Baixo, -PI / 2.0),
        (Peca::Esquerda, PI),
    ] {
        let t = aperto(peca);
        let m = M4::translacao(e.direcional)
            * M4::giro_y(angulo)
            * M4::giro_z(-0.12 * t)
            * M4::translacao(v3(0.0, -0.7 * t, 0.0));
        saida.push(liso(m, cores.tecla, peca, simbolo::SETA));
    }

    // Botões de ação.
    let a = e.afastamento_da_acao;
    for (indice, (peca, deslocamento, simbolo)) in [
        (Peca::Triangulo, v3(0.0, 0.0, -a), simbolo::TRIANGULO),
        (Peca::Circulo, v3(a, 0.0, 0.0), simbolo::CIRCULO),
        (Peca::Xis, v3(0.0, 0.0, a), simbolo::XIS),
        (Peca::Quadrado, v3(-a, 0.0, 0.0), simbolo::QUADRADO),
    ]
    .into_iter()
    .enumerate()
    {
        let t = aperto(peca);
        saida.push(Instancia {
            modelo: M4::translacao(e.acao + deslocamento + v3(0.0, -1.1 * t, 0.0)),
            cor: cores.simbolos[indice],
            parametros: [material::ACAO, t, simbolo, 0.0],
        });
    }

    // Analógicos: inclinam em torno de um pivô abaixo do corpo e afundam no clique.
    for (lado, peca) in [Peca::AnalogicoEsquerdo, Peca::AnalogicoDireito]
        .into_iter()
        .enumerate()
    {
        let [x, y] = estado.analogicos[lado].map(|v| v.clamp(-1.0, 1.0));
        let t = aperto(peca);
        let pivo = v3(0.0, -PIVO_DO_ANALOGICO, 0.0);
        let m = M4::translacao(e.analogicos[lado])
            * M4::translacao(pivo)
            * M4::giro_x(y * INCLINACAO_DO_ANALOGICO)
            * M4::giro_z(-x * INCLINACAO_DO_ANALOGICO)
            * M4::translacao(-pivo)
            * M4::translacao(v3(0.0, -1.2 * t, 0.0));
        saida.push(Instancia {
            modelo: m,
            cor: cores.analogico,
            parametros: [material::ANALOGICO, t, simbolo::NENHUM, 0.0],
        });
    }

    // Botões do centro.
    let afundar = |p: V3, t: f32| M4::translacao(p + v3(0.0, -0.7 * t, 0.0));
    let simbolo_do_ps = if estado.botao_xbox {
        simbolo::XBOX
    } else {
        simbolo::NENHUM
    };
    saida.push(Instancia {
        modelo: afundar(e.ps, aperto(Peca::Ps)),
        cor: cores.analogico,
        parametros: [
            material::LISO,
            aperto(Peca::Ps),
            simbolo_do_ps,
            if estado.botao_xbox { 1.0 } else { 0.0 },
        ],
    });
    saida.push(Instancia {
        modelo: afundar(e.mudo, aperto(Peca::Mudo)),
        cor: cores.tecla,
        parametros: [
            material::LISO,
            aperto(Peca::Mudo),
            simbolo::MUDO,
            if estado.led_do_mudo { 1.0 } else { 0.0 },
        ],
    });
    for (lado, peca) in [Peca::Create, Peca::Options].into_iter().enumerate() {
        let m = afundar(e.create_e_options[lado], aperto(peca));
        saida.push(liso(m, cores.tecla, peca, simbolo::NENHUM));
    }

    // Ombros: a forma é o L1; o R1 é o espelho.
    let espelho = M4::escala(v3(-1.0, 1.0, 1.0));
    for (lado, peca) in [Peca::L1, Peca::R1].into_iter().enumerate() {
        let t = aperto(peca);
        let mut m = M4::translacao(v3(0.0, -0.9 * t, 0.4 * t));
        if lado == 1 {
            m = espelho * m;
        }
        saida.push(liso(m, cores.ombro, peca, simbolo::NENHUM));
    }

    // Gatilhos: giram em torno da dobradiça, com o curso analógico.
    let [dy, dz] = DOBRADICA_DO_GATILHO;
    let dobradica = v3(0.0, dy, dz);
    for (lado, peca) in [Peca::L2, Peca::R2].into_iter().enumerate() {
        let curso = estado.gatilhos[lado].clamp(0.0, 1.0);
        let mut m = M4::translacao(dobradica)
            * M4::giro_x(-CURSO_DO_GATILHO * curso)
            * M4::translacao(-dobradica);
        if lado == 1 {
            m = espelho * m;
        }
        let mut instancia = liso(m, cores.gatilho, peca, simbolo::NENHUM);
        instancia.parametros[1] = instancia.parametros[1].max(curso * 0.3);
        saida.push(instancia);
    }

    // O controle inteiro inclina em torno do meio do corpo: primeiro os lados
    // (rolagem, em z), depois a frente (arfagem, em x).
    let giro = giro_da_inclinacao(estado.inclinacao);
    for instancia in &mut saida {
        instancia.modelo = giro * instancia.modelo;
    }
    saida
}

/// O giro do controle inteiro em torno do meio do corpo: primeiro os lados
/// (rolagem, em z), depois a frente (arfagem, em x).
pub fn giro_da_inclinacao([frente, lado]: [f32; 2]) -> M4 {
    M4::translacao(PIVO_DA_INCLINACAO)
        * M4::giro_x(frente)
        * M4::giro_z(lado)
        * M4::translacao(-PIVO_DA_INCLINACAO)
}

// ---------------------------------------------------------------------------
// Câmera

/// Para onde a câmera olha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Foco {
    /// O controle inteiro, de frente, balançando devagar.
    Descanso,
    /// Direcional e analógico esquerdo.
    Esquerda,
    /// Botões de ação e analógico direito.
    Direita,
    /// Touchpad, PS, Create, Options e mudo.
    Centro,
    /// L1 e L2, por trás.
    CostasEsquerda,
    /// R1 e R2, por trás.
    CostasDireita,
}

/// Posição da câmera em volta do controle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// Giro em torno do eixo vertical, em radianos: 0 é do lado do jogador.
    pub guinada: f32,
    /// Altura do olhar, em radianos: 0 é na horizontal, π/2 é de cima.
    pub arfagem: f32,
    /// Ponto para onde a câmera olha.
    pub alvo: V3,
    /// Fração da distância de enquadramento: menor é mais perto.
    pub aproximacao: f32,
}

impl Foco {
    const fn pose(self) -> Pose {
        const fn graus(g: f32) -> f32 {
            g * PI / 180.0
        }
        match self {
            Self::Descanso => Pose {
                guinada: 0.0,
                arfagem: graus(50.0),
                alvo: v3(0.0, -4.0, 4.0),
                aproximacao: 1.0,
            },
            Self::Esquerda => Pose {
                guinada: graus(-24.0),
                arfagem: graus(57.0),
                alvo: v3(-24.0, -2.0, -6.0),
                aproximacao: 0.96,
            },
            Self::Direita => Pose {
                guinada: graus(24.0),
                arfagem: graus(57.0),
                alvo: v3(24.0, -2.0, -6.0),
                aproximacao: 0.96,
            },
            Self::Centro => Pose {
                guinada: 0.0,
                arfagem: graus(66.0),
                alvo: v3(0.0, 0.0, -14.0),
                aproximacao: 0.95,
            },
            Self::CostasEsquerda => Pose {
                guinada: graus(-138.0),
                arfagem: graus(28.0),
                alvo: v3(-30.0, -6.0, -40.0),
                aproximacao: 0.96,
            },
            Self::CostasDireita => Pose {
                guinada: graus(138.0),
                arfagem: graus(28.0),
                alvo: v3(30.0, -6.0, -40.0),
                aproximacao: 0.96,
            },
        }
    }
}

/// Tempo mínimo num foco antes de trocar por outro, em segundos.
const PERMANENCIA_MINIMA: f64 = 0.8;
/// Tempo sem usar o lado em foco até a câmera voltar ao descanso.
const ESPERA_PARA_DESCANSAR: f64 = 1.8;
/// Tempo que o giro feito com o mouse vale depois de soltar.
const ESPERA_DO_GIRO_A_MAO: f64 = 2.5;
/// Rapidez com que a câmera chega na pose nova (por segundo).
const RAPIDEZ: f32 = 3.6;
/// Ângulo de visão vertical, em radianos.
const CAMPO_DE_VISAO: f32 = 0.42;
/// Distância do olho ao centro do controle, em milímetros.
const DISTANCIA: f32 = 430.0;
/// Ponto em volta do qual a câmera gira.
const CENTRO_DO_CONTROLE: V3 = v3(0.0, -10.0, 0.0);
/// Fração da tela que o controle ocupa no descanso.
const MARGEM: f32 = 0.9;
/// Curso do gatilho que já conta como uso.
const GATILHO_EM_USO: f32 = 0.25;
/// Maior intervalo entre dois quadros que ainda move a câmera, em segundos.
/// Depois de uma pausa maior (janela em segundo plano, sem quadros), o
/// primeiro quadro não anda e a câmera retoma de onde estava, sem salto.
const MAIOR_QUADRO: f64 = 0.25;
/// Distância ao alvo, em radianos, abaixo da qual a câmera já chegou: ela
/// pula o que falta e para. Numa vista de 500 pontos isso é menos de um
/// ponto na borda do controle.
const CHEGADA: f32 = 0.003;

/// O que a câmera pede do próximo quadro, depois de [`Camera::atualizar`].
///
/// A câmera só custa quadros enquanto anda. Parada, a janela não se
/// redesenha por causa dela (issue 47): não há balanço de enfeite no
/// descanso.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ritmo {
    /// Indo para um foco, voltando ao descanso ou sendo girada à mão: o
    /// quadro seguinte importa.
    Vivo,
    /// Chegou e nada se move, mas tem hora marcada para sair: voltar ao
    /// descanso, trocar de foco ou largar o giro feito à mão.
    Espera {
        /// Segundos até a câmera precisar de um quadro.
        em: f64,
    },
    /// Chegou e fica onde está até o controle mudar.
    Parada,
}

/// Câmera que segue a tecla em uso e volta ao descanso.
#[derive(Debug, Clone)]
pub struct Camera {
    foco: Foco,
    desde: f64,
    ultimo_uso: f64,
    /// Foco pedido antes do fim da permanência mínima, e quando.
    pendente: Option<(Foco, f64)>,
    anteriores: u32,
    pose: Pose,
    giro_a_mao_ate: f64,
    ultimo_quadro: Option<f64>,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            foco: Foco::Descanso,
            desde: 0.0,
            ultimo_uso: 0.0,
            pendente: None,
            anteriores: 0,
            pose: Foco::Descanso.pose(),
            giro_a_mao_ate: f64::MIN,
            ultimo_quadro: None,
        }
    }
}

/// Bits de uso: um por peça de [`Peca::TODAS`], e os dois gatilhos pelo curso.
fn sinais(e: &Entrada) -> u32 {
    let mut bits = 0u32;
    for (indice, peca) in Peca::TODAS.iter().enumerate() {
        if peca.apertada(e) {
            bits |= 1 << indice;
        }
    }
    if f32::from(e.gatilho_esquerdo) / 255.0 > GATILHO_EM_USO {
        bits |= 1 << Peca::L2 as u32;
    }
    if f32::from(e.gatilho_direito) / 255.0 > GATILHO_EM_USO {
        bits |= 1 << Peca::R2 as u32;
    }
    bits
}

/// Diferença entre dois ângulos, pelo caminho mais curto.
fn diferenca_de_angulo(de: f32, para: f32) -> f32 {
    (para - de + PI).rem_euclid(TAU) - PI
}

impl Camera {
    /// Foco atual.
    #[cfg(test)]
    pub const fn foco(&self) -> Foco {
        self.foco
    }

    /// Pose atual.
    #[cfg(test)]
    pub const fn pose(&self) -> Pose {
        self.pose
    }

    fn trocar(&mut self, foco: Foco, quando: f64) {
        self.foco = foco;
        self.desde = quando.max(self.desde);
        self.ultimo_uso = quando;
        self.pendente = None;
    }

    /// Avança a câmera até o instante `agora` (segundos). `arrasto` é quanto
    /// a pessoa arrastou o mouse sobre o controle neste quadro, em pontos.
    /// Devolve o que a câmera pede do próximo quadro.
    pub fn atualizar(&mut self, agora: f64, entrada: Option<&Entrada>, arrasto: [f32; 2]) -> Ritmo {
        let dt = self
            .ultimo_quadro
            .map(|antes| agora - antes)
            .filter(|passo| (0.0..=MAIOR_QUADRO).contains(passo))
            .map_or(0.0, |passo| passo as f32);
        self.ultimo_quadro = Some(agora);

        let bits = entrada.map_or(0, sinais);
        let anteriores = self.anteriores;
        let novos = bits & !anteriores;
        self.anteriores = bits;
        let do_foco = |foco: Foco| {
            Peca::TODAS
                .iter()
                .enumerate()
                .filter(|(_, p)| p.foco() == foco)
                .fold(0u32, |m, (i, _)| m | (1 << i))
        };
        if let Some(indice) = (0..Peca::TODAS.len()).find(|i| novos & (1 << i) != 0) {
            let foco = Peca::TODAS[indice].foco();
            if foco == self.foco {
                self.ultimo_uso = agora;
            } else if self.foco == Foco::Descanso || agora - self.desde >= PERMANENCIA_MINIMA {
                self.trocar(foco, agora);
            } else {
                self.pendente = Some((foco, agora));
            }
        }
        // O pedido que esperou a permanência mínima entra assim que ela acaba,
        // se ainda for recente.
        if let Some((foco, quando)) = self.pendente
            && agora - self.desde >= PERMANENCIA_MINIMA
        {
            if agora - quando <= ESPERA_PARA_DESCANSAR {
                self.trocar(foco, quando);
            }
            self.pendente = None;
        }
        let em_uso = self.foco != Foco::Descanso && bits & do_foco(self.foco) != 0;
        if self.foco != Foco::Descanso {
            // A tecla apertada no quadro anterior valeu até agora: com a
            // câmera parada não há quadros no meio, e o tempo até o descanso
            // conta a partir de quando ela foi solta.
            if em_uso || anteriores & do_foco(self.foco) != 0 {
                self.ultimo_uso = agora;
            } else if agora - self.ultimo_uso > ESPERA_PARA_DESCANSAR {
                self.foco = Foco::Descanso;
                self.desde = agora;
            }
        }

        if arrasto != [0.0, 0.0] {
            self.giro_a_mao_ate = agora + ESPERA_DO_GIRO_A_MAO;
            self.pose.guinada -= arrasto[0] * 0.008;
            self.pose.arfagem = (self.pose.arfagem + arrasto[1] * 0.008).clamp(0.05, 1.45);
            return Ritmo::Vivo;
        }
        if agora < self.giro_a_mao_ate {
            // Girada à mão, a câmera fica onde a pessoa a deixou.
            return Ritmo::Espera {
                em: self.giro_a_mao_ate - agora,
            };
        }

        let alvo = self.foco.pose();
        let k = 1.0 - (-dt * RAPIDEZ).exp();
        self.pose.guinada += diferenca_de_angulo(self.pose.guinada, alvo.guinada) * k;
        self.pose.guinada = diferenca_de_angulo(0.0, self.pose.guinada);
        self.pose.arfagem += (alvo.arfagem - self.pose.arfagem) * k;
        self.pose.alvo = self.pose.alvo.lerp(alvo.alvo, k);
        self.pose.aproximacao += (alvo.aproximacao - self.pose.aproximacao) * k;

        let falta = diferenca_de_angulo(self.pose.guinada, alvo.guinada)
            .abs()
            .max((alvo.arfagem - self.pose.arfagem).abs())
            .max((alvo.aproximacao - self.pose.aproximacao).abs())
            .max((alvo.alvo - self.pose.alvo).length() / DISTANCIA);
        if falta > CHEGADA {
            return Ritmo::Vivo;
        }
        // Chegou: pula o que falta, para a pose final ser sempre a mesma.
        self.pose = alvo;
        self.pose.guinada = diferenca_de_angulo(0.0, alvo.guinada);

        // Parada, a câmera só precisa de um quadro na hora de sair daqui: a
        // troca de foco que esperava a permanência mínima, ou a volta ao
        // descanso depois que a tecla do foco foi solta.
        let troca = self.pendente.map(|_| self.desde + PERMANENCIA_MINIMA);
        let descanso = (self.foco != Foco::Descanso && !em_uso)
            .then_some(self.ultimo_uso + ESPERA_PARA_DESCANSAR);
        match troca.into_iter().chain(descanso).reduce(f64::min) {
            Some(quando) => Ritmo::Espera {
                em: (quando - agora).max(0.0),
            },
            None => Ritmo::Parada,
        }
    }

    /// Vista e projeção para uma tela com este `aspecto` (largura / altura),
    /// e a posição do olho.
    ///
    /// O enquadramento é automático: os pontos do `casco` (a casca do
    /// controle) ficam inteiros e centrados na tela, seja qual for o giro. Nos
    /// focos, a imagem chega mais perto e anda em direção ao alvo da pose.
    pub fn matriz(&self, aspecto: f32, casco: &[V3], giro: Option<M4>) -> (M4, V3) {
        let aspecto = aspecto.max(0.2);
        let Pose {
            guinada,
            arfagem,
            alvo,
            aproximacao,
        } = self.pose;
        let olho = CENTRO_DO_CONTROLE
            + v3(
                guinada.sin() * arfagem.cos(),
                arfagem.sin(),
                guinada.cos() * arfagem.cos(),
            ) * DISTANCIA;
        let vista = M4::olhar(olho, CENTRO_DO_CONTROLE, v3(0.0, 1.0, 0.0));
        let projecao = M4::perspectiva(CAMPO_DE_VISAO, aspecto, DISTANCIA * 0.4, DISTANCIA * 2.5);
        let vista_proj = projecao * vista;

        let (mut minimo, mut maximo) = ([f32::MAX; 2], [f32::MIN; 2]);
        for &ponto in casco {
            let p = vista_proj.ponto(ponto);
            minimo = [minimo[0].min(p.x), minimo[1].min(p.y)];
            maximo = [maximo[0].max(p.x), maximo[1].max(p.y)];
        }
        if casco.is_empty() {
            return (vista_proj, olho);
        }
        let meia = ((maximo[0] - minimo[0]) / 2.0)
            .max((maximo[1] - minimo[1]) / 2.0)
            .max(1e-3);
        let foco = vista_proj.ponto(alvo);
        let puxar = ((1.0 - aproximacao) / 0.05).clamp(0.0, 1.0) * 0.3;
        let centro = [
            (minimo[0] + maximo[0]) / 2.0 * (1.0 - puxar) + foco.x * puxar,
            (minimo[1] + maximo[1]) / 2.0 * (1.0 - puxar) + foco.y * puxar,
        ];
        // Inclinado, o controle sai do quadro medido com ele reto: o quadro
        // abre o que for preciso para ele caber inteiro, sem sair do lugar.
        let meia = giro.map_or(meia, |giro| {
            casco.iter().fold(meia, |meia, &ponto| {
                let p = vista_proj.ponto(giro.ponto(ponto));
                meia.max((p.x - centro[0]).abs())
                    .max((p.y - centro[1]).abs())
            })
        });
        let s = MARGEM / meia / aproximacao.max(0.3);
        let ajuste = M4([
            [s, 0.0, 0.0, 0.0],
            [0.0, s, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [-s * centro[0], -s * centro[1], 0.0, 1.0],
        ]);
        (ajuste * vista_proj, olho)
    }
}

#[cfg(test)]
mod testes {
    use ds_nucleo::entrada::interpretar;

    use super::*;
    use crate::demonstracao;

    fn entrada_com(byte: usize, bit: u8) -> Entrada {
        let mut r = [0u8; demonstracao::TAMANHO];
        r[0] = 0x01;
        r[1..5].copy_from_slice(&[128; 4]);
        r[8] = 8;
        r[8 + byte] |= 1 << bit;
        interpretar(&r).expect("relatório válido")
    }

    fn solto() -> Entrada {
        let mut r = [0u8; demonstracao::TAMANHO];
        r[0] = 0x01;
        r[1..5].copy_from_slice(&[128; 4]);
        r[8] = 8;
        interpretar(&r).expect("relatório válido")
    }

    #[test]
    fn a_camera_vai_ate_a_tecla_e_volta_ao_descanso() {
        let mut camera = Camera::default();
        camera.atualizar(0.0, Some(&solto()), [0.0; 2]);
        assert_eq!(camera.foco(), Foco::Descanso);
        // Triângulo: vai para a direita.
        camera.atualizar(0.1, Some(&entrada_com(0, 7)), [0.0; 2]);
        assert_eq!(camera.foco(), Foco::Direita);
        // L1 logo depois: ainda não troca (permanência mínima).
        camera.atualizar(0.3, Some(&entrada_com(1, 0)), [0.0; 2]);
        assert_eq!(camera.foco(), Foco::Direita);
        // Mas troca assim que a permanência acaba, sem precisar apertar de novo.
        camera.atualizar(0.95, Some(&solto()), [0.0; 2]);
        assert_eq!(camera.foco(), Foco::CostasEsquerda);
        // Solta tudo e espera: volta ao descanso.
        let mut t = 1.0;
        while t < 3.2 {
            camera.atualizar(t, Some(&solto()), [0.0; 2]);
            t += 0.05;
        }
        assert_eq!(camera.foco(), Foco::Descanso);
        // R1: vai para trás, do lado direito, e a câmera chega lá.
        camera.atualizar(3.3, Some(&entrada_com(1, 1)), [0.0; 2]);
        assert_eq!(camera.foco(), Foco::CostasDireita);
        let mut t = 3.3;
        while t < 5.2 {
            camera.atualizar(t, Some(&entrada_com(1, 1)), [0.0; 2]);
            t += 0.02;
        }
        let pose = camera.pose();
        assert!(pose.guinada > 2.2, "{}", pose.guinada);
        assert!(pose.arfagem < 0.6, "{}", pose.arfagem);
    }

    /// As duas poses são a mesma, a menos do arredondamento do ângulo.
    fn mesma_pose(a: Pose, b: Pose) -> bool {
        diferenca_de_angulo(a.guinada, b.guinada).abs() < 1e-5
            && (a.arfagem - b.arfagem).abs() < 1e-5
            && (a.aproximacao - b.aproximacao).abs() < 1e-5
            && (a.alvo - b.alvo).length() < 1e-3
    }

    #[test]
    fn no_descanso_a_camera_fica_parada() {
        let mut camera = Camera::default();
        // Sem tecla nenhuma, a câmera nasce no descanso e não pede quadro.
        let mut t = 0.0;
        while t < 30.0 {
            let ritmo = camera.atualizar(t, Some(&solto()), [0.0; 2]);
            assert_eq!(ritmo, Ritmo::Parada, "em {t}");
            t += 0.05;
        }
        assert!(mesma_pose(camera.pose(), Foco::Descanso.pose()));
    }

    #[test]
    fn com_a_tecla_segura_a_camera_chega_e_para() {
        let mut camera = Camera::default();
        camera.atualizar(0.0, Some(&solto()), [0.0; 2]);
        // Triângulo apertado: a câmera vai para a direita e cada quadro conta.
        assert_eq!(
            camera.atualizar(0.02, Some(&entrada_com(0, 7)), [0.0; 2]),
            Ritmo::Vivo
        );
        // Segurando a tecla, ela chega e para: nada mais se move na tela.
        let mut t = 0.04;
        let mut ritmo = Ritmo::Vivo;
        while t < 6.0 {
            ritmo = camera.atualizar(t, Some(&entrada_com(0, 7)), [0.0; 2]);
            t += 0.02;
        }
        assert_eq!(camera.foco(), Foco::Direita);
        assert_eq!(ritmo, Ritmo::Parada);
        assert!(mesma_pose(camera.pose(), Foco::Direita.pose()));
    }

    #[test]
    fn solta_a_tecla_a_camera_marca_a_hora_de_voltar_e_volta() {
        let mut camera = Camera::default();
        camera.atualizar(0.0, Some(&solto()), [0.0; 2]);
        let mut t = 0.02;
        while t < 6.0 {
            camera.atualizar(t, Some(&entrada_com(0, 7)), [0.0; 2]);
            t += 0.02;
        }
        // Um minuto com a tecla apertada, sem quadro nenhum, e então ela é
        // solta: a espera conta de agora, não do último quadro desenhado.
        let solta = t + 60.0;
        let ritmo = camera.atualizar(solta, Some(&solto()), [0.0; 2]);
        assert_eq!(camera.foco(), Foco::Direita);
        let Ritmo::Espera { em } = ritmo else {
            panic!("esperava hora marcada, veio {ritmo:?}");
        };
        assert!((em - ESPERA_PARA_DESCANSAR).abs() < 1e-9, "{em}");
        // Na hora marcada ela volta ao descanso andando e, chegando, para.
        let mut t = solta + em + 0.02;
        assert_eq!(camera.atualizar(t, Some(&solto()), [0.0; 2]), Ritmo::Vivo);
        assert_eq!(camera.foco(), Foco::Descanso);
        let mut ritmo = Ritmo::Vivo;
        while t < solta + em + 6.0 {
            t += 0.02;
            ritmo = camera.atualizar(t, Some(&solto()), [0.0; 2]);
        }
        assert_eq!(ritmo, Ritmo::Parada);
        assert!(mesma_pose(camera.pose(), Foco::Descanso.pose()));
    }

    #[test]
    fn a_troca_de_foco_que_espera_tem_hora_marcada() {
        let mut camera = Camera::default();
        camera.atualizar(0.0, Some(&solto()), [0.0; 2]);
        // Triângulo e, logo depois, L1: a troca espera a permanência mínima.
        camera.atualizar(0.1, Some(&entrada_com(0, 7)), [0.0; 2]);
        camera.atualizar(0.3, Some(&entrada_com(1, 0)), [0.0; 2]);
        assert_eq!(camera.foco(), Foco::Direita);
        // Enquanto anda, cada quadro conta; chegando, a hora é a da troca.
        let mut t = 0.3;
        let mut ritmo = Ritmo::Vivo;
        while ritmo == Ritmo::Vivo && t < 0.85 {
            t += 0.01;
            ritmo = camera.atualizar(t, Some(&entrada_com(1, 0)), [0.0; 2]);
        }
        if let Ritmo::Espera { em } = ritmo {
            assert!((t + em - (0.1 + PERMANENCIA_MINIMA)).abs() < 1e-9, "{em}");
        }
        // Passada a permanência, a câmera troca sem precisar de outra tecla.
        camera.atualizar(
            0.1 + PERMANENCIA_MINIMA + 0.02,
            Some(&entrada_com(1, 0)),
            [0.0; 2],
        );
        assert_eq!(camera.foco(), Foco::CostasEsquerda);
    }

    #[test]
    fn depois_de_uma_pausa_a_camera_retoma_sem_salto() {
        let mut camera = Camera::default();
        camera.atualizar(0.0, Some(&solto()), [0.0; 2]);
        // A caminho do triângulo.
        let mut t = 0.02;
        while t < 0.2 {
            camera.atualizar(t, Some(&entrada_com(0, 7)), [0.0; 2]);
            t += 0.02;
        }
        let antes = camera.pose();
        assert!(!mesma_pose(antes, Foco::Direita.pose()));
        // Dez segundos sem quadro nenhum: o primeiro quadro não anda, e pede
        // o seguinte para seguir viagem.
        let ritmo = camera.atualizar(t + 10.0, Some(&entrada_com(0, 7)), [0.0; 2]);
        assert!(mesma_pose(camera.pose(), antes));
        assert_eq!(ritmo, Ritmo::Vivo);
    }

    #[test]
    fn girada_a_mao_a_camera_marca_a_hora_de_largar() {
        let mut camera = Camera::default();
        camera.atualizar(0.0, None, [0.0; 2]);
        assert_eq!(camera.atualizar(0.02, None, [-100.0, 0.0]), Ritmo::Vivo);
        let ritmo = camera.atualizar(1.0, None, [0.0; 2]);
        let Ritmo::Espera { em } = ritmo else {
            panic!("esperava hora marcada, veio {ritmo:?}");
        };
        assert!(
            (1.0 + em - (0.02 + ESPERA_DO_GIRO_A_MAO)).abs() < 1e-9,
            "{em}"
        );
    }

    #[test]
    fn o_arrasto_gira_a_mao_e_a_camera_espera() {
        let mut camera = Camera::default();
        camera.atualizar(0.0, None, [0.0; 2]);
        let antes = camera.pose().guinada;
        camera.atualizar(0.02, None, [-100.0, 0.0]);
        assert!(camera.pose().guinada > antes + 0.5);
        let girada = camera.pose().guinada;
        camera.atualizar(1.0, None, [0.0; 2]);
        assert!((camera.pose().guinada - girada).abs() < 1e-6);
    }

    #[test]
    fn o_controle_inteiro_cabe_na_tela() {
        let mut camera = Camera::default();
        camera.atualizar(0.0, None, [0.0; 2]);
        let cantos = [
            v3(-80.0, 0.0, -50.0),
            v3(80.0, 0.0, -50.0),
            v3(-75.0, -40.0, 52.0),
            v3(75.0, -40.0, 52.0),
        ];
        let (m, _) = camera.matriz(1.6, &cantos, None);
        let mut maior = 0.0f32;
        for canto in cantos {
            let p = m.ponto(canto);
            assert!(
                p.x.abs() <= MARGEM + 1e-3 && p.y.abs() <= MARGEM + 1e-3,
                "{canto:?} -> {p:?}"
            );
            maior = maior.max(p.x.abs()).max(p.y.abs());
        }
        // E ocupa a tela, sem sobrar espaço.
        assert!(maior > MARGEM - 0.05, "{maior}");
    }

    #[test]
    fn com_a_chave_o_botao_ps_ganha_o_estilo_do_xbox() {
        let modelo = super::super::modelo::montar(super::super::modelo::Detalhe::Rascunho);
        let cores = CoresDasPecas {
            tecla: [0.1; 4],
            analogico: [0.1; 4],
            ombro: [0.8; 4],
            gatilho: [0.1; 4],
            simbolos: [[1.0; 4]; 4],
        };
        let ps = |botao_xbox: bool| {
            let estado = EstadoDasPecas {
                botao_xbox,
                ..EstadoDasPecas::PARADO
            };
            let lista = instancias(&modelo.encaixes, &estado, &cores);
            let (_, inicio, _) = INSTANCIAS_POR_FORMA[Forma::Ps as usize];
            lista[inicio as usize].parametros
        };
        assert_eq!(ps(false)[2], simbolo::NENHUM);
        assert_eq!(ps(true)[2], simbolo::XBOX);
        assert!(ps(true)[3] > 0.5);
    }

    #[test]
    fn as_instancias_seguem_a_ordem_das_formas() {
        let modelo = super::super::modelo::montar(super::super::modelo::Detalhe::Rascunho);
        let cores = CoresDasPecas {
            tecla: [0.1; 4],
            analogico: [0.1; 4],
            ombro: [0.8; 4],
            gatilho: [0.1; 4],
            simbolos: [[1.0; 4]; 4],
        };
        let lista = instancias(&modelo.encaixes, &EstadoDasPecas::PARADO, &cores);
        assert_eq!(lista.len() as u32, INSTANCIAS_POR_FORMA[8].2);
        for (forma, inicio, fim) in INSTANCIAS_POR_FORMA {
            assert!(inicio < fim, "{forma:?}");
        }
        // O gatilho apertado gira a ponta para o jogador.
        let mut estado = EstadoDasPecas::PARADO;
        estado.gatilhos = [1.0, 1.0];
        let apertado = instancias(&modelo.encaixes, &estado, &cores);
        let ponta = v3(-50.0, -24.0, -37.0);
        assert!(apertado[17].modelo.ponto(ponta).z > ponta.z + 3.0);
        // O R2 é o espelho do L2.
        assert!(apertado[18].modelo.ponto(ponta).x > 0.0);
    }
}
