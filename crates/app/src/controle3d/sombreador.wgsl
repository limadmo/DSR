// O DualSense em 3D: sombra no chão, corpo pintado pelo campo visto de cima
// e as peças com plástico liso, botões translúcidos e borracha.
//
// Todas as contas de luz são lineares; a saída vai em gama (sRGB), com alfa
// pré-multiplicado, para a textura que depois é copiada para a janela.

struct Quadro {
    vista_proj: mat4x4<f32>,
    olho: vec4<f32>,
    // xyz: direção para a luz principal; w: intensidade.
    luz: vec4<f32>,
    casca: vec4<f32>,
    miolo: vec4<f32>,
    // rgb: cor da barra de luz; w: intensidade.
    barra: vec4<f32>,
    destaque: vec4<f32>,
    ceu: vec4<f32>,
    chao: vec4<f32>,
    // x, z em milímetros; z: dedo encostado; w: clique do touchpad.
    dedo_1: vec4<f32>,
    dedo_2: vec4<f32>,
    // origem x, origem z, 1 / largura e 1 / profundidade do campo, em mm.
    campo: vec4<f32>,
    // x: LEDs de jogador (bits); y: altura do chão; z: tremor.
    extra: vec4<f32>,
    // rgb: cores do miolo, do alto para o pé; w: onde cada uma fica, em z.
    miolo_cores: array<vec4<f32>, 5>,
    // Costas do controle.
    verso: vec4<f32>,
    // rgb: fundo dos botões de ação; w: quanto resta da casca num corte.
    acao: vec4<f32>,
    // rgb: símbolos parados; w: 1 se as setas do direcional os seguem.
    simbolo: vec4<f32>,
    // Metade esquerda da casca, e o touchpad. `casca` é a metade direita.
    // O w do touchpad vale 1 numa casca de duas cores.
    casca_esquerda: vec4<f32>,
    touchpad: vec4<f32>,
    // xyz: riscos na palmeira, no lado esquerdo e no direito; w: quanto a
    // palmeira impressa clareia ou escurece o touchpad.
    partes: vec4<f32>,
    // x e z das duas pontas de cada risco, em milímetros, nessa ordem.
    riscos: array<vec4<f32>, 288>,
};

@group(0) @binding(0) var<uniform> quadro: Quadro;
@group(0) @binding(1) var t_campo: texture_2d<f32>;
@group(0) @binding(2) var s_campo: sampler;

struct Entrada {
    @location(0) posicao: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // x: oclusão; y: altura em relação ao meio da espessura.
    @location(2) extras: vec2<f32>,
    @location(3) m0: vec4<f32>,
    @location(4) m1: vec4<f32>,
    @location(5) m2: vec4<f32>,
    @location(6) m3: vec4<f32>,
    @location(7) cor: vec4<f32>,
    // x: material; y: brilho de tecla apertada; z: símbolo; w: LED aceso.
    @location(8) parametros: vec4<f32>,
};

struct Saida {
    @builtin(position) clip: vec4<f32>,
    @location(0) mundo: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) local: vec3<f32>,
    @location(3) extras: vec2<f32>,
    @location(4) @interpolate(flat) cor: vec4<f32>,
    @location(5) @interpolate(flat) parametros: vec4<f32>,
};

@vertex
fn vs_principal(e: Entrada) -> Saida {
    let m = mat4x4<f32>(e.m0, e.m1, e.m2, e.m3);
    let mundo = m * vec4<f32>(e.posicao, 1.0);
    var s: Saida;
    s.clip = quadro.vista_proj * mundo;
    s.mundo = mundo.xyz;
    s.normal = (m * vec4<f32>(e.normal, 0.0)).xyz;
    s.local = e.posicao;
    s.extras = e.extras;
    s.cor = e.cor;
    s.parametros = e.parametros;
    return s;
}

// ---------------------------------------------------------------------------
// Luz

fn para_gama(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let alto = 1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(alto, x * 12.92, x <= vec3<f32>(0.0031308));
}

