//! O laboratório: o teclado na tela e o telefone (issue 56).
//!
//! São ideias em teste, e a tela diz isso. Nenhuma promete mais do que faz:
//!
//! - O teclado escreve aqui dentro. O texto só sai quando a pessoa manda
//!   copiar, e daí ela cola onde quiser.
//! - O telefone não disca. Ele abre a conversa do WhatsApp com o número, e só
//!   depois de a pessoa conferir o número e confirmar. A ligação começa lá.
//!   Na demonstração nada é aberto.

use eframe::egui::{self, RichText, Ui, vec2};

use super::{Aplicativo, Pagina};
use crate::desenho::{self, cartao, nota};
use crate::tema;

/// Maior tamanho do texto do teclado da tela, em letras.
const MAIOR_TEXTO: usize = 500;
/// Menor e maior número de telefone com o código do país, em algarismos
/// (recomendação E.164: até 15).
const MENOR_NUMERO: usize = 8;
const MAIOR_NUMERO: usize = 15;
/// Altura de uma tecla das grades.
const ALTURA_DA_TECLA: f32 = 46.0;

/// As teclas do teclado da tela, por linha.
const LINHAS_DO_TECLADO: [&str; 4] = ["1234567890", "QWERTYUIOP", "ASDFGHJKLÇ", "ZXCVBNM,.-"];
/// As teclas do telefone, por linha.
const LINHAS_DO_TELEFONE: [&str; 4] = ["123", "456", "789", "+0"];

/// O número que a pessoa está digitando, e em que passo ela está.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Telefone {
    /// O que foi digitado: algarismos, com um "+" opcional na frente.
    pub numero: String,
    /// A pessoa já pediu para conferir: a tela mostra o número e espera a
    /// confirmação.
    pub conferindo: bool,
}

impl Telefone {
    /// Junta uma tecla ao número. O "+" só vale na frente, e o número não
    /// passa do tamanho de um telefone.
    fn digitar(&mut self, tecla: char) {
        match tecla {
            '+' if self.numero.is_empty() => self.numero.push('+'),
            '0'..='9' if self.algarismos().len() < MAIOR_NUMERO => self.numero.push(tecla),
            _ => {}
        }
    }

    /// Só os algarismos do número.
    fn algarismos(&self) -> String {
        self.numero.chars().filter(char::is_ascii_digit).collect()
    }

    /// O número tem tamanho de telefone com código do país?
    fn completo(&self) -> bool {
        (MENOR_NUMERO..=MAIOR_NUMERO).contains(&self.algarismos().len())
    }

    /// O endereço que abre a conversa com o número no WhatsApp, se o número
    /// está completo.
    fn endereco(&self) -> Option<String> {
        self.completo()
            .then(|| format!("https://wa.me/{}", self.algarismos()))
    }

    /// O número como a pessoa confere: sempre com o "+" na frente.
    fn para_conferir(&self) -> String {
        format!("+{}", self.algarismos())
    }
}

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

