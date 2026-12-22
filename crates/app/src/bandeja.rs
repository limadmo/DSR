//! Ícone na bandeja do sistema: área de notificação no Windows, barra de
//! menus no macOS e StatusNotifierItem (por D-Bus) no Linux.
//!
//! O ícone é do residente ([`crate::residente`]), que começa só com ele. Um
//! clique abre a janela; fechar a janela encerra só o processo da interface,
//! e o serviço do controle segue rodando. "Sair", no menu do ícone, é o que
//! encerra de vez.
//!
//! O ícone é desenhado por código, com o contorno do controle visto de cima:
//! casca clara, miolo escuro e touchpad azul quando há controle conectado, e
//! tudo cinza quando não há.

use std::sync::Arc;

use eframe::egui::{self, Pos2};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::dualsense;
use crate::idioma::{com, t};

/// O que pediram ao aplicativo, pela bandeja ou por outra cópia dele.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pedido {
    /// Mostrar a janela.
    Abrir,
    /// Encerrar o aplicativo.
    Sair,
}

impl Pedido {
    /// Palavra que vai pela conexão entre cópias do aplicativo.
    pub const fn palavra(self) -> &'static str {
        match self {
            Self::Abrir => "abrir",
            Self::Sair => "sair",
        }
    }

    /// O pedido de uma palavra recebida, se for conhecida.
    pub fn da_palavra(palavra: &str) -> Option<Self> {
        [Self::Abrir, Self::Sair]
            .into_iter()
            .find(|p| p.palavra() == palavra)
    }
}

/// Lado do ícone da bandeja, em pixels.
const LADO_NA_BANDEJA: u32 = 32;
/// Lado do ícone da janela, em pixels.
pub const LADO_NA_JANELA: u32 = 64;

/// O ícone na bandeja, com o menu.
pub struct Bandeja {
    icone: TrayIcon,
    /// Os itens do menu, "abrir" e "sair": ficam vivos enquanto o ícone
    /// existir.
    itens: [MenuItem; 2],
    /// Como o ícone está desenhado agora.
    conectado: Option<bool>,
    /// Dica que aparece com o ponteiro sobre o ícone.
    dica: String,
}

impl Bandeja {
    /// Põe os itens do menu no idioma em uso agora.
    pub fn traduzir(&self) {
        let t = t();
        let [abrir, sair] = &self.itens;
        abrir.set_text(t.abrir_o_dsr);
        sair.set_text(t.sair);
    }

    /// Põe o ícone na bandeja. Cada clique e cada item do menu vira um
    /// [`Pedido`], que vai para `entregar`. Quem chama precisa estar com o
    /// laço de eventos do sistema rodando nesta thread.
    ///
    /// # Errors
    ///
    /// O sistema não aceitou o ícone, por exemplo num ambiente gráfico sem
    /// bandeja.
    pub fn nova(entregar: impl Fn(Pedido) + Clone + Send + Sync + 'static) -> Result<Self, String> {
        let t = t();
        let abrir = MenuItem::new(t.abrir_o_dsr, true, None);
        let sair = MenuItem::new(t.sair, true, None);
        let menu = Menu::new();
        menu.append_items(&[&abrir, &PredefinedMenuItem::separator(), &sair])
            .map_err(|e| com(t.erro_menu, &[&e]))?;

        let (id_abrir, id_sair) = (abrir.id().clone(), sair.id().clone());
        let entregar_do_menu = entregar.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |evento: MenuEvent| {
            if evento.id == id_abrir {
                entregar_do_menu(Pedido::Abrir);
            } else if evento.id == id_sair {
                entregar_do_menu(Pedido::Sair);
            }
        })));
        TrayIconEvent::set_event_handler(Some(move |evento: TrayIconEvent| {
            let clique = matches!(
                evento,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if clique {
                entregar(Pedido::Abrir);
            }
        }));

        let icone = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            // O botão esquerdo abre a janela; o menu fica no direito.
            .with_menu_on_left_click(false)
            .with_tooltip("DSR")
            .with_icon(icone(false)?)
            .build()
            .map_err(|e| com(t.erro_icone, &[&e]))?;
        Ok(Self {
            icone,
            itens: [abrir, sair],
            conectado: Some(false),
            dica: "DSR".to_owned(),
        })
    }

    /// Mostra no ícone se há controle e, na dica, os detalhes. Só fala com o
    /// sistema quando algo muda.
    pub fn mostrar(&mut self, conectado: bool, dica: &str) {
        if self.conectado != Some(conectado) {
            // Se o sistema recusar o desenho novo, fica o anterior.
            if let Ok(desenho) = icone(conectado) {
                let _ = self.icone.set_icon(Some(desenho));
            }
            self.conectado = Some(conectado);
        }
        if self.dica != dica {
            let _ = self.icone.set_tooltip(Some(dica));
            dica.clone_into(&mut self.dica);
        }
    }
}

