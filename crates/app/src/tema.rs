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
    /// Acabamento de edição especial do controle desenhado. Sem ele, valem o
    /// corpo e o miolo.
    pub pele: Option<Pele>,
}

/// Acabamento de edição especial do controle desenhado.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pele {
    /// Cores do miolo, de cima para baixo: a altura, na grade do desenho do
    /// controle, e a cor. Entre uma e outra, degradê.
    pub miolo: [(f32, Color32); 5],
    /// Analógicos e botão PS.
    pub analogico: Color32,
    /// Ombros e gatilhos.
    pub ombro: Color32,
    /// Direcional e botões de ação.
    pub tecla: Color32,
    /// Símbolos dos botões e setas do direcional, parados.
    pub simbolo: Color32,
    /// Folhas de palmeira em relevo.
    pub folhas: bool,
    /// Controle de duas cores. Sem ele, a casca é toda da cor do corpo.
    pub lados: Option<Lados>,
}

/// Casca de duas cores: a metade direita é a cor do corpo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lados {
    /// Metade esquerda da casca.
    pub esquerdo: Color32,
    /// Touchpad e costas do controle.
    pub centro: Color32,
}

impl Pele {
    /// Cor do miolo na altura `y` da grade do desenho.
    pub fn miolo_em(&self, y: f32) -> Color32 {
        let mut antes = self.miolo[0];
        for depois in self.miolo {
            if y <= depois.0 {
                let vao = (depois.0 - antes.0).max(f32::EPSILON);
                return antes
                    .1
                    .lerp_to_gamma(depois.1, ((y - antes.0) / vao).clamp(0.0, 1.0));
            }
            antes = depois;
        }
        antes.1
    }
}

/// Cores da barra da esquerda.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Barra {
    /// Fundo da barra.
    pub fundo: Color32,
    /// Texto do item aberto.
    pub texto: Color32,
    /// Texto dos outros itens e dos nomes dos grupos.
    pub texto_fraco: Color32,
    /// Marca do item aberto, nome do aplicativo e anel do foco.
    pub marca: Color32,
    /// Cor que tinge o fundo do item aberto.
    pub realce: Color32,
}

impl Paleta {
    /// Verde, âmbar ou vermelho de um aviso escrito. Em tema claro a cor
    /// escurece, senão o texto some no branco.
    pub fn em_texto(&self, cor: Color32) -> Color32 {
        if self.escura {
            cor
        } else {
            cor.lerp_to_gamma(Color32::BLACK, 0.48)
        }
    }

    /// O destaque como cor de letra. Nos temas claros, um destaque claro
    /// escurece para se ler no cartão branco.
    pub fn destaque_em_texto(&self) -> Color32 {
        if !self.escura && crate::dualsense::luminancia(self.destaque) > 0.4 {
            self.destaque.lerp_to_gamma(Color32::BLACK, 0.25)
        } else {
            self.destaque
        }
    }

