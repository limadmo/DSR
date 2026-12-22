//! Temas: paletas de cor, fundo em degradê e brilhos.
//!
//! "Seguir o sistema" usa a paleta clara ou a escura conforme o sistema, e
//! troca sozinho quando o sistema troca. Os outros temas fixam uma paleta.
//! Os temas inspirados em consoles usam só cores, sem logotipos nem marcas.
//!
//! O egui guarda um estilo para o modo claro e outro para o escuro. Cada
//! tema monta os dois estilos a partir das paletas e diz qual modo usar. A
//! paleta em uso fica na memória do egui, para os desenhos acharem as cores
//! que o estilo não tem (degradê, corpo do controle, brilhos).

use std::f32::consts::TAU;

use crate::idioma::{Textos, t};

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Id, Margin, Mesh, Painter, Pos2, Rect, Stroke, Style,
    TextStyle, Theme, ThemePreference, Vec2, vec2,
};

/// Raio dos cantos de botões e campos.
const RAIO: u8 = 10;
/// Raio dos cantos dos cartões.
pub const RAIO_DO_CARTAO: u8 = 16;

/// Verde de "tudo certo".
pub const VERDE: Color32 = Color32::from_rgb(0x2E, 0xC2, 0x72);
/// Âmbar de "atenção".
pub const AMBAR: Color32 = Color32::from_rgb(0xF0, 0xA8, 0x1C);
/// Vermelho de "problema".
pub const VERMELHO: Color32 = Color32::from_rgb(0xF0, 0x4A, 0x5A);

/// Cores de um tema.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paleta {
    /// Paleta escura: texto claro sobre fundo escuro.
    pub escura: bool,
    /// Cor do alto do fundo.
    pub fundo_topo: Color32,
    /// Cor do pé do fundo.
    pub fundo_base: Color32,
    /// Barra lateral.
    pub lateral: Color32,
    /// Cartões.
    pub cartao: Color32,
    /// Bordas finas.
    pub borda: Color32,
    /// Texto principal.
    pub texto: Color32,
    /// Texto de apoio.
    pub texto_fraco: Color32,
    /// Cor de destaque.
    pub destaque: Color32,
    /// Segunda cor, para brilhos do fundo.
    pub destaque_2: Color32,
    /// Texto sobre a cor de destaque.
    pub sobre_destaque: Color32,
    /// Corpo do controle desenhado.
    pub corpo: Color32,
    /// Miolo do controle desenhado (onde ficam os botões).
    pub miolo: Color32,
    /// Teclas paradas, campos e trilhos.
    pub tecla: Color32,
}

impl Paleta {
    /// Clara e limpa, para o modo claro do sistema.
    pub const CLARA: Self = Self {
        escura: false,
        fundo_topo: Color32::from_rgb(0xF6, 0xF8, 0xFC),
        fundo_base: Color32::from_rgb(0xE6, 0xEB, 0xF4),
        lateral: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        cartao: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        borda: Color32::from_rgb(0xDD, 0xE3, 0xEE),
        texto: Color32::from_rgb(0x14, 0x19, 0x24),
        texto_fraco: Color32::from_rgb(0x6A, 0x73, 0x86),
        destaque: Color32::from_rgb(0x1A, 0x66, 0xF5),
        destaque_2: Color32::from_rgb(0x7C, 0x4D, 0xFF),
        sobre_destaque: Color32::WHITE,
        corpo: Color32::from_rgb(0xF5, 0xF6, 0xF9),
        miolo: Color32::from_rgb(0x1B, 0x1C, 0x21),
        tecla: Color32::from_rgb(0xE9, 0xED, 0xF4),
    };

