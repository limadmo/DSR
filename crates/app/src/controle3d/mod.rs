//! O DualSense em 3D, desenhado pela placa de vídeo.
//!
//! O modelo é montado uma vez, numa thread à parte, a partir do contorno
//! medido para o desenho 2D ([`modelo`]). A cada quadro, a interface diz o
//! que está apertado, a câmera gira até a tecla em uso ([`pose`]) e a placa
//! desenha tudo com luz de estúdio ([`gpu`]). Arrastar com o mouse gira o
//! controle à mão.
//!
//! A vista só pede o quadro seguinte enquanto a câmera está indo a algum
//! lugar ([`pose::Ritmo`]). Parada, ela não custa quadro nenhum (issue 47).
//!
//! Sem placa de vídeo (renderizador sem `wgpu`) e enquanto o modelo não fica
//! pronto, aparece o desenho 2D.

mod campo;
mod gpu;
mod malha;
mod modelo;
mod pose;
mod vetor;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use eframe::egui::{self, Color32, CursorIcon, Rgba, Sense, Ui, vec2};
use eframe::egui_wgpu;

use crate::desenho::{self, Cena};
use crate::dualsense::{
    self, COR_DO_CIRCULO, COR_DO_QUADRADO, COR_DO_TRIANGULO, COR_DO_XIS, TOUCHPAD,
};
use crate::relevo;
use crate::tema;

use campo::em_mm;
use modelo::{Detalhe, Modelo};
use pose::{Camera, CoresDasPecas, EstadoDasPecas, Peca, Ritmo};
use vetor::{M4, v3};

/// Tempo para uma tecla acender e afundar, em segundos.
const ANIMACAO_DA_TECLA: f32 = 0.08;
/// Altura do chão onde cai a sombra.
const CHAO: f32 = -45.0;
/// Altura do eixo em que o controle balança no teste de vibração de um
/// lado só: o meio do corpo.
const CENTRO_DO_TREMOR: f32 = -10.0;
/// Folga somada à hora marcada pela câmera, em segundos: o quadro sai logo
/// depois da hora, e não um instante antes.
const FOLGA_DA_ESPERA: f64 = 0.02;
/// Maior espera aceita da câmera, em segundos.
const MAIOR_ESPERA: f64 = 60.0;

/// Daqui a quanto tempo pedir o quadro que a câmera marcou para `em`
/// segundos. Valor estranho (negativo, infinito) vira uma espera válida.
fn espera_da_camera(em: f64) -> Duration {
    let segundos = if em.is_finite() { em } else { 0.0 };
    Duration::from_secs_f64(segundos.clamp(0.0, MAIOR_ESPERA) + FOLGA_DA_ESPERA)
}

/// A vista 3D do controle, com a câmera que dura entre quadros.
pub struct Vista {
    modelo: Arc<OnceLock<Arc<Modelo>>>,
    camera: Camera,
    ligada: bool,
}

impl Vista {
    /// Prepara a placa de vídeo e começa a montar o modelo.
    pub fn nova(cc: &eframe::CreationContext<'_>) -> Self {
        let modelo = Arc::new(OnceLock::new());
        let mut ligada = false;
        if let Some(estado) = &cc.wgpu_render_state {
            estado
                .renderer
                .write()
                .callback_resources
                .insert(gpu::Recursos::novos(&estado.device, estado.target_format));
            let destino = Arc::clone(&modelo);
            let ctx = cc.egui_ctx.clone();
            ligada = std::thread::Builder::new()
                .name("modelo-3d".to_owned())
                .spawn(move || {
                    let _ = destino.set(Arc::new(modelo::montar(Detalhe::Final)));
                    ctx.request_repaint();
                })
                .is_ok();
        }
        Self {
            modelo,
            camera: Camera::default(),
            ligada,
        }
    }

    /// A mesma vista na placa de vídeo de outra janela. O modelo pronto passa
    /// adiante; a câmera recomeça, porque anda pelo relógio da janela.
    pub fn em_outra_janela(self, cc: &eframe::CreationContext<'_>) -> Self {
        let Some(estado) = cc
            .wgpu_render_state
            .as_ref()
            .filter(|_| self.modelo.get().is_some())
        else {
            return Self::nova(cc);
        };
        estado
            .renderer
            .write()
            .callback_resources
            .insert(gpu::Recursos::novos(&estado.device, estado.target_format));
        Self {
            camera: Camera::default(),
            ..self
        }
    }