// Estúdio de fotografia: luz principal de cima e da esquerda, preenchimento
// da direita, contraluz nas bordas e reflexo de uma caixa de luz.
fn iluminar(base: vec3<f32>, n: vec3<f32>, v: vec3<f32>, aspereza: f32, oclusao: f32) -> vec3<f32> {
    let l = normalize(quadro.luz.xyz);
    let h = normalize(l + v);
    let ndl = dot(n, l);
    let nv = max(dot(n, v), 0.0);
    let envolta = clamp((ndl + 0.3) / 1.3, 0.0, 1.0);
    let ambiente = mix(quadro.chao.rgb, quadro.ceu.rgb, n.y * 0.5 + 0.5);
    let preenchimento = max(dot(n, normalize(vec3<f32>(0.8, 0.3, -0.5))), 0.0) * 0.22;
    var cor = base * (ambiente * oclusao + vec3<f32>(quadro.luz.w * envolta + preenchimento));

    let expoente = mix(260.0, 10.0, aspereza);
    let especular = pow(max(dot(n, h), 0.0), expoente) * (expoente + 8.0) / 25.0 * max(ndl, 0.0);
    let fresnel = 0.04 + 0.96 * pow(1.0 - nv, 5.0);
    let r = reflect(-v, n);
    let caixa = smoothstep(0.84, 0.97, dot(r, normalize(vec3<f32>(-0.35, 0.85, 0.4))));
    let estudio = mix(quadro.chao.rgb, quadro.ceu.rgb * 1.25, smoothstep(-0.2, 0.6, r.y))
        + vec3<f32>(caixa * 1.4);
    let reflexo = estudio * fresnel * (1.0 - aspereza * 0.85);
    let contraluz = pow(1.0 - nv, 3.0) * 0.12 * clamp(n.y + 0.4, 0.0, 1.0);
    cor += (vec3<f32>(especular * 0.05) + reflexo) * oclusao + vec3<f32>(contraluz);
    return cor;
}

// ---------------------------------------------------------------------------
// Corpo

// LEDs de jogador logo abaixo do touchpad e furos do alto-falante.
const Z_DOS_LEDS: f32 = -15.75;
const PASSO_DOS_LEDS: f32 = 2.25;

fn furos(xz: vec2<f32>) -> f32 {
    var d = 1e3;
    for (var i = 0; i < 6; i++) {
        d = min(d, length(xz - vec2<f32>((f32(i) - 2.5) * 2.5, -12.75)));
    }
    for (var i = 0; i < 5; i++) {
        d = min(d, length(xz - vec2<f32>((f32(i) - 2.0) * 2.5, -10.25)));
    }
    return d - 0.45;
}

// Cor do miolo na altura z.
fn cor_do_miolo(z: f32) -> vec3<f32> {
    var cor = quadro.miolo_cores[0].rgb;
    for (var i = 1; i < 5; i++) {
        let antes = quadro.miolo_cores[i - 1].w;
        let vao = max(quadro.miolo_cores[i].w - antes, 0.001);
        cor = mix(cor, quadro.miolo_cores[i].rgb, clamp((z - antes) / vao, 0.0, 1.0));
    }
    return cor;
}

// Até onde vai a sombra de um corte, em milímetros, e de onde vem a luz dele.
const SOMBRA_DO_CORTE: f32 = 1.5;
const LUZ_DO_CORTE: vec2<f32> = vec2<f32>(-0.6, -0.8);

// Distância até a palmeira do touchpad; a da direita é o espelho.
fn distancia_da_palmeira(xz: vec2<f32>) -> f32 {
    let p = vec2<f32>(-abs(xz.x), xz.y);
    var d = 1e3;
    for (var i = 0; i < i32(quadro.partes.x + 0.5); i++) {
        let risco = quadro.riscos[i];
        let pa = p - risco.xy;
        let ba = risco.zw - risco.xy;
        let h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
        // Largo a 40% do comprimento e fino nas pontas, como no desenho plano.
        let largura = 0.085 * length(ba) * min(h / 0.4, (1.0 - h) / 0.6);
        d = min(d, length(pa - ba * h) - largura);
    }
    return d;
}