    /// Escura e limpa, para o modo escuro do sistema.
    pub const ESCURA: Self = Self {
        escura: true,
        fundo_topo: Color32::from_rgb(0x1A, 0x1E, 0x27),
        fundo_base: Color32::from_rgb(0x0E, 0x10, 0x15),
        lateral: Color32::from_rgb(0x12, 0x14, 0x1A),
        cartao: Color32::from_rgb(0x1C, 0x20, 0x29),
        borda: Color32::from_rgb(0x2B, 0x31, 0x3D),
        texto: Color32::from_rgb(0xEC, 0xEF, 0xF5),
        texto_fraco: Color32::from_rgb(0x8C, 0x94, 0xA6),
        destaque: Color32::from_rgb(0x5B, 0x9B, 0xFF),
        destaque_2: Color32::from_rgb(0x9B, 0x7B, 0xFF),
        sobre_destaque: Color32::WHITE,
        corpo: Color32::from_rgb(0x3A, 0x3D, 0x45),
        miolo: Color32::from_rgb(0x16, 0x17, 0x1B),
        tecla: Color32::from_rgb(0x2C, 0x32, 0x3E),
    };

    /// Inspirada no PS5: azul profundo, controle branco com miolo preto.
    pub const PS5: Self = Self {
        escura: true,
        fundo_topo: Color32::from_rgb(0x0C, 0x24, 0x5C),
        fundo_base: Color32::from_rgb(0x03, 0x06, 0x12),
        lateral: Color32::from_rgb(0x05, 0x0B, 0x1E),
        cartao: Color32::from_rgb(0x0D, 0x19, 0x38),
        borda: Color32::from_rgb(0x1F, 0x33, 0x63),
        texto: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        texto_fraco: Color32::from_rgb(0x9C, 0xB0, 0xDB),
        destaque: Color32::from_rgb(0x1E, 0x8C, 0xFF),
        destaque_2: Color32::from_rgb(0x00, 0xC8, 0xFF),
        sobre_destaque: Color32::WHITE,
        corpo: Color32::from_rgb(0xF3, 0xF5, 0xFA),
        miolo: Color32::from_rgb(0x17, 0x18, 0x1D),
        tecla: Color32::from_rgb(0x1A, 0x28, 0x4D),
    };

    /// Inspirada no Xbox: carvão com verde.
    pub const XBOX: Self = Self {
        escura: true,
        fundo_topo: Color32::from_rgb(0x16, 0x2B, 0x18),
        fundo_base: Color32::from_rgb(0x07, 0x09, 0x07),
        lateral: Color32::from_rgb(0x0C, 0x0F, 0x0C),
        cartao: Color32::from_rgb(0x17, 0x1B, 0x17),
        borda: Color32::from_rgb(0x2A, 0x33, 0x2A),
        texto: Color32::from_rgb(0xF2, 0xF4, 0xF2),
        texto_fraco: Color32::from_rgb(0x98, 0xA6, 0x98),
        destaque: Color32::from_rgb(0x2C, 0xB8, 0x3A),
        destaque_2: Color32::from_rgb(0x9B, 0xE5, 0x4A),
        sobre_destaque: Color32::WHITE,
        corpo: Color32::from_rgb(0x3A, 0x3E, 0x3A),
        miolo: Color32::from_rgb(0x15, 0x16, 0x15),
        tecla: Color32::from_rgb(0x2A, 0x30, 0x2A),
    };
}

/// Os temas que a pessoa escolhe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tema {
    /// Claro ou escuro, conforme o sistema.
    Sistema,
    /// Sempre claro.
    Claro,
    /// Sempre escuro.
    Escuro,
    /// Inspirado no PS5.
    Ps5,
    /// Inspirado no Xbox.
    Xbox,
}

impl Tema {
    /// Todos, na ordem da tela.
    pub const TODOS: [Self; 5] = [
        Self::Sistema,
        Self::Claro,
        Self::Escuro,
        Self::Ps5,
        Self::Xbox,
    ];

