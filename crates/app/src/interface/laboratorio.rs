//! O laboratório: o teclado na tela (issue 56).
//!
//! É uma ideia em teste, e a tela diz isso. O teclado escreve aqui dentro: o
//! texto só sai quando a pessoa manda copiar, e daí ela cola onde quiser.

use eframe::egui::{self, RichText, Ui, vec2};

use super::{Aplicativo, Pagina};
use crate::desenho::{self, cartao, nota};
use crate::tema;

/// Maior tamanho do texto do teclado da tela, em letras.
const MAIOR_TEXTO: usize = 500;
/// Altura de uma tecla das grades.
const ALTURA_DA_TECLA: f32 = 46.0;

/// As teclas do teclado da tela, por linha.
const LINHAS_DO_TECLADO: [&str; 4] = ["1234567890", "QWERTYUIOP", "ASDFGHJKLÇ", "ZXCVBNM,.-"];
/// Uma linha de teclas do mesmo tamanho. Devolve a tecla escolhida.
fn linha_de_teclas(ui: &mut Ui, teclas: &str, colunas: usize) -> Option<char> {
    let mut escolhida = None;
    ui.columns(colunas, |celulas| {
        for (celula, tecla) in celulas.iter_mut().zip(teclas.chars()) {
            let botao = egui::Button::new(RichText::new(tecla.to_string()).size(18.0));
            if celula
                .add_sized(vec2(celula.available_width(), ALTURA_DA_TECLA), botao)
                .clicked()
            {
                escolhida = Some(tecla);
            }
        }
    });
    escolhida
}

/// O visor do teclado: o que foi escrito, em letras grandes.
fn visor(ui: &mut Ui, texto: &str, vazio: &str) {
    let p = tema::paleta(ui);
    egui::Frame::new()
        .fill(p.tecla.gamma_multiply(0.6))
        .stroke(egui::Stroke::new(1.0, p.borda))
        .corner_radius(12)
        .inner_margin(14)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if texto.is_empty() {
                ui.label(RichText::new(vazio).size(20.0).color(p.texto_fraco));
            } else {
                ui.label(RichText::new(texto).size(22.0).strong().color(p.texto));
            }
        });
}

impl Aplicativo {
    /// As ideias em teste, e o que ainda está só no papel.
    pub(super) fn pagina_laboratorio(&mut self, ui: &mut Ui) {
        desenho::cabecalho(
            ui,
            "Laboratório",
            "Ideias em teste para a sala. Podem mudar ou sair.",
        );
        let abrir = desenho::botao_grande(
            ui,
            Some(Pagina::Teclado.icone()),
            "Teclado na TV",
            "Escrever com o controle e copiar o texto",
            false,
            84.0,
        )
        .clicked();
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        cartao(ui, "Ainda no papel", |ui| {
            for linha in [
                "Menu rápido por cima do jogo. Hoje as teclas do controle só valem com a \
                 janela do DSR na frente; para valer sobre o jogo é preciso reservar uma \
                 combinação, e isso ainda não foi validado contra os jogos.",
                "Botão PS para chamar o DSR de qualquer lugar.",
                "Perfis por jogo e volta automática do mouse ao sair do jogo.",
                "Microfone do controle no Windows.",
            ] {
                ui.label(format!("•  {linha}"));
            }
        });
        if abrir {
            self.ir_para(ui.ctx(), Pagina::Teclado);
        }
    }

    /// O teclado da tela: escreve aqui e copia para colar onde quiser.
    pub(super) fn pagina_teclado(&mut self, ui: &mut Ui) {
        desenho::cabecalho(
            ui,
            "Teclado na TV",
            "Escreva com o direcional e a tecla xis. O texto fica aqui até você copiar.",
        );
        visor(ui, &self.texto, "Escreva com as teclas abaixo");
        ui.add_space(4.0);
        let mut tecla = None;
        for linha in LINHAS_DO_TECLADO {
            if let Some(escolhida) = linha_de_teclas(ui, linha, 10) {
                tecla = Some(escolhida);
            }
        }
        if let Some(tecla) = tecla
            && self.texto.chars().count() < MAIOR_TEXTO
        {
            if self.maiusculas {
                self.texto.push(tecla);
            } else {
                self.texto.extend(tecla.to_lowercase());
            }
        }
        ui.add_space(4.0);
        let mut copiar = false;
        ui.columns(5, |celulas| {
            let mut botao = |indice: usize, rotulo: &str| {
                celulas.get_mut(indice).is_some_and(|celula| {
                    celula
                        .add_sized(
                            vec2(celula.available_width(), ALTURA_DA_TECLA),
                            egui::Button::new(rotulo),
                        )
                        .clicked()
                })
            };
            if botao(
                0,
                if self.maiusculas {
                    "Minúsculas"
                } else {
                    "Maiúsculas"
                },
            ) {
                self.maiusculas = !self.maiusculas;
            }
            if botao(1, "Espaço") && self.texto.chars().count() < MAIOR_TEXTO {
                self.texto.push(' ');
            }
            if botao(2, "Apagar") {
                self.texto.pop();
            }
            if botao(3, "Limpar") {
                self.texto.clear();
            }
            copiar = botao(4, "Copiar");
        });
        if copiar {
            if self.texto.is_empty() {
                self.avisar(ui.ctx(), "Nada escrito ainda");
            } else {
                ui.ctx().copy_text(self.texto.clone());
                self.avisar(ui.ctx(), "Texto copiado");
            }
        }
        ui.add_space(6.0);
        nota(
            ui,
            "Depois de copiar, cole onde quiser: com o touchpad como mouse, um toque com dois \
             dedos abre o menu do botão direito. Nada é enviado a lugar nenhum.",
        );
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cada_linha_do_teclado_tem_dez_teclas() {
        for linha in LINHAS_DO_TECLADO {
            assert_eq!(linha.chars().count(), 10);
        }
    }
}