    /// Desenha o controle ocupando a largura disponível.
    pub fn mostrar(&mut self, ui: &mut Ui, cena: &Cena<'_>) {
        let modelo = if self.ligada {
            self.modelo.get().cloned()
        } else {
            None
        };
        let Some(modelo) = modelo else {
            desenho::controle(ui, cena);
            return;
        };

        let largura = ui.available_width();
        // Cabe na parte visível da janela, junto com o resto da página.
        let altura = (ui.clip_rect().height() * 0.56)
            .min(cena.largura_maxima * 0.75)
            .min(largura * 0.62)
            .max(220.0);
        // Arrasta com o mouse, mas fica fora do caminho do foco: pelo controle
        // não há o que escolher aqui (issue 56).
        let (rect, resposta) = ui.allocate_exact_size(vec2(largura, altura), Sense::DRAG);
        let resposta = resposta.on_hover_cursor(CursorIcon::Grab);
        let arrasto = if resposta.dragged() {
            let d = resposta.drag_delta();
            [d.x, d.y]
        } else {
            [0.0; 2]
        };
        let agora = ui.input(|i| i.time);
        let teclas = cena.entrada.filter(|_| cena.seguir_teclas);
        match self.camera.atualizar(agora, teclas, arrasto) {
            Ritmo::Vivo => desenho::animar_ao_vivo(ui.ctx()),
            Ritmo::Espera { em } => ui.ctx().request_repaint_after(espera_da_camera(em)),
            Ritmo::Parada => {}
        }

        let p = tema::paleta(ui);
        let estado = estado_das_pecas(ui, resposta.id, cena);
        let cores = cores_das_pecas(&p);
        let instancias = pose::instancias(&modelo.encaixes, &estado, &cores);

        let (mut vista_proj, olho) = self.camera.matriz(
            rect.aspect_ratio(),
            &modelo.casco,
            (cena.inclinacao != [0.0; 2]).then(|| pose::giro_da_inclinacao(cena.inclinacao)),
        );
        if cena.tremor > 0.0 {
            let t = agora as f32;
            let lado = cena.lado_do_tremor.clamp(-1.0, 1.0);
            let tremido = v3(
                (t * 71.0).sin() * 0.8,
                (t * 53.0).sin() * 0.5,
                (t * 61.0).sin() * 0.7,
            );
            // Com um lado só, o controle balança em torno da ponta do outro
            // lado: quem vibra sacode, a outra ponta quase não mexe.
            let mut sacudida = M4::translacao(tremido * cena.tremor * (1.0 - 0.7 * lado.abs()));
            if lado != 0.0 {
                let meia_largura = modelo
                    .casco
                    .iter()
                    .fold(0.0_f32, |maior, p| maior.max(p.x.abs()));
                let pivo = v3(-lado * meia_largura, CENTRO_DO_TREMOR, 0.0);
                let angulo = (t * 67.0).sin() * 0.016 * cena.tremor * lado.abs();
                sacudida =
                    sacudida * M4::translacao(pivo) * M4::giro_z(angulo) * M4::translacao(-pivo);
            }
            vista_proj = vista_proj * sacudida;
        }
        let quadro = bytes_do_quadro(&vista_proj, olho, &modelo, &p, cena);

        let ppp = ui.ctx().pixels_per_point();
        let tamanho = [
            (rect.width() * ppp).round().max(1.0) as u32,
            (rect.height() * ppp).round().max(1.0) as u32,
        ];
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            rect,
            gpu::Pintura {
                modelo,
                quadro,
                instancias: gpu::Pintura::bytes_das_instancias(&instancias),
                tamanho,
            },
        ));
    }
}

/// Quanto cada peça está apertada, animado.
fn estado_das_pecas(ui: &Ui, id: egui::Id, cena: &Cena<'_>) -> EstadoDasPecas {
    let Some(e) = cena.entrada else {
        let mut estado = EstadoDasPecas::PARADO;
        estado.led_do_mudo = cena.led_do_mudo;
        estado.botao_xbox = cena.botao_xbox;
        estado.inclinacao = cena.inclinacao;
        return estado;
    };
    let mut apertos = [0.0; 18];
    for (indice, peca) in Peca::TODAS.iter().enumerate() {
        apertos[indice] = desenho::animar_em(
            ui,
            id.with(("tecla3d", indice)),
            peca.apertada(e),
            ANIMACAO_DA_TECLA,
        );
    }
    let eixo = |v: u8| (f32::from(v) - 127.5) / 127.5;
    EstadoDasPecas {
        apertos,
        analogicos: [
            [eixo(e.analogico_esquerdo.x), eixo(e.analogico_esquerdo.y)],
            [eixo(e.analogico_direito.x), eixo(e.analogico_direito.y)],
        ],
        gatilhos: [
            f32::from(e.gatilho_esquerdo) / 255.0,
            f32::from(e.gatilho_direito) / 255.0,
        ],
        led_do_mudo: cena.led_do_mudo,
        botao_xbox: cena.botao_xbox,
        inclinacao: cena.inclinacao,
    }
}

