//! A janela que se refaz quando a imagem muda de monitor (cartão DIE-229).
//!
//! A saída de vídeo da janela nasce com ela e só é refeita quando a janela
//! muda de tamanho. No teste do dono de 27/12/2026, ir para o monitor e voltar
//! para a TV com a janela aberta deixou linhas pretas subindo por ela, e fechar
//! e abrir a janela as tirou. O eframe não deixa trocar só a saída de vídeo:
//! aqui a janela faz sozinha o que o dono fez à mão, no mesmo processo e na
//! mesma ligação com o residente, e volta no mesmo lugar, na mesma tela e com o
//! mesmo foco.
//!
//! Só com a janela em foco: refeita atrás de um jogo, ela apareceria por cima
//! dele. Sem foco, ela espera a pessoa voltar.

use std::time::Duration;

use eframe::egui::{self, Pos2, Vec2, ViewportBuilder, ViewportCommand};

use super::{Aplicativo, Foco};
use crate::canal::Ola;
use crate::monitores::cenas::Modo;
use crate::monitores::computador::Computador;
use crate::servico::Estado;

/// Quanto esperar depois da última mudança. O sistema ainda ajeita as janelas
/// logo depois da troca, e o HDR pode entrar um pouco depois da imagem.
const ESPERA: Duration = Duration::from_millis(700);
/// Quanto afastar da borda a janela maximizada, para ela ter onde ficar quando
/// deixar de ser.
const FOLGA_DA_MAXIMIZADA: f32 = 48.0;

/// Um monitor com imagem: quem é, se repete outro, a resolução e o HDR.
type Acesa = (String, bool, Option<Modo>, Option<bool>);

fn acesas(computador: &Computador) -> Vec<Acesa> {
    computador
        .telas
        .iter()
        .filter(|tela| tela.ativa)
        .map(|tela| (tela.id.clone(), tela.espelhada, tela.modo, tela.hdr))
        .collect()
}

/// Onde a imagem está, e quando refazer a janela por causa disso.
#[derive(Default)]
pub(super) struct Imagem {
    /// Os monitores com imagem, como o residente os contou por último.
    vista: Option<Vec<Acesa>>,
    /// Mudou, e a espera ainda não começou.
    mudou: bool,
    /// Quando refazer (relógio da interface).
    refazer_em: Option<f64>,
    /// A janela está fechando para abrir de novo aqui.
    refazendo: Option<Lugar>,
}

impl Imagem {
    /// O residente contou como os monitores estão. A primeira vez só diz como
    /// eles já estavam quando a janela abriu.
    pub(super) fn conferir(&mut self, computador: &Computador) {
        let agora = acesas(computador);
        if self.vista.as_ref().is_some_and(|antes| *antes != agora) {
            self.mudou = true;
        }
        self.vista = Some(agora);
    }

    /// A janela vai fechar de vez.
    pub(super) fn desistir(&mut self) {
        self.refazendo = None;
    }
}

/// Onde a janela estava, em pontos sem a ampliação dela.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lugar {
    canto: Option<Pos2>,
    tamanho: Option<Vec2>,
    maximizada: bool,
    tela_cheia: bool,
    ampliacao: f32,
}

impl Lugar {
    fn de(ctx: &egui::Context) -> Self {
        let ampliacao = ctx.zoom_factor();
        ctx.input(|i| {
            let janela = i.viewport();
            Self {
                canto: janela
                    .outer_rect
                    .map(|r| (r.min.to_vec2() * ampliacao).to_pos2()),
                tamanho: janela.inner_rect.map(|r| r.size() * ampliacao),
                maximizada: janela.maximized.unwrap_or(false),
                tela_cheia: janela.fullscreen.unwrap_or(false),
                ampliacao,
            }
        })
    }

    /// Põe a janela que vai abrir no lugar da que fechou.
    #[must_use]
    pub fn aplicar(&self, mut janela: ViewportBuilder) -> ViewportBuilder {
        let ocupa_tudo = self.maximizada || self.tela_cheia;
        if let Some(canto) = self.canto {
            let folga = if ocupa_tudo { FOLGA_DA_MAXIMIZADA } else { 0.0 };
            janela = janela.with_position(canto + Vec2::splat(folga));
        }
        if let Some(tamanho) = self.tamanho.filter(|_| !ocupa_tudo) {
            janela = janela.with_inner_size(tamanho);
        }
        if self.maximizada {
            janela = janela.with_maximized(true);
        }
        if self.tela_cheia {
            janela = janela.with_fullscreen(true);
        }
        janela
    }

    /// Se ela tem lugar certo. Sem ele, abre no meio da tela.
    #[must_use]
    pub const fn sabido(&self) -> bool {
        self.canto.is_some()
    }
}