// Os cortes da casca. x: a sombra do degrau, que se apaga para o lado fundo;
// y: o fio de luz na quina que olha para ela.
fn cortes(p: vec2<f32>, aa: f32) -> vec2<f32> {
    var de = i32(quadro.partes.x + 0.5);
    var quantos = i32(quadro.partes.y + 0.5);
    if (p.x > 0.0) {
        de += quantos;
        quantos = i32(quadro.partes.z + 0.5);
    }
    var marca = vec2<f32>(0.0);
    for (var i = de; i < de + quantos; i++) {
        let risco = quadro.riscos[i];
        let pa = p - risco.xy;
        let ba = risco.zw - risco.xy;
        let h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
        let d = length(pa - ba * h);
        if (d > SOMBRA_DO_CORTE + aa) {
            continue;
        }
        let fundo = normalize(vec2<f32>(-ba.y, ba.x));
        let virado = dot(fundo, LUZ_DO_CORTE);
        let dentro = smoothstep(-aa, aa, dot(pa, fundo));
        let resto = 1.0 - d / SOMBRA_DO_CORTE;
        let fio = 1.0 - smoothstep(0.12, 0.12 + aa, d);
        // Do lado da luz, só uma sombra fina rente ao fio, por fora.
        let rente = (1.0 - smoothstep(0.1, 0.35 + aa, d)) * (1.0 - dentro) * 0.6;
        let sombra = mix(
            rente,
            max(dentro * resto * resto * 0.8, fio),
            smoothstep(-0.1, 0.35, -virado),
        );
        let luz = fio * smoothstep(-0.1, 0.35, virado);
        marca = max(marca, vec2<f32>(sombra, luz));
    }
    return marca;
}

