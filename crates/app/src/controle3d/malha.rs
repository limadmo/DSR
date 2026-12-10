//! Malhas de triângulos tiradas de funções de distância com sinal.
//!
//! Cada peça do controle é descrita por uma função que diz a distância, em
//! milímetros, de um ponto até a superfície: negativa dentro, positiva fora.
//! As [redes de superfície](superficie) transformam essa função numa malha
//! lisa, com as normais tiradas do gradiente da própria função.

use super::vetor::{V3, v3};

/// Um vértice da malha.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vertice {
    /// Posição, em milímetros.
    pub posicao: V3,
    /// Normal, para fora.
    pub normal: V3,
    /// Luz que chega ao ponto, de 0 (fundo de um vão) a 1 (aberto).
    pub oclusao: f32,
    /// Altura em relação ao meio da espessura do corpo (só no corpo).
    pub altura: f32,
}

/// Malha de triângulos indexada.
#[derive(Debug, Clone, Default)]
pub struct Malha {
    /// Vértices.
    pub vertices: Vec<Vertice>,
    /// Três índices por triângulo, no sentido anti-horário visto de fora.
    pub indices: Vec<u32>,
}

/// Caixa e passo da grade em que a função é amostrada.
#[derive(Debug, Clone, Copy)]
pub struct Grade {
    /// Canto de menor x, y e z.
    pub minimo: V3,
    /// Canto de maior x, y e z.
    pub maximo: V3,
    /// Distância entre amostras, em milímetros.
    pub passo: f32,
}

/// Gradiente da função, por diferenças centrais.
pub fn gradiente(sdf: &dyn Fn(V3) -> f32, p: V3, h: f32) -> V3 {
    v3(
        sdf(v3(p.x + h, p.y, p.z)) - sdf(v3(p.x - h, p.y, p.z)),
        sdf(v3(p.x, p.y + h, p.z)) - sdf(v3(p.x, p.y - h, p.z)),
        sdf(v3(p.x, p.y, p.z + h)) - sdf(v3(p.x, p.y, p.z - h)),
    ) * (0.5 / h)
}

/// Cantos de uma célula: o bit 0 anda em x, o 1 em y e o 2 em z.
const CANTOS: [[usize; 3]; 8] = [
    [0, 0, 0],
    [1, 0, 0],
    [0, 1, 0],
    [1, 1, 0],
    [0, 0, 1],
    [1, 0, 1],
    [0, 1, 1],
    [1, 1, 1],
];

/// As 12 arestas de uma célula, como pares de cantos.
const ARESTAS: [[usize; 2]; 12] = [
    [0, 1],
    [2, 3],
    [4, 5],
    [6, 7],
    [0, 2],
    [1, 3],
    [4, 6],
    [5, 7],
    [0, 4],
    [1, 5],
    [2, 6],
    [3, 7],
];