    /// Nome na tela.
    pub fn nome(self) -> &'static str {
        self.nome_em(t())
    }

    /// Nome na tela, nos textos de um idioma.
    pub const fn nome_em(self, t: &Textos) -> &'static str {
        match self {
            Self::Sistema => t.tema_sistema,
            Self::Claro => t.tema_claro,
            Self::Escuro => t.tema_escuro,
            Self::Ps5 => t.tema_ps5,
            Self::Xbox => t.tema_xbox,
        }
    }

    /// Frase curta sobre o tema.
    pub fn descricao(self) -> &'static str {
        let t = t();
        match self {
            Self::Sistema => t.tema_sistema_nota,
            Self::Claro => t.tema_claro_nota,
            Self::Escuro => t.tema_escuro_nota,
            Self::Ps5 => t.tema_ps5_nota,
            Self::Xbox => t.tema_xbox_nota,
        }
    }

    /// Paletas do modo claro e do escuro, e o modo a usar.
    const fn montagem(self) -> (Paleta, Paleta, ThemePreference) {
        match self {
            Self::Sistema => (Paleta::CLARA, Paleta::ESCURA, ThemePreference::System),
            Self::Claro => (Paleta::CLARA, Paleta::ESCURA, ThemePreference::Light),
            Self::Escuro => (Paleta::CLARA, Paleta::ESCURA, ThemePreference::Dark),
            Self::Ps5 => (Paleta::CLARA, Paleta::PS5, ThemePreference::Dark),
            Self::Xbox => (Paleta::CLARA, Paleta::XBOX, ThemePreference::Dark),
        }
    }

    /// Paleta que o tema mostra; no "Seguir o sistema", a do modo dado.
    pub const fn paleta(self, escuro: bool) -> Paleta {
        let (clara, escura, preferencia) = self.montagem();
        match preferencia {
            ThemePreference::Light => clara,
            ThemePreference::Dark => escura,
            ThemePreference::System => {
                if escuro {
                    escura
                } else {
                    clara
                }
            }
        }
    }
}

fn id_da_paleta(escura: bool) -> Id {
    Id::unique(("dsr-paleta", escura))
}

/// Aplica o tema: monta os estilos claro e escuro e escolhe o modo.
pub fn aplicar(ctx: &egui::Context, tema: Tema) {
    let (clara, escura, preferencia) = tema.montagem();
    for (modo, paleta) in [(Theme::Light, clara), (Theme::Dark, escura)] {
        let mut estilo = modo.default_style();
        estilizar(&mut estilo, &paleta);
        ctx.set_style_of(modo, estilo);
    }
    ctx.data_mut(|dados| {
        dados.insert_temp(id_da_paleta(false), clara);
        dados.insert_temp(id_da_paleta(true), escura);
    });
    ctx.set_theme(preferencia);
}

/// Paleta em uso.
pub fn paleta(ui: &egui::Ui) -> Paleta {
    let escura = ui.visuals().dark_mode;
    ui.ctx()
        .data(|dados| dados.get_temp::<Paleta>(id_da_paleta(escura)))
        .unwrap_or(if escura {
            Paleta::ESCURA
        } else {
            Paleta::CLARA
        })
}

/// Cor de destaque em uso.
pub fn destaque(ui: &egui::Ui) -> Color32 {
    ui.visuals().selection.bg_fill
}