/// O ícone da bandeja já no formato do sistema.
fn icone(conectado: bool) -> Result<Icon, String> {
    let rgba = desenhar(conectado, LADO_NA_BANDEJA);
    Icon::from_rgba(rgba, LADO_NA_BANDEJA, LADO_NA_BANDEJA)
        .map_err(|e| com(t().erro_desenho_do_icone, &[&e]))
}

/// O ícone da janela, com o controle conectado.
pub fn icone_da_janela() -> egui::IconData {
    egui::IconData {
        rgba: desenhar(true, LADO_NA_JANELA),
        width: LADO_NA_JANELA,
        height: LADO_NA_JANELA,
    }
}

/// Amostras por lado de cada pixel, para as bordas saírem lisas.
const AMOSTRAS: u32 = 4;

/// Desenha o controle visto de cima num quadrado de `lado` pixels, em RGBA
/// sem alfa pré-multiplicado.
pub fn desenhar(conectado: bool, lado: u32) -> Vec<u8> {
    let formas = dualsense::formas_de_cima();
    let (minimo, maximo) = extremos(formas.contorno);
    let lado_f = lado as f32;
    let margem = (lado_f * 0.03).max(0.5);
    let escala = (lado_f - 2.0 * margem) / (maximo.x - minimo.x).max(maximo.y - minimo.y);
    // Centraliza o desenho no quadrado.
    let sobra_x = (lado_f - (maximo.x - minimo.x) * escala) / 2.0;
    let sobra_y = (lado_f - (maximo.y - minimo.y) * escala) / 2.0;
    let na_grade = |x: f32, y: f32| {
        Pos2::new(
            (x - sobra_x) / escala + minimo.x,
            (y - sobra_y) / escala + minimo.y,
        )
    };
    // Largura do traço de fora: um pixel do ícone, na escala da grade.
    let traco = 1.0 / escala;

    let [casca, miolo, touchpad] = cores(conectado);
    let contorno_escuro = [0.11, 0.12, 0.15];
    let mut rgba = Vec::with_capacity((lado * lado * 4) as usize);
    for py in 0..lado {
        for px in 0..lado {
            let mut soma = [0.0_f32; 3];
            let mut cobertas = 0u32;
            for sy in 0..AMOSTRAS {
                for sx in 0..AMOSTRAS {
                    let x = px as f32 + (sx as f32 + 0.5) / AMOSTRAS as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / AMOSTRAS as f32;
                    let p = na_grade(x, y);
                    if !dentro(formas.contorno, p) {
                        continue;
                    }
                    cobertas += 1;
                    let borda = [(traco, 0.0), (-traco, 0.0), (0.0, traco), (0.0, -traco)]
                        .into_iter()
                        .any(|(dx, dy)| !dentro(formas.contorno, Pos2::new(p.x + dx, p.y + dy)));
                    let cor = if borda {
                        contorno_escuro
                    } else if dentro(formas.touchpad, p) {
                        touchpad
                    } else if dentro(formas.miolo, p) {
                        miolo
                    } else {
                        casca
                    };
                    for (s, c) in soma.iter_mut().zip(cor) {
                        *s += c;
                    }
                }
            }
            if cobertas == 0 {
                rgba.extend([0, 0, 0, 0]);
                continue;
            }
            let total = (AMOSTRAS * AMOSTRAS) as f32;
            let canal = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba.extend(soma.map(|s| canal(s / cobertas as f32)));
            rgba.push(canal(cobertas as f32 / total));
        }
    }
    rgba
}