fn linear(cor: Color32) -> [f32; 4] {
    let c = Rgba::from(cor);
    [c.r(), c.g(), c.b(), 1.0]
}

fn cores_das_pecas(p: &tema::Paleta) -> CoresDasPecas {
    let casca_clara = dualsense::casca_clara(p);
    let tecla = p
        .miolo
        .lerp_to_gamma(Color32::WHITE, if casca_clara { 0.05 } else { 0.09 });
    CoresDasPecas {
        tecla: linear(p.pele.map_or(tecla, |pele| pele.tecla)),
        analogico: linear(p.pele.map_or(tecla, |pele| pele.analogico)),
        // Ombros e gatilhos são pretos, como no DualSense, só um pouco mais
        // claros que o miolo para não sumirem contra a carcaça.
        ombro: linear(
            p.pele
                .map_or(p.miolo.lerp_to_gamma(Color32::WHITE, 0.14), |pele| {
                    pele.ombro
                }),
        ),
        gatilho: linear(
            p.pele
                .map_or(p.miolo.lerp_to_gamma(Color32::WHITE, 0.12), |pele| {
                    pele.ombro
                }),
        ),
        simbolos: [
            COR_DO_TRIANGULO,
            COR_DO_CIRCULO,
            COR_DO_XIS,
            COR_DO_QUADRADO,
        ]
        .map(linear),
    }
}