fn estilizar(estilo: &mut Style, p: &Paleta) {
    estilo.spacing.item_spacing = vec2(10.0, 10.0);
    estilo.spacing.button_padding = vec2(16.0, 8.0);
    estilo.spacing.interact_size.y = 32.0;
    estilo.spacing.slider_width = 220.0;
    estilo.spacing.slider_rail_height = 6.0;
    estilo.spacing.window_margin = Margin::same(16);
    // Rótulos não se selecionam com o mouse, como num aplicativo de jogo.
    estilo.interaction.selectable_labels = false;

    estilo.text_styles = [
        (TextStyle::Small, FontId::proportional(12.5)),
        (TextStyle::Body, FontId::proportional(15.0)),
        (TextStyle::Button, FontId::proportional(15.0)),
        (TextStyle::Heading, FontId::proportional(30.0)),
        (TextStyle::Monospace, FontId::monospace(14.0)),
    ]
    .into();

    let v = &mut estilo.visuals;
    v.dark_mode = p.escura;
    v.panel_fill = p.fundo_base;
    v.window_fill = p.cartao;
    v.window_stroke = Stroke::new(1.0, p.borda);
    v.window_corner_radius = CornerRadius::same(RAIO_DO_CARTAO);
    v.menu_corner_radius = CornerRadius::same(RAIO);
    v.extreme_bg_color = p.tecla.lerp_to_gamma(p.fundo_base, 0.35);
    v.faint_bg_color = p.cartao.lerp_to_gamma(p.texto, 0.03);
    v.weak_text_color = Some(p.texto_fraco);
    v.hyperlink_color = p.destaque;
    v.selection.bg_fill = p.destaque;
    v.selection.stroke = Stroke::new(1.5, p.sobre_destaque);
    v.slider_trailing_fill = true;

    let suave = p.tecla.lerp_to_gamma(p.destaque, 0.18);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.cartao;
    w.noninteractive.weak_bg_fill = p.cartao;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.borda);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.texto);
    w.inactive.bg_fill = p.tecla;
    w.inactive.weak_bg_fill = p.tecla;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, p.texto);
    w.hovered.bg_fill = suave;
    w.hovered.weak_bg_fill = suave;
    w.hovered.bg_stroke = Stroke::new(1.0, p.destaque);
    w.hovered.fg_stroke = Stroke::new(1.5, p.texto);
    // O egui tira a cor do texto em negrito daqui; por isso o texto do estado
    // "apertado" é o texto normal, e o fundo é um destaque mais brando, para
    // continuar legível nos temas claros.
    let apertado = p.tecla.lerp_to_gamma(p.destaque, 0.4);
    w.active.bg_fill = apertado;
    w.active.weak_bg_fill = apertado;
    w.active.bg_stroke = Stroke::new(1.0, p.destaque);
    w.active.fg_stroke = Stroke::new(1.5, p.texto);
    w.open.bg_fill = suave;
    w.open.weak_bg_fill = suave;
    w.open.bg_stroke = Stroke::new(1.0, p.destaque);
    w.open.fg_stroke = Stroke::new(1.0, p.texto);
    for widget in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        widget.corner_radius = CornerRadius::same(RAIO);
        widget.expansion = 0.0;
    }
}

/// Fundo da janela: degradê vertical com dois brilhos suaves.
pub fn pintar_fundo(pintor: &Painter, rect: Rect, p: &Paleta) {
    let mut malha = Mesh::default();
    malha.colored_vertex(rect.left_top(), p.fundo_topo);
    malha.colored_vertex(rect.right_top(), p.fundo_topo);
    malha.colored_vertex(rect.left_bottom(), p.fundo_base);
    malha.colored_vertex(rect.right_bottom(), p.fundo_base);
    malha.add_triangle(0, 1, 2);
    malha.add_triangle(1, 3, 2);
    pintor.add(malha);
    let intensidade = if p.escura { 0.16 } else { 0.07 };
    let raio = rect.width().max(rect.height()) * 0.55;
    brilho(
        pintor,
        rect.right_top() + vec2(-rect.width() * 0.15, rect.height() * 0.05),
        raio,
        p.destaque,
        intensidade,
    );
    brilho(
        pintor,
        rect.left_bottom() + vec2(rect.width() * 0.3, 0.0),
        raio * 0.8,
        p.destaque_2,
        intensidade * 0.7,
    );
}

/// Brilho radial: forte no centro, sumindo até a borda.
pub fn brilho(pintor: &Painter, centro: Pos2, raio: f32, cor: Color32, intensidade: f32) {
    const PASSOS: u32 = 48;
    if raio <= 0.0 || intensidade <= 0.0 {
        return;
    }
    let mut malha = Mesh::default();
    malha.colored_vertex(centro, cor.gamma_multiply(intensidade.min(1.0)));
    for passo in 0..PASSOS {
        let angulo = TAU * passo as f32 / PASSOS as f32;
        let ponto = centro + Vec2::angled(angulo) * raio;
        malha.colored_vertex(ponto, Color32::TRANSPARENT);
    }
    for passo in 0..PASSOS {
        malha.add_triangle(0, passo + 1, (passo + 1) % PASSOS + 1);
    }
    pintor.add(malha);
}