/// Casca, miolo e touchpad, em 0 a 1.
fn cores(conectado: bool) -> [[f32; 3]; 3] {
    if conectado {
        [[0.95, 0.96, 0.98], [0.13, 0.14, 0.17], [0.27, 0.53, 1.0]]
    } else {
        [[0.62, 0.64, 0.68], [0.3, 0.31, 0.34], [0.5, 0.52, 0.56]]
    }
}

/// Canto de cima à esquerda e canto de baixo à direita de um polígono.
fn extremos(pontos: &[Pos2]) -> (Pos2, Pos2) {
    pontos.iter().fold(
        (Pos2::new(f32::MAX, f32::MAX), Pos2::new(f32::MIN, f32::MIN)),
        |(a, b), p| (a.min(*p), b.max(*p)),
    )
}

/// O ponto está dentro do polígono fechado (regra par-ímpar)?
fn dentro(pontos: &[Pos2], p: Pos2) -> bool {
    let mut dentro = false;
    let mut j = pontos.len().wrapping_sub(1);
    for (i, a) in pontos.iter().enumerate() {
        let Some(b) = pontos.get(j) else {
            break;
        };
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            dentro = !dentro;
        }
        j = i;
    }
    dentro
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_palavra_de_cada_pedido_volta_ao_pedido() {
        for pedido in [Pedido::Abrir, Pedido::Sair] {
            assert_eq!(Pedido::da_palavra(pedido.palavra()), Some(pedido));
        }
        assert_eq!(Pedido::da_palavra("apagar"), None);
    }

    #[test]
    fn o_icone_tem_o_controle_no_meio_e_os_cantos_vazios() {
        for conectado in [true, false] {
            let lado = LADO_NA_BANDEJA as usize;
            let rgba = desenhar(conectado, LADO_NA_BANDEJA);
            assert_eq!(rgba.len(), lado * lado * 4);
            let alfa = |x: usize, y: usize| rgba[(y * lado + x) * 4 + 3];
            assert_eq!(alfa(0, 0), 0);
            assert_eq!(alfa(lado - 1, lado - 1), 0);
            // O centro, no touchpad, é opaco.
            assert_eq!(alfa(lado / 2, lado / 3), 255);
        }
    }

    #[test]
    fn so_o_controle_conectado_tem_o_touchpad_azul() {
        let lado = LADO_NA_BANDEJA as usize;
        let azul = |rgba: &[u8]| {
            let i = (lado / 3 * lado + lado / 2) * 4;
            i32::from(rgba[i + 2]) - i32::from(rgba[i])
        };
        assert!(azul(&desenhar(true, LADO_NA_BANDEJA)) > 100);
        assert!(azul(&desenhar(false, LADO_NA_BANDEJA)) < 20);
    }

    #[test]
    fn o_quadrado_esta_dentro_e_o_ponto_de_fora_nao() {
        let quadrado = [
            Pos2::new(0.0, 0.0),
            Pos2::new(2.0, 0.0),
            Pos2::new(2.0, 2.0),
            Pos2::new(0.0, 2.0),
        ];
        assert!(dentro(&quadrado, Pos2::new(1.0, 1.0)));
        assert!(!dentro(&quadrado, Pos2::new(3.0, 1.0)));
    }
}