@fragment
fn fs_corpo(s: Saida) -> @location(0) vec4<f32> {
    // O desenho do corpo (miolo, touchpad, furos) vai colado na peça: usa a
    // posição dela antes de inclinar. Com a do mundo, o miolo escorregava
    // por cima da casca quando o controle girava.
    let uv = (s.local.xz - quadro.campo.xy) * quadro.campo.zw;
    let f = textureSample(t_campo, s_campo, uv);
    // Tamanho de um pixel, em milímetros, para as bordas sem serrilhado.
    let aa = max(length(fwidth(s.local.xz)), 0.02);
    let aa_altura = max(fwidth(s.extras.y), 0.02);

    let n = normalize(s.normal);
    let v = normalize(quadro.olho.xyz - s.mundo);
    let costura = s.extras.y + 1.0;
    let em_cima = smoothstep(-aa_altura, aa_altura, costura);
    let no_miolo = 1.0 - smoothstep(-aa, aa, f.g);
    let no_touchpad = (1.0 - smoothstep(-aa, aa, f.b)) * em_cima;
    let escuro = max(1.0 - em_cima, no_miolo * em_cima);

    let fundo = mix(quadro.verso.rgb, cor_do_miolo(s.local.z), em_cima);
    let lado = smoothstep(-aa, aa, s.local.x);
    var casca = mix(quadro.casca_esquerda.rgb, quadro.casca.rgb, lado);
    // Com duas cores, o centro é uma peça só: o vão entre o touchpad e o miolo
    // e a parede da frente seguem a cor dele, sem emenda no meio.
    let vao = (1.0 - smoothstep(2.6, 3.2, f.b)) * (1.0 - smoothstep(2.6, 3.2, f.g));
    let dx = vec2<f32>(quadro.campo.z, 0.0);
    let dz = vec2<f32>(0.0, quadro.campo.w);
    // Para onde o miolo se afasta: para fora (a casca) ou para dentro, entre as
    // alças.
    let para_fora = sign(s.local.x)
        * (textureSample(t_campo, s_campo, uv + dx).g - textureSample(t_campo, s_campo, uv - dx).g);
    let para_a_frente =
        textureSample(t_campo, s_campo, uv + dz).g - textureSample(t_campo, s_campo, uv - dz).g;
    let parede = (1.0 - smoothstep(0.15, 0.3, para_fora)) * smoothstep(0.0, 0.15, para_a_frente);
    // A testa atrás do touchpad, onde ele se afasta reto para trás.
    let ao_lado =
        abs(textureSample(t_campo, s_campo, uv + dx).b - textureSample(t_campo, s_campo, uv - dx).b);
    let para_tras =
        textureSample(t_campo, s_campo, uv - dz).b - textureSample(t_campo, s_campo, uv + dz).b;
    let testa = (1.0 - smoothstep(0.15, 0.3, ao_lado)) * smoothstep(0.0, 0.15, para_tras);
    let centro = max(max(vao, parede), testa);
    casca = mix(casca, quadro.touchpad.rgb, centro * quadro.touchpad.w);
    var base = mix(casca, fundo, escuro);
    base = mix(base, quadro.touchpad.rgb, no_touchpad);
    var aspereza = mix(0.5, 0.66, escuro);
    aspereza = mix(aspereza, 0.26, no_touchpad);

    // Os cortes da casca e as palmeiras impressas no touchpad.
    let na_casca = (1.0 - escuro) * (1.0 - no_touchpad) * smoothstep(0.1, 0.5, n.y);
    if (quadro.partes.x > 0.5) {
        let corte = cortes(s.local.xz, aa) * na_casca;
        base *= mix(1.0, quadro.acao.w, corte.x);
        base = mix(base, min(base * 2.2 + 0.02, vec3<f32>(1.0)), corte.y * 0.7);
        let na_palmeira = (1.0 - smoothstep(-aa, aa, distancia_da_palmeira(s.local.xz))) * no_touchpad;
        base *= mix(1.0, quadro.partes.w, na_palmeira);
    }

    // Sulcos: em volta do touchpad, na divisa do miolo e na costura de baixo.
    // Os do campo só valem nas faces de cima: nas paredes, a projeção de cima
    // esticaria o sulco numa faixa.
    let de_cima = smoothstep(0.45, 0.75, n.y);
    var sulco = (1.0 - smoothstep(0.12, 0.35 + aa, abs(f.b))) * em_cima * de_cima;
    sulco = max(
        sulco,
        (1.0 - smoothstep(0.08, 0.25 + aa, abs(f.g))) * em_cima * de_cima * (1.0 - no_touchpad),
    );
    sulco = max(sulco, 1.0 - smoothstep(0.05, 0.16 + aa_altura, abs(costura)));
    base *= 1.0 - 0.6 * sulco;

    // Furos do alto-falante.
    let furo = 1.0 - smoothstep(-aa, aa, furos(s.local.xz));
    base *= 1.0 - 0.8 * furo * em_cima;

    var emissao = vec3<f32>(0.0);

    // Barra de luz: acesa na cor escolhida; apagada, um plástico fumê.
    let faixa = (1.0 - smoothstep(0.75, 0.75 + aa, f.a)) * em_cima * (1.0 - no_touchpad);
    let luz = quadro.barra.rgb * quadro.barra.w;
    base = mix(base, vec3<f32>(0.03), faixa);
    aspereza = mix(aspereza, 0.15, faixa);
    emissao += luz * faixa * 1.6;
    emissao += luz * exp(-f.a / 2.2) * 0.22 * em_cima * (1.0 - faixa);

    // LEDs de jogador.
    let leds = u32(quadro.extra.x + 0.5);
    for (var i = 0u; i < 5u; i++) {
        let centro = vec2<f32>((f32(i) - 2.0) * PASSO_DOS_LEDS, Z_DOS_LEDS);
        let d = length(s.local.xz - centro) - 0.5;
        let dentro = (1.0 - smoothstep(-aa, aa, d)) * em_cima;
        if (((leds >> i) & 1u) == 1u) {
            emissao += vec3<f32>(1.6) * dentro + vec3<f32>(0.35) * exp(-max(d, 0.0) * 1.5) * em_cima;
        } else {
            base = mix(base, base * 0.7, dentro);
        }
    }

    // Dedos no touchpad e clique.
    for (var i = 0; i < 2; i++) {
        var dedo = quadro.dedo_1;
        if (i == 1) {
            dedo = quadro.dedo_2;
        }
        let d = length(s.local.xz - dedo.xy);
        let ponto = exp(-d * d / 7.0) * 1.3 + (1.0 - smoothstep(2.2, 2.2 + aa, abs(d - 3.2))) * 0.5;
        emissao += quadro.destaque.rgb * ponto * dedo.z * no_touchpad * de_cima;
    }
    let borda = 1.0 - smoothstep(0.0, 1.4 + aa, abs(f.b));
    emissao += quadro.destaque.rgb * quadro.dedo_1.w * (0.08 * no_touchpad + 0.9 * borda * em_cima) * de_cima;

    let cor = iluminar(base, n, v, aspereza, s.extras.x) + emissao;
    return vec4<f32>(para_gama(cor), 1.0);
}

// ---------------------------------------------------------------------------
// Peças