/// Malha da superfície onde a função vale zero, pelas redes de superfície.
///
/// Cada célula da grade cortada pela superfície ganha um vértice, que depois
/// é puxado para cima da superfície pelo gradiente. Cada aresta da grade
/// cortada vira um quadrilátero entre as quatro células em volta dela.
///
/// Com `alcance_da_oclusao`, cada vértice ganha a oclusão medida ao longo da
/// normal até essa distância; sem ele, a oclusão fica em 1.
pub fn superficie(
    sdf: &dyn Fn(V3) -> f32,
    grade: &Grade,
    alcance_da_oclusao: Option<f32>,
) -> Malha {
    let passo = grade.passo.max(1e-3);
    let contar = |a: f32, b: f32| (((b - a) / passo).ceil().max(1.0) as usize) + 1;
    let (nx, ny, nz) = (
        contar(grade.minimo.x, grade.maximo.x),
        contar(grade.minimo.y, grade.maximo.y),
        contar(grade.minimo.z, grade.maximo.z),
    );
    let ponto =
        |i: usize, j: usize, k: usize| grade.minimo + v3(i as f32, j as f32, k as f32) * passo;
    let amostra = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;

    let mut valores = vec![0.0f32; nx * ny * nz];
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                valores[amostra(i, j, k)] = sdf(ponto(i, j, k));
            }
        }
    }

    // Um vértice por célula cortada.
    let (cx, cy, cz) = (nx - 1, ny - 1, nz - 1);
    let celula = |i: usize, j: usize, k: usize| (k * cy + j) * cx + i;
    let mut vertice_da_celula = vec![u32::MAX; cx * cy * cz];
    let mut malha = Malha::default();
    let h = passo * 0.25;
    for k in 0..cz {
        for j in 0..cy {
            for i in 0..cx {
                let canto = |c: usize| {
                    let [a, b, d] = CANTOS[c];
                    valores[amostra(i + a, j + b, k + d)]
                };
                let mut dentro = 0u8;
                for c in 0..8 {
                    if canto(c) < 0.0 {
                        dentro |= 1 << c;
                    }
                }
                if dentro == 0 || dentro == u8::MAX {
                    continue;
                }
                let mut soma = V3::default();
                let mut cortes = 0.0;
                for [a, b] in ARESTAS {
                    let (va, vb) = (canto(a), canto(b));
                    if (va < 0.0) == (vb < 0.0) {
                        continue;
                    }
                    let t = va / (va - vb);
                    let pa = CANTOS[a].map(|x| x as f32);
                    let pb = CANTOS[b].map(|x| x as f32);
                    soma += v3(
                        pa[0] + (pb[0] - pa[0]) * t,
                        pa[1] + (pb[1] - pa[1]) * t,
                        pa[2] + (pb[2] - pa[2]) * t,
                    );
                    cortes += 1.0;
                }
                let mut p = ponto(i, j, k) + soma * (passo / cortes);
                // Puxa o vértice para a superfície, sem sair muito da célula.
                for _ in 0..3 {
                    let g = gradiente(sdf, p, h);
                    let g2 = g.dot(g);
                    if g2 < 1e-12 {
                        break;
                    }
                    let mut passo_de_newton = g * (sdf(p) / g2);
                    let tamanho = passo_de_newton.length();
                    if tamanho > passo * 0.5 {
                        passo_de_newton = passo_de_newton * (passo * 0.5 / tamanho);
                    }
                    p = p - passo_de_newton;
                }
                let normal = gradiente(sdf, p, h).normalized();
                let oclusao =
                    alcance_da_oclusao.map_or(1.0, |alcance| oclusao(sdf, p, normal, alcance));
                vertice_da_celula[celula(i, j, k)] = malha.vertices.len() as u32;
                malha.vertices.push(Vertice {
                    posicao: p,
                    normal,
                    oclusao,
                    altura: 0.0,
                });
            }
        }
    }

    // Um quadrilátero por aresta cortada da grade. A ordem dos quatro vértices
    // deixa a frente voltada para fora (do negativo para o positivo).
    let mut quadrilatero = |q: [u32; 4], para_frente: bool| {
        if q.contains(&u32::MAX) {
            return;
        }
        let q = if para_frente {
            q
        } else {
            [q[3], q[2], q[1], q[0]]
        };
        let pos = |indice: u32| malha.vertices[indice as usize].posicao;
        // Corta pela diagonal mais curta.
        let diagonal_02 = (pos(q[0]) - pos(q[2])).length();
        let diagonal_13 = (pos(q[1]) - pos(q[3])).length();
        if diagonal_02 <= diagonal_13 {
            malha.indices.extend([q[0], q[1], q[2], q[0], q[2], q[3]]);
        } else {
            malha.indices.extend([q[1], q[2], q[3], q[1], q[3], q[0]]);
        }
    };
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let aqui = valores[amostra(i, j, k)] < 0.0;
                // Aresta em x: células em volta no plano yz.
                if i + 1 < nx && j >= 1 && k >= 1 && j < cy && k < cz {
                    let ali = valores[amostra(i + 1, j, k)] < 0.0;
                    if aqui != ali {
                        quadrilatero(
                            [
                                vertice_da_celula[celula(i, j - 1, k - 1)],
                                vertice_da_celula[celula(i, j, k - 1)],
                                vertice_da_celula[celula(i, j, k)],
                                vertice_da_celula[celula(i, j - 1, k)],
                            ],
                            aqui,
                        );
                    }
                }
                // Aresta em y: células em volta no plano zx.
                if j + 1 < ny && i >= 1 && k >= 1 && i < cx && k < cz {
                    let ali = valores[amostra(i, j + 1, k)] < 0.0;
                    if aqui != ali {
                        quadrilatero(
                            [
                                vertice_da_celula[celula(i - 1, j, k - 1)],
                                vertice_da_celula[celula(i - 1, j, k)],
                                vertice_da_celula[celula(i, j, k)],
                                vertice_da_celula[celula(i, j, k - 1)],
                            ],
                            aqui,
                        );
                    }
                }
                // Aresta em z: células em volta no plano xy.
                if k + 1 < nz && i >= 1 && j >= 1 && i < cx && j < cy {
                    let ali = valores[amostra(i, j, k + 1)] < 0.0;
                    if aqui != ali {
                        quadrilatero(
                            [
                                vertice_da_celula[celula(i - 1, j - 1, k)],
                                vertice_da_celula[celula(i, j - 1, k)],
                                vertice_da_celula[celula(i, j, k)],
                                vertice_da_celula[celula(i - 1, j, k)],
                            ],
                            aqui,
                        );
                    }
                }
            }
        }
    }
    malha
}