    /// Cores da barra da esquerda. Num tema claro ela pode ser escura: aí o
    /// texto dela é claro.
    pub fn barra(&self) -> Barra {
        let escura = crate::dualsense::luminancia(self.lateral) < 0.5;
        let (texto, texto_fraco) = if escura && !self.escura {
            (
                Color32::from_rgb(0xFF, 0xFF, 0xFF),
                Color32::from_rgb(0xD2, 0xD3, 0xD6),
            )
        } else {
            (self.texto, self.texto_fraco)
        };
        // A translúcida deixa passar o fundo do sistema; a escura num tema
        // claro ficaria lavada.
        let opacidade = match (self.escura, escura) {
            (true, _) => 0.82,
            (false, false) => 0.9,
            (false, true) => 1.0,
        };
        Barra {
            fundo: self.lateral.gamma_multiply(opacidade),
            texto,
            texto_fraco,
            marca: self.destaque,
            realce: self.destaque,
        }
    }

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
        pele: None,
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
        pele: None,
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
        pele: None,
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
        pele: None,
    };

    /// Inspirada no GTA 6, à noite: o índigo, o rosa e o pôr do sol do site do
    /// jogo, com o controle como o DualSense preto da edição do jogo.
    pub const GTA6: Self = Self {
        escura: true,
        fundo_topo: Color32::from_rgb(0x4B, 0x2F, 0x54),
        fundo_base: Color32::from_rgb(0x0C, 0x0D, 0x1B),
        lateral: Color32::from_rgb(0x11, 0x12, 0x22),
        cartao: Color32::from_rgb(0x1F, 0x1F, 0x38),
        borda: Color32::from_rgb(0x38, 0x36, 0x5D),
        texto: Color32::from_rgb(0xFF, 0xF6, 0xF2),
        texto_fraco: Color32::from_rgb(0xB5, 0xA9, 0xE0),
        destaque: Color32::from_rgb(0xF9, 0x76, 0xB0),
        destaque_2: Color32::from_rgb(0xFF, 0x9A, 0x62),
        sobre_destaque: Color32::from_rgb(0x25, 0x12, 0x29),
        corpo: Color32::from_rgb(0x29, 0x30, 0x2F),
        miolo: Color32::from_rgb(0x1D, 0x26, 0x4D),
        tecla: Color32::from_rgb(0x2F, 0x2E, 0x52),
        pele: Some(Pele {
            miolo: [
                (185.0, Color32::from_rgb(0x2A, 0x8F, 0xD8)),
                (232.0, Color32::from_rgb(0x20, 0x30, 0x7E)),
                (280.0, Color32::from_rgb(0x4D, 0x3A, 0x86)),
                (330.0, Color32::from_rgb(0x64, 0x3F, 0x82)),
                (445.0, Color32::from_rgb(0x5C, 0x35, 0x60)),
            ],
            analogico: Color32::from_rgb(0x2B, 0x2F, 0x37),
            ombro: Color32::from_rgb(0x35, 0x39, 0x3B),
            tecla: Color32::from_rgb(0x1C, 0x20, 0x22),
            simbolo: Color32::from_rgb(0xE5, 0x8C, 0xCB),
            folhas: true,
            lados: None,
        }),
    };

    /// Inspirada no GTA 6, ao amanhecer: céu em tons pastel, areia branca e o
    /// controle como o DualSense branco da edição do jogo.
    pub const GTA6_CLARO: Self = Self {
        escura: false,
        fundo_topo: Color32::from_rgb(0xFF, 0xD9, 0xE6),
        fundo_base: Color32::from_rgb(0xFF, 0xEF, 0xDD),
        lateral: Color32::from_rgb(0xFF, 0xF9, 0xF8),
        cartao: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        borda: Color32::from_rgb(0xF1, 0xD5, 0xE1),
        texto: Color32::from_rgb(0x2A, 0x1B, 0x3D),
        texto_fraco: Color32::from_rgb(0x6A, 0x5A, 0x85),
        destaque: Color32::from_rgb(0xCF, 0x2A, 0x78),
        destaque_2: Color32::from_rgb(0xFF, 0x9A, 0x62),
        sobre_destaque: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        corpo: Color32::from_rgb(0xEE, 0xF0, 0xF5),
        miolo: Color32::from_rgb(0x24, 0x42, 0x9A),
        tecla: Color32::from_rgb(0xF8, 0xE6, 0xEE),
        pele: Some(Pele {
            miolo: [
                (185.0, Color32::from_rgb(0x2A, 0x8F, 0xD8)),
                (232.0, Color32::from_rgb(0x24, 0x42, 0x9A)),
                (280.0, Color32::from_rgb(0x4F, 0x3F, 0x92)),
                (330.0, Color32::from_rgb(0x6A, 0x45, 0x89)),
                (445.0, Color32::from_rgb(0x61, 0x3C, 0x68)),
            ],
            analogico: Color32::from_rgb(0xE6, 0xEA, 0xF3),
            ombro: Color32::from_rgb(0xE1, 0xE6, 0xF0),
            tecla: Color32::from_rgb(0xDD, 0xE2, 0xEC),
            simbolo: Color32::from_rgb(0xC4, 0x3C, 0x92),
            folhas: true,
            lados: None,
        }),
    };

    /// Inspirada nos controles do Nintendo Switch: o vermelho coral nos
    /// destaques, o azul de par, o grafite na barra da esquerda e fundo claro.
    pub const NINTENDO: Self = Self {
        escura: false,
        fundo_topo: Color32::from_rgb(0xFA, 0xFA, 0xFB),
        fundo_base: Color32::from_rgb(0xEC, 0xED, 0xF0),
        lateral: Color32::from_rgb(0x32, 0x33, 0x35),
        cartao: Color32::from_rgb(0xFF, 0xFF, 0xFF),
        borda: Color32::from_rgb(0xDD, 0xDE, 0xE2),
        texto: Color32::from_rgb(0x24, 0x25, 0x27),
        texto_fraco: Color32::from_rgb(0x59, 0x5B, 0x60),
        destaque: Color32::from_rgb(0xEB, 0x5D, 0x51),
        destaque_2: Color32::from_rgb(0x4E, 0xBA, 0xDD),
        sobre_destaque: Color32::from_rgb(0x1A, 0x1B, 0x1D),
        corpo: Color32::from_rgb(0xEB, 0x5D, 0x51),
        miolo: Color32::from_rgb(0x3A, 0x3B, 0x3D),
        tecla: Color32::from_rgb(0xE8, 0xE9, 0xEC),
        pele: Some(Pele {
            miolo: [
                (185.0, Color32::from_rgb(0x40, 0x41, 0x43)),
                (232.0, Color32::from_rgb(0x3C, 0x3D, 0x3F)),
                (280.0, Color32::from_rgb(0x38, 0x39, 0x3B)),
                (330.0, Color32::from_rgb(0x34, 0x35, 0x37)),
                (445.0, Color32::from_rgb(0x2D, 0x2E, 0x30)),
            ],
            analogico: Color32::from_rgb(0x24, 0x25, 0x27),
            ombro: Color32::from_rgb(0x2B, 0x2C, 0x2E),
            tecla: Color32::from_rgb(0x2B, 0x2C, 0x2E),
            simbolo: Color32::from_rgb(0xDC, 0xDD, 0xE0),
            folhas: false,
            lados: Some(Lados {
                esquerdo: Color32::from_rgb(0x4E, 0xBA, 0xDD),
                centro: Color32::from_rgb(0x3A, 0x3B, 0x3D),
            }),
        }),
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
    /// Inspirado no GTA 6, à noite.
    Gta6,
    /// Inspirado no GTA 6, ao amanhecer.
    Gta6Claro,
    /// Inspirado na Nintendo.
    Nintendo,
}