// Triângulo equilátero de lado 2r, com a ponta em +y.
fn sd_triangulo(entrada: vec2<f32>, r: f32) -> f32 {
    let k = sqrt(3.0);
    var p = entrada;
    p.x = abs(p.x) - r;
    p.y = p.y + r / k;
    if (p.x + k * p.y > 0.0) {
        p = vec2<f32>(p.x - k * p.y, -k * p.x - p.y) / 2.0;
    }
    p.x -= clamp(p.x, -2.0 * r, 0.0);
    return -length(p) * sign(p.y);
}

fn sd_segmento(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    return length(pa - ba * h);
}

fn sd_caixa(p: vec2<f32>, meia: vec2<f32>) -> f32 {
    let d = abs(p) - meia;
    return length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0);
}

// Símbolo dos botões de ação, visto de cima: x para a direita, y para longe
// do jogador.
fn sd_simbolo(qual: i32, p: vec2<f32>) -> f32 {
    let traco = 0.33;
    switch qual {
        case 1: {
            return abs(sd_triangulo(p - vec2<f32>(0.0, 0.25), 1.85)) - traco;
        }
        case 2: {
            return abs(length(p) - 1.85) - traco;
        }
        case 3: {
            let a = sd_segmento(p, vec2<f32>(-1.55, -1.55), vec2<f32>(1.55, 1.55));
            let b = sd_segmento(p, vec2<f32>(-1.55, 1.55), vec2<f32>(1.55, -1.55));
            return min(a, b) - traco;
        }
        case 4: {
            return abs(sd_caixa(p, vec2<f32>(1.5))) - traco;
        }
        case 7: {
            // Anel com um X, no estilo do botão Guia do Xbox (sem copiar o
            // logo): o botão PS tem raio 4,3.
            let anel = abs(length(p) - 3.05) - 0.3;
            let a = sd_segmento(p, vec2<f32>(-1.35, -1.35), vec2<f32>(1.35, 1.35));
            let b = sd_segmento(p, vec2<f32>(-1.35, 1.35), vec2<f32>(1.35, -1.35));
            return min(anel, min(a, b) - 0.34);
        }
        default: {
            return 1e3;
        }
    }
}

// Pontos de borracha em volta do topo do analógico.
fn pontos_do_analogico(local: vec3<f32>) -> f32 {
    let r = length(local.xz);
    var angulo = atan2(local.z, local.x);
    var d = 1e3;
    for (var anel = 0; anel < 3; anel++) {
        let raio = 6.0 + f32(anel) * 0.85;
        let quantos = 26.0 + f32(anel) * 4.0;
        let fatia = 6.2831853 / quantos;
        let a = (floor(angulo / fatia) + 0.5) * fatia;
        let centro = vec2<f32>(cos(a), sin(a)) * raio;
        d = min(d, length(local.xz - centro));
    }
    return d - 0.26;
}