/// Ponto do touchpad, de 0 a 1 em cada eixo, em milímetros sobre o corpo.
fn no_touchpad(u: f32, v: f32) -> [f32; 2] {
    let canto = |i: usize| {
        let ([x, y], _) = TOUCHPAD[i];
        em_mm(egui::pos2(x, y))
    };
    let [a, b, c, d] = [canto(0), canto(1), canto(2), canto(3)];
    let cima = [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
    let baixo = [d[0] + (c[0] - d[0]) * u, d[1] + (c[1] - d[1]) * u];
    [
        cima[0] + (baixo[0] - cima[0]) * v,
        cima[1] + (baixo[1] - cima[1]) * v,
    ]
}

/// O bloco de dados do quadro, na ordem do `struct Quadro` do sombreador.
fn bytes_do_quadro(
    vista_proj: &M4,
    olho: vetor::V3,
    modelo: &Modelo,
    p: &tema::Paleta,
    cena: &Cena<'_>,
) -> Vec<u8> {
    let casca_clara = dualsense::casca_clara(p);
    let destaque = linear(p.destaque);
    let lados = p.pele.and_then(|pele| pele.lados);
    // A luz da cena clareia a casca. Na branca não se nota; na colorida, o tom
    // muda, então ela entra mais escura.
    let casca = |cor: Color32| {
        let [r, g, b, a] = linear(cor);
        let quanto = if lados.is_some() { 0.78 } else { 1.0 };
        [r * quanto, g * quanto, b * quanto, a]
    };
    let mistura = |a: [f32; 4], b: [f32; 4], t: f32| -> [f32; 4] {
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
    };
    let ceu = mistura([0.46, 0.48, 0.53, 1.0], destaque, 0.08);
    let chao = if casca_clara {
        [0.16, 0.16, 0.17, 1.0]
    } else {
        [0.07, 0.07, 0.08, 1.0]
    };
    let luz = v3(-0.45, 0.85, 0.35).normalized();
    let barra = linear(cena.cor_da_luz);
    let acesa = if cena.cor_da_luz == Color32::BLACK {
        0.0
    } else {
        1.0
    };

    let mut dedos = [[0.0f32; 4]; 2];
    let mut clique = 0.0;
    if let Some(e) = cena.entrada {
        for (dedo, toque) in dedos.iter_mut().zip(e.toques) {
            if toque.ativo {
                let u = f32::from(toque.x) / f32::from(ds_nucleo::entrada::LARGURA_DO_TOUCHPAD);
                let v = f32::from(toque.y) / f32::from(ds_nucleo::entrada::ALTURA_DO_TOUCHPAD);
                let [x, z] = no_touchpad(u.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
                *dedo = [x, z, 1.0, 0.0];
            } else {
                *dedo = [0.0, 0.0, 0.0, 0.0];
            }
        }
        clique = if e.botoes.touchpad() { 1.0 } else { 0.0 };
    }
    dedos[0][3] = clique;

    let campo = &modelo.campo;
    let largura = campo.largura as f32 * campo.passo;
    let profundidade = campo.altura as f32 * campo.passo;
    let campo_uniforme = [
        campo.origem[0] - campo.passo / 2.0,
        campo.origem[1] - campo.passo / 2.0,
        1.0 / largura,
        1.0 / profundidade,
    ];

    let mut valores: Vec<f32> = Vec::with_capacity(gpu::BYTES_DO_QUADRO / 4);
    for coluna in vista_proj.0 {
        valores.extend(coluna);
    }
    valores.extend([olho.x, olho.y, olho.z, 1.0]);
    valores.extend([luz.x, luz.y, luz.z, if casca_clara { 0.82 } else { 0.95 }]);
    valores.extend(casca(p.corpo));
    valores.extend(linear(p.miolo));
    valores.extend([barra[0], barra[1], barra[2], acesa]);
    valores.extend(destaque);
    valores.extend(ceu);
    valores.extend(chao);
    valores.extend(dedos[0]);
    valores.extend(dedos[1]);
    valores.extend(campo_uniforme);
    // Palmeira do touchpad, lado esquerdo e lado direito, um depois do outro.
    let riscos = match p.pele {
        Some(pele) if pele.relevo => {
            let r = relevo::do_controle();
            [&r.palmeira[..], &r.esquerda[..], &r.direita[..]]
        }
        _ => [&[][..]; 3],
    };
    valores.extend([
        f32::from(cena.leds_de_jogador & 0x1F),
        CHAO,
        cena.tremor,
        0.0,
    ]);
    // O acabamento: sem ele, o miolo é de uma cor só, por cima e por baixo, e
    // os botões de ação saem dele.
    let miolo = p.pele.map_or([(0.0, p.miolo); 5], |pele| pele.miolo);
    for (altura, cor) in miolo {
        let [r, g, b, _] = linear(cor);
        valores.extend([r, g, b, em_mm(egui::pos2(0.0, altura))[1]]);
    }
    let [r, g, b, _] = linear(p.miolo);
    let (verso, acao, simbolo) = match p.pele {
        Some(pele) => (
            linear(lados.map_or(p.corpo, |l| l.centro)),
            linear(pele.tecla),
            // O último valor diz que as setas do direcional têm a mesma cor.
            linear(pele.simbolo),
        ),
        None => (
            [r, g, b, 1.0],
            [r, g, b, 1.0].map(|v| v * 1.35 + 0.012),
            [0.42, 0.42, 0.42, 0.0],
        ),
    };
    valores.extend(verso);
    // Quanto resta da casca no fundo de um corte.
    let no_corte = if casca_clara { 0.45 } else { 0.3 };
    valores.extend([acao[0], acao[1], acao[2], no_corte]);
    valores.extend(simbolo);
    valores.extend(casca(lados.map_or(p.corpo, |l| l.esquerdo)));
    // O último valor diz que a casca tem duas cores.
    let [r, g, b, _] = linear(lados.map_or(p.corpo, |l| l.centro));
    valores.extend([r, g, b, if lados.is_some() { 1.0 } else { 0.0 }]);
    // Quantos riscos há em cada parte e quanto a palmeira impressa clareia ou
    // escurece o touchpad.
    valores.extend(riscos.map(|parte| parte.len() as f32));
    valores.push(if casca_clara { 0.62 } else { 3.4 });
    let mut todos = riscos.into_iter().flatten();
    for _ in 0..relevo::LIMITE {
        valores.extend(todos.next().map_or([0.0; 4], |r| {
            let ([ax, az], [bx, bz]) = (em_mm(r.de), em_mm(r.ate));
            [ax, az, bx, bz]
        }));
    }
    debug_assert_eq!(valores.len() * 4, gpu::BYTES_DO_QUADRO);
    valores.iter().flat_map(|v| v.to_ne_bytes()).collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_espera_da_camera_e_sempre_uma_duracao_valida() {
        assert_eq!(espera_da_camera(1.8).as_millis(), 1820);
        // Hora que já passou, ou valor estranho: o quadro sai logo.
        for em in [0.0, -3.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(espera_da_camera(em).as_millis(), 20, "{em}");
        }
        // Espera enorme não estoura a duração.
        assert_eq!(espera_da_camera(1e300).as_millis(), 60_020);
    }

    #[test]
    fn os_cantos_do_touchpad_caem_nos_cantos_do_desenho() {
        let [x, z] = no_touchpad(0.0, 0.0);
        assert!((x + 32.75).abs() < 0.01 && (z + 50.25).abs() < 0.01);
        let [x, z] = no_touchpad(1.0, 1.0);
        assert!((x - 29.75).abs() < 0.01 && (z + 17.75).abs() < 0.01);
    }
}