impl Aplicativo {
    /// Fecha a janela para ela abrir de novo, se a imagem mudou de monitor.
    pub(super) fn refazer_se_a_imagem_mudou(&mut self, ctx: &egui::Context) {
        let (agora, em_foco) = ctx.input(|i| (i.time, i.focused));
        if std::mem::take(&mut self.imagem.mudou) {
            self.imagem.refazer_em = Some(agora + ESPERA.as_secs_f64());
        }
        let Some(quando) = self.imagem.refazer_em else {
            return;
        };
        if agora < quando {
            ctx.request_repaint_after(Duration::from_secs_f64(quando - agora));
            return;
        }
        if !em_foco || self.fechando {
            return;
        }
        self.imagem.refazer_em = None;
        self.imagem.refazendo = Some(Lugar::de(ctx));
        self.fechando = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
        ctx.request_repaint();
    }

    /// A janela fechou só para abrir de novo, e onde.
    pub const fn refazendo(&self) -> Option<Lugar> {
        self.imagem.refazendo
    }

    /// O mesmo aplicativo numa janela nova. O que se mede pelo relógio da
    /// janela ou mora na placa de vídeo recomeça; o que a pessoa escolheu e
    /// onde ela estava passam adiante.
    pub fn em_outra_janela(self, cc: &eframe::CreationContext<'_>, argumentos: &[String]) -> Self {
        let ajustes = self.ajustes_agora();
        // Os ajustes já contam só com os apertos e as quedas que esta tela viu.
        let estado = Estado {
            apertos_do_mudo: self.apertos_do_mudo_vistos,
            quedas_com_o_medidor: self.quedas_com_o_medidor_vistas,
            ..self.ligacao.estado()
        };
        let ola = Ola {
            ajustes,
            aviso_dos_ajustes: self.aviso_dos_ajustes,
            aviso_do_inicio: self.aviso_do_inicio,
            aviso_da_bandeja: self.aviso_da_bandeja,
            estado,
        };
        // O tema e a tela do começo já podem ter mudado.
        let argumentos: Vec<String> = argumentos
            .iter()
            .filter(|a| !a.starts_with("--tema=") && !a.starts_with("--pagina="))
            .cloned()
            .collect();
        if let Some(lugar) = self.imagem.refazendo {
            cc.egui_ctx.set_zoom_factor(lugar.ampliacao);
        }
        let mut nova = Self::novo(cc, &argumentos, self.ligacao, ola);
        nova.enviados = self.enviados;
        nova.pagina = self.pagina;
        nova.historico = self.historico;
        nova.foco_pedido = self.foco_visto.map_or(Foco::Primeiro, Foco::Em);
        nova.foco_na_barra = self.foco_na_barra;
        nova.item_da_lateral = self.item_da_lateral;
        nova.modo = self.modo;
        nova.aviso_do_modo = self.aviso_do_modo;
        nova.desejado = self.desejado;
        nova.audio = self.audio;
        nova.ultimo = self.ultimo;
        nova.lado_da_vibracao = self.lado_da_vibracao;
        nova.vista3d = self.vista3d.em_outra_janela(cc);
        nova.manter_na_bandeja = self.manter_na_bandeja;
        nova.aviso_da_escolha_da_bandeja = self.aviso_da_escolha_da_bandeja;
        nova.aviso_do_medidor = self.aviso_do_medidor;
        nova.monitores = self.monitores;
        nova.imagem = Imagem {
            refazer_em: None,
            refazendo: None,
            ..self.imagem
        };
        nova
    }
}

/// O aplicativo emprestado à janela: quando ela fecha, ele fica com quem a
/// abriu, que pode pô-lo em outra.
pub struct NaJanela<'a>(pub &'a mut Aplicativo);

impl eframe::App for NaJanela<'_> {
    fn logic(&mut self, ctx: &egui::Context, janela: &mut eframe::Frame) {
        self.0.logic(ctx, janela);
    }

    fn ui(&mut self, ui: &mut egui::Ui, janela: &mut eframe::Frame) {
        self.0.ui(ui, janela);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, entrada: &mut egui::RawInput) {
        self.0.raw_input_hook(ctx, entrada);
    }

    fn on_exit(&mut self) {
        self.0.on_exit();
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use eframe::egui::{pos2, vec2};

    #[test]
    fn a_janela_nova_abre_onde_a_outra_estava() {
        let lugar = Lugar {
            canto: Some(pos2(300.0, 120.0)),
            tamanho: Some(vec2(1300.0, 900.0)),
            maximizada: false,
            tela_cheia: false,
            ampliacao: 1.25,
        };
        let janela = lugar.aplicar(ViewportBuilder::default());
        assert_eq!(janela.position, lugar.canto);
        assert_eq!(janela.inner_size, lugar.tamanho);
        assert_eq!((janela.maximized, janela.fullscreen), (None, None));

        // A maximizada fica com o tamanho de sempre para quando deixar de ser.
        let cheia = Lugar {
            canto: Some(pos2(-8.0, -8.0)),
            maximizada: true,
            ..lugar
        };
        let janela = cheia.aplicar(ViewportBuilder::default().with_inner_size([1040.0, 720.0]));
        assert_eq!(janela.maximized, Some(true));
        assert_eq!(janela.inner_size, Some(vec2(1040.0, 720.0)));
        assert_eq!(janela.position, Some(pos2(40.0, 40.0)));
    }
}