@fragment
fn fs_pecas(s: Saida) -> @location(0) vec4<f32> {
    let aa = max(length(fwidth(s.local.xz)), 0.01);
    let n = normalize(s.normal);
    let v = normalize(quadro.olho.xyz - s.mundo);
    let material = i32(s.parametros.x + 0.5);
    let brilho = s.parametros.y;
    let simbolo = i32(s.parametros.z + 0.5);
    let nv = max(dot(n, v), 0.0);
    let em_cima = smoothstep(0.55, 0.8, n.y);

    var base = s.cor.rgb;
    var aspereza = 0.42;
    var emissao = vec3<f32>(0.0);

    // Peças desenhadas antes do laço: as funções de distância usam fwidth,
    // que só vale em controle de fluxo uniforme.
    let p2 = vec2<f32>(s.local.x, -s.local.z);
    let d_simbolo = sd_simbolo(simbolo, p2);
    let d_seta = sd_triangulo(vec2<f32>(s.local.z, s.local.x - 8.7), 1.05);
    let d_pontos = pontos_do_analogico(s.local);
    let d_led = sd_caixa(s.local.xz, vec2<f32>(2.4, 0.32));

    if (material == 2) {
        // Botão translúcido: fumê brilhante, com o símbolo em cinza que
        // acende na cor dele.
        base = quadro.acao.rgb;
        aspereza = 0.1;
        let no_simbolo = (1.0 - smoothstep(-aa, aa, d_simbolo)) * em_cima;
        // Num botão claro a luz some: apertado, ele se pinta da cor e o
        // símbolo fica branco.
        let claro = step(0.4, dot(base, vec3<f32>(0.2126, 0.7152, 0.0722)));
        base = mix(base, s.cor.rgb * 0.45, brilho * claro);
        let aceso = mix(s.cor.rgb, vec3<f32>(1.0), claro);
        base = mix(base, mix(quadro.simbolo.rgb, aceso, brilho), no_simbolo);
        emissao += s.cor.rgb * no_simbolo * brilho * 1.8;
        emissao += s.cor.rgb * brilho * 0.25 * (0.3 + pow(1.0 - nv, 2.0)) * (1.0 - claro);
    } else if (material == 3) {
        // Borracha do analógico, com pontos em volta do topo.
        aspereza = 0.72;
        let r = length(s.local.xz);
        let no_topo = smoothstep(6.4, 7.0, s.local.y) * (1.0 - smoothstep(7.9, 8.3, r));
        let ponto = (1.0 - smoothstep(-aa, aa, d_pontos)) * no_topo;
        base *= 1.0 - 0.45 * ponto;
    } else {
        aspereza = 0.4;
        if (simbolo == 5) {
            // Seta gravada no braço do direcional.
            let seta = (1.0 - smoothstep(-aa, aa, d_seta)) * em_cima;
            let gravada = mix(base * 0.55 + vec3<f32>(0.01), quadro.simbolo.rgb, quadro.simbolo.w);
            base = mix(base, gravada, seta);
        }
        if (simbolo == 6) {
            // Faixa do LED do mudo.
            let faixa = (1.0 - smoothstep(-aa, aa, d_led)) * em_cima;
            let laranja = vec3<f32>(1.0, 0.25, 0.03);
            emissao += laranja * faixa * s.parametros.w * 2.2;
            base = mix(base, vec3<f32>(0.06), faixa * (1.0 - s.parametros.w));
        }
        if (simbolo == 7) {
            // Botão no estilo do Guia do Xbox: anel e X acesos em verde.
            let marca = (1.0 - smoothstep(-aa, aa, d_simbolo)) * em_cima;
            let verde = vec3<f32>(0.06, 0.8, 0.1);
            base = mix(base, verde * 0.3, marca);
            emissao += verde * marca * s.parametros.w * 1.7;
            emissao += verde * em_cima * s.parametros.w * 0.04;
        }
    }

    // Tecla apertada: borda acesa na cor de destaque.
    emissao += quadro.destaque.rgb * brilho * (0.12 + 0.9 * pow(1.0 - nv, 2.5));

    let cor = iluminar(base, n, v, aspereza, 1.0) + emissao;
    return vec4<f32>(para_gama(cor), 1.0);
}

// ---------------------------------------------------------------------------
// Sombra no chão, com a forma do contorno.

struct SaidaDaSombra {
    @builtin(position) clip: vec4<f32>,
    @location(0) xz: vec2<f32>,
    // A mesma posição na tela, para saber quanto falta até a borda do desenho.
    @location(1) tela: vec4<f32>,
};

@vertex
fn vs_sombra(@builtin(vertex_index) i: u32) -> SaidaDaSombra {
    var cantos = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = cantos[i];
    let xz = quadro.campo.xy + c / quadro.campo.zw;
    var s: SaidaDaSombra;
    s.clip = quadro.vista_proj * vec4<f32>(xz.x, quadro.extra.y, xz.y, 1.0);
    s.xz = xz;
    s.tela = s.clip;
    return s;
}

@fragment
fn fs_sombra(s: SaidaDaSombra) -> @location(0) vec4<f32> {
    let uv = (s.xz - quadro.campo.xy) * quadro.campo.zw;
    let d = textureSample(t_campo, s_campo, uv).r;
    let alfa = 0.34 * (1.0 - smoothstep(-14.0, 18.0, d)) + 0.18 * (1.0 - smoothstep(-6.0, 4.0, d));
    // A sombra some antes da borda do desenho. Sem isso, terminava numa linha
    // reta embaixo do controle.
    let borda = abs(s.tela.xy / s.tela.w);
    let some = (1.0 - smoothstep(0.86, 1.0, borda.x)) * (1.0 - smoothstep(0.78, 0.99, borda.y));
    return vec4<f32>(0.0, 0.0, 0.0, alfa * some);
}