/// Oclusão: quanto a superfície em volta fecha o ponto, olhando ao longo da
/// normal. 1 é aberto; perto de 0, o fundo de um vão.
fn oclusao(sdf: &dyn Fn(V3) -> f32, p: V3, normal: V3, alcance: f32) -> f32 {
    const AMOSTRAS: usize = 5;
    let mut fechado = 0.0;
    let mut peso = 1.0;
    let mut total = 0.0;
    for passo in 1..=AMOSTRAS {
        let distancia = alcance * passo as f32 / AMOSTRAS as f32;
        let livre = sdf(p + normal * distancia).max(0.0);
        fechado += peso * ((distancia - livre) / distancia).clamp(0.0, 1.0);
        total += peso;
        peso *= 0.7;
    }
    (1.0 - fechado / total).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// Funções de distância

/// União suave: junta as duas formas com uma curva de raio `k`.
pub fn uniao_suave(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

/// Subtração suave: tira `b` de `a` com uma curva de raio `k`.
pub fn subtracao_suave(a: f32, b: f32, k: f32) -> f32 {
    -uniao_suave(-a, b, k)
}

/// Extrusão arredondada: uma forma plana de distância `d` (no plano xz)
/// esticada entre `fundo` e `topo` em y, com as bordas arredondadas em `raio`.
pub fn extrusao(d: f32, y: f32, fundo: f32, topo: f32, raio: f32) -> f32 {
    let meio = (topo + fundo) / 2.0;
    let meia = ((topo - fundo) / 2.0).max(1e-3);
    let raio = raio.min(meia * 0.999).max(0.0);
    let qx = d + raio;
    let qy = (y - meio).abs() - meia + raio;
    qx.max(qy).min(0.0) + qx.max(0.0).hypot(qy.max(0.0)) - raio
}

/// Distância com sinal até um polígono fechado no plano: negativa dentro.
pub fn distancia_ao_poligono(pontos: &[[f32; 2]], x: f32, y: f32) -> f32 {
    let n = pontos.len();
    if n < 3 {
        return f32::MAX;
    }
    let mut menor = f32::MAX;
    let mut dentro = false;
    let mut j = n - 1;
    for i in 0..n {
        let [ax, ay] = pontos[j];
        let [bx, by] = pontos[i];
        menor = menor.min(distancia2_ao_segmento(ax, ay, bx, by, x, y));
        if (by > y) != (ay > y) && x < (ax - bx) * (y - by) / (ay - by) + bx {
            dentro = !dentro;
        }
        j = i;
    }
    let d = menor.sqrt();
    if dentro { -d } else { d }
}

/// Distância até uma linha aberta no plano.
pub fn distancia_a_linha(pontos: &[[f32; 2]], x: f32, y: f32) -> f32 {
    pontos
        .windows(2)
        .map(|par| distancia2_ao_segmento(par[0][0], par[0][1], par[1][0], par[1][1], x, y))
        .fold(f32::MAX, f32::min)
        .sqrt()
}

/// Quadrado da distância de (x, y) ao segmento de (ax, ay) a (bx, by).
fn distancia2_ao_segmento(ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) -> f32 {
    let (abx, aby) = (bx - ax, by - ay);
    let (apx, apy) = (x - ax, y - ay);
    let comprimento2 = abx * abx + aby * aby;
    let t = if comprimento2 > 1e-12 {
        ((apx * abx + apy * aby) / comprimento2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (dx, dy) = (apx - abx * t, apy - aby * t);
    dx * dx + dy * dy
}

#[cfg(test)]
mod testes {
    use std::collections::HashMap;

    use super::*;

    fn esfera(p: V3) -> f32 {
        p.length() - 10.0
    }

    fn malha_da_esfera() -> Malha {
        superficie(
            &esfera,
            &Grade {
                minimo: v3(-13.0, -13.0, -13.0),
                maximo: v3(13.0, 13.0, 13.0),
                passo: 1.0,
            },
            None,
        )
    }

    #[test]
    fn os_vertices_ficam_sobre_a_superficie() {
        let malha = malha_da_esfera();
        assert!(malha.vertices.len() > 500, "{}", malha.vertices.len());
        for v in &malha.vertices {
            assert!((v.posicao.length() - 10.0).abs() < 0.02, "{:?}", v.posicao);
            assert!(v.normal.dot(v.posicao.normalized()) > 0.999);
        }
    }

    #[test]
    fn os_triangulos_olham_para_fora() {
        let malha = malha_da_esfera();
        assert!(!malha.indices.is_empty());
        for t in malha.indices.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| malha.vertices[i as usize].posicao);
            let normal = (b - a).cross(c - a);
            let centro = (a + b + c) * (1.0 / 3.0);
            assert!(normal.dot(centro) > 0.0);
        }
    }

    #[test]
    fn a_malha_e_fechada() {
        // Numa superfície fechada, cada aresta aparece em exatamente dois
        // triângulos, uma vez em cada sentido.
        let malha = malha_da_esfera();
        let mut arestas: HashMap<(u32, u32), i32> = HashMap::new();
        for t in malha.indices.chunks(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *arestas.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
            }
        }
        assert!(arestas.values().all(|&saldo| saldo == 0));
    }

    #[test]
    fn a_oclusao_escurece_o_fundo_de_um_vao() {
        // Duas placas paralelas, a 2 mm uma da outra: o meio do vão fica fechado.
        let placas = |p: V3| (p.y.abs() - 1.0).abs() - 0.5;
        let aberto = oclusao(&|p: V3| p.y, v3(0.0, 0.0, 0.0), v3(0.0, 1.0, 0.0), 4.0);
        let vao = oclusao(&placas, v3(0.0, 0.5, 0.0), v3(0.0, -1.0, 0.0), 4.0);
        assert!(aberto > 0.99, "{aberto}");
        assert!(vao < 0.6, "{vao}");
    }

    #[test]
    fn distancias_no_plano() {
        let quadrado = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert!((distancia_ao_poligono(&quadrado, 5.0, 5.0) + 5.0).abs() < 1e-5);
        assert!((distancia_ao_poligono(&quadrado, 13.0, 5.0) - 3.0).abs() < 1e-5);
        assert!((distancia_a_linha(&[[0.0, 0.0], [10.0, 0.0]], 5.0, 2.0) - 2.0).abs() < 1e-5);
        assert!((extrusao(-5.0, 0.0, -1.0, 1.0, 0.5) + 1.0).abs() < 1e-5);
        assert!((extrusao(-5.0, 3.0, -1.0, 1.0, 0.5) - 2.0).abs() < 1e-5);
    }
}