impl Tema {
    /// Todos, na ordem da tela.
    pub const TODOS: [Self; 8] = [
        Self::Sistema,
        Self::Claro,
        Self::Escuro,
        Self::Ps5,
        Self::Xbox,
        Self::Gta6,
        Self::Gta6Claro,
        Self::Nintendo,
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
            Self::Gta6 => t.tema_gta6,
            Self::Gta6Claro => t.tema_gta6_claro,
            Self::Nintendo => t.tema_nintendo,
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
            Self::Gta6 => t.tema_gta6_nota,
            Self::Gta6Claro => t.tema_gta6_claro_nota,
            Self::Nintendo => t.tema_nintendo_nota,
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
            Self::Gta6 => (Paleta::CLARA, Paleta::GTA6, ThemePreference::Dark),
            Self::Gta6Claro => (Paleta::GTA6_CLARO, Paleta::ESCURA, ThemePreference::Light),
            Self::Nintendo => (Paleta::NINTENDO, Paleta::ESCURA, ThemePreference::Light),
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

#[cfg(test)]
pub(crate) mod testes {
    use super::*;

    /// Contraste entre duas cores opacas, de 1 a 21, pela conta da WCAG.
    pub(crate) fn contraste(a: Color32, b: Color32) -> f32 {
        let luz = |cor: Color32| {
            let c = egui::Rgba::from(cor);
            0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b() + 0.05
        };
        luz(a).max(luz(b)) / luz(a).min(luz(b))
    }

    #[test]
    fn os_textos_se_leem_nos_temas_com_controle_proprio() {
        let mut vistos = 0;
        for tema in Tema::TODOS {
            let p = tema.paleta(false);
            if p.pele.is_none() {
                continue;
            }
            vistos += 1;
            let b = p.barra();
            let mut pares = vec![
                ("destaque", p.sobre_destaque, p.destaque),
                ("item da barra", b.texto, p.lateral),
                ("grupo da barra", b.texto_fraco, p.lateral),
                ("destaque escrito", p.destaque_em_texto(), p.cartao),
            ];
            for fundo in [p.fundo_topo, p.fundo_base, p.cartao, p.tecla] {
                pares.push(("texto", p.texto, fundo));
                pares.push(("texto fraco", p.texto_fraco, fundo));
            }
            for sinal in [VERDE, AMBAR] {
                pares.push(("aviso", p.em_texto(sinal), p.cartao));
            }
            // A marca é ícone e letra grande: o mínimo é menor.
            let c = contraste(b.marca, p.lateral);
            assert!(c >= 3.0, "{tema:?}, marca da barra: {c}");
            for (nome, letra, fundo) in pares {
                let c = contraste(letra, fundo);
                assert!(c >= 4.5, "{tema:?}, {nome}: {c}");
            }
        }
        assert_eq!(vistos, 3);
    }

    #[test]
    fn os_avisos_se_leem_nos_cartoes_de_todos_os_temas() {
        for tema in Tema::TODOS {
            for escuro in [false, true] {
                let p = tema.paleta(escuro);
                let c = contraste(p.em_texto(AMBAR), p.cartao);
                assert!(c >= 4.5, "{tema:?}: {c}");
            }
        }
    }
}