/// O visor do teclado e do telefone: o que foi escrito, em letras grandes.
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
        let mut destino = None;
        desenho::colunas_ou_empilhadas(ui, 2, 260.0, |coluna, indice| {
            let (pagina, titulo, detalhe) = if indice == 0 {
                (
                    Pagina::Teclado,
                    "Teclado na TV",
                    "Escrever com o controle e copiar o texto",
                )
            } else {
                (
                    Pagina::Telefone,
                    "Telefone",
                    "Abrir uma conversa no WhatsApp pelo número",
                )
            };
            if desenho::botao_grande(coluna, Some(pagina.icone()), titulo, detalhe, false, 84.0)
                .clicked()
            {
                destino = Some(pagina);
            }
        });
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        cartao(ui, "Ainda no papel", |ui| {
            for linha in [
                "Menu rápido por cima do jogo. Hoje as teclas do controle só valem com a \
                 janela do DSR na frente; para valer sobre o jogo é preciso reservar uma \
                 combinação, e isso ainda não foi validado contra os jogos.",
                "Botão PS para chamar o DSR de qualquer lugar.",
                "Perfis por jogo e volta automática do mouse ao sair do jogo.",
                "Microfone do controle no Windows e ligação começada daqui.",
            ] {
                ui.label(format!("•  {linha}"));
            }
        });
        if let Some(pagina) = destino {
            self.ir_para(ui.ctx(), pagina);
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

    /// O telefone: digitar o número, conferir e só então abrir a conversa.
    pub(super) fn pagina_telefone(&mut self, ui: &mut Ui) {
        if self.telefone.conferindo {
            self.conferir_o_telefone(ui);
            return;
        }
        desenho::cabecalho(
            ui,
            "Telefone",
            "Digite o número com o código do país. Você confere antes de abrir.",
        );
        visor(ui, &self.telefone.numero, "+55 e o número");
        ui.add_space(4.0);
        let mut tecla = None;
        ui.scope(|ui| {
            ui.set_max_width(ui.available_width().min(420.0));
            for linha in LINHAS_DO_TELEFONE {
                if let Some(escolhida) = linha_de_teclas(ui, linha, 3) {
                    tecla = Some(escolhida);
                }
            }
        });
        if let Some(tecla) = tecla {
            self.telefone.digitar(tecla);
        }
        ui.add_space(4.0);
        let mut conferir = false;
        desenho::colunas_ou_empilhadas(ui, 2, 220.0, |coluna, indice| {
            if indice == 0 {
                if desenho::botao_grande(coluna, None, "Apagar", "", false, 56.0).clicked() {
                    self.telefone.numero.pop();
                }
            } else if desenho::botao_grande(coluna, None, "Conferir o número", "", true, 56.0)
                .clicked()
            {
                conferir = true;
            }
        });
        if conferir {
            if self.telefone.completo() {
                self.telefone.conferindo = true;
                self.trocar(ui.ctx(), Pagina::Telefone, super::Foco::Primeiro);
            } else {
                self.avisar(ui.ctx(), "Número incompleto: falta o código do país?");
            }
        }
        ui.add_space(6.0);
        nota(
            ui,
            "Em teste. O DSR não disca e não lê os seus contatos: ele só abre a conversa do \
             WhatsApp com o número, e a ligação você começa lá.",
        );
    }

    /// A tela de conferir: mostra o número, e o foco começa em Cancelar.
    fn conferir_o_telefone(&mut self, ui: &mut Ui) {
        desenho::cabecalho(
            ui,
            "Abrir esta conversa?",
            "Confira o número. ○ também cancela.",
        );
        visor(ui, &self.telefone.para_conferir(), "");
        ui.add_space(4.0);
        nota(
            ui,
            if self.demonstracao {
                "Demonstração: confirmar não abre nada."
            } else {
                "Confirmar abre o WhatsApp no navegador ou no aplicativo deste computador, na \
                 conversa com este número. Nenhuma ligação começa sozinha."
            },
        );
        ui.add_space(6.0);
        let mut cancelar = false;
        let mut abrir = false;
        desenho::colunas_ou_empilhadas(ui, 2, 220.0, |coluna, indice| {
            if indice == 0 {
                let resposta = desenho::botao_grande(coluna, None, "Cancelar", "", false, 64.0);
                self.foco_inicial(&resposta);
                cancelar = resposta.clicked();
            } else {
                abrir = desenho::botao_grande(coluna, None, "Abrir no WhatsApp", "", true, 64.0)
                    .clicked();
            }
        });
        if cancelar {
            self.voltar(ui.ctx());
        } else if abrir {
            let endereco = self.telefone.endereco();
            self.telefone = Telefone::default();
            match endereco {
                Some(_) if self.demonstracao => {
                    self.avisar(ui.ctx(), "Demonstração: nada foi aberto");
                }
                Some(endereco) => {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(endereco));
                    self.avisar(ui.ctx(), "Conversa aberta no WhatsApp");
                }
                None => self.avisar(ui.ctx(), "Número incompleto"),
            }
            self.trocar(ui.ctx(), Pagina::Telefone, super::Foco::Primeiro);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn digitado(teclas: &str) -> Telefone {
        let mut telefone = Telefone::default();
        for tecla in teclas.chars() {
            telefone.digitar(tecla);
        }
        telefone
    }

    #[test]
    fn o_mais_so_vale_na_frente() {
        assert_eq!(digitado("+55+11").numero, "+5511");
        assert_eq!(digitado("55+").numero, "55");
        assert_eq!(digitado("++5").numero, "+5");
    }

    #[test]
    fn o_numero_nao_passa_do_tamanho_de_um_telefone() {
        let telefone = digitado("+12345678901234567890");
        assert_eq!(telefone.algarismos().len(), MAIOR_NUMERO);
        assert!(telefone.completo());
    }

    #[test]
    fn numero_curto_nao_abre_conversa() {
        assert_eq!(digitado("").endereco(), None);
        assert_eq!(digitado("+").endereco(), None);
        assert_eq!(digitado("+551199").endereco(), None);
    }

    #[test]
    fn o_endereco_leva_so_os_algarismos() {
        let telefone = digitado("+5511999990000");
        assert_eq!(
            telefone.endereco().as_deref(),
            Some("https://wa.me/5511999990000")
        );
        assert_eq!(telefone.para_conferir(), "+5511999990000");
        // Sem o "+", o que se confere é o mesmo número.
        assert_eq!(digitado("5511999990000").para_conferir(), "+5511999990000");
    }

    #[test]
    fn as_grades_tem_as_teclas_que_as_linhas_esperam() {
        for linha in LINHAS_DO_TECLADO {
            assert_eq!(linha.chars().count(), 10);
        }
        for tecla in LINHAS_DO_TELEFONE.concat().chars() {
            let mut telefone = Telefone::default();
            telefone.digitar(tecla);
            assert_eq!(telefone.numero.len(), 1);
        }
    }
}
