//! O conteúdo de cada página.

use std::time::Duration;

use eframe::egui::{self, Color32, CursorIcon, Response, RichText, Sense, Stroke, Ui, vec2};

use ds_nucleo::Transporte;
use ds_nucleo::saida::{Cor, SaidaDeAudio};
use ds_nucleo::toque::{SENSIBILIDADE_MAXIMA, SENSIBILIDADE_MINIMA};

use super::{Aplicativo, Pagina, QUADRO_DA_ANIMACAO, nome_do_estado_da_bateria};
use crate::canal::ParaOResidente;
use crate::controle_virtual::{self, ParaJogos, Situacao as SituacaoDoVirtual};
use crate::desenho::{self, Cena, cartao, etiqueta, nota};
use crate::dualsense::COR_DO_MUDO;
use crate::gatilhos::TipoDeEfeito;
use crate::icones::Icone;
use crate::inicio;
use crate::luz::EfeitoDeLuz;
use crate::preferencias::{self, Modo};
use crate::sensores::Leitura;
use crate::servico::{Conexao, Desejado, Estado, SituacaoDoSom, nome_do_transporte};
use crate::som_do_pc::{self, VOLUME_MAXIMO};
use crate::tema::{self, Tema};

/// Quanto dura a vibração de teste.
const DURACAO_DO_TESTE: Duration = Duration::from_millis(600);
/// Força do lado esquerdo no teste de vibração. Na vibração compatível, o
/// esquerdo imita o motor pesado e treme muito mais que o direito com o mesmo
/// valor; com este, os dois lados parecem iguais no teste (issue 25). Nos
/// jogos, nada muda: o esquerdo segue o forte, como no Xbox.
const ESQUERDO_NO_TESTE: u8 = 80;
/// Força do lado direito no teste de vibração: o máximo.
const DIREITO_NO_TESTE: u8 = 255;
/// Menor largura de uma coluna de cartões; abaixo dela, os cartões empilham.
const MENOR_COLUNA: f32 = 300.0;
/// Quantos segundos o gráfico dos sensores mostra.
const JANELA_DO_GRAFICO: f64 = 6.0;

/// Cores prontas da barra de luz.
const CORES_PRONTAS: [(&str, [u8; 3]); 8] = [
    ("Azul", [0, 90, 255]),
    ("Ciano", [0, 210, 230]),
    ("Verde", [0, 220, 80]),
    ("Amarelo", [255, 200, 0]),
    ("Laranja", [255, 110, 0]),
    ("Vermelho", [255, 20, 40]),
    ("Rosa", [255, 60, 200]),
    ("Roxo", [140, 50, 255]),
];

/// Mostra o aviso de "sem controle" e diz se há controle conectado.
fn conectado(ui: &mut Ui, estado: &Estado) -> bool {
    match &estado.conexao {
        Conexao::Conectado(_) => true,
        Conexao::Procurando => {
            cartao(ui, "", |ui| {
                ui.horizontal(|ui| {
                    desenho::girador(ui);
                    ui.label(RichText::new("Procurando o DualSense…").strong().size(17.0));
                });
                nota(
                    ui,
                    "Ligue o controle pelo cabo USB, ou pelo Bluetooth: no primeiro pareamento, \
                     segure PS e Create até a luz piscar e escolha \"DualSense Wireless \
                     Controller\" nas configurações de Bluetooth do sistema.",
                );
                if let Some(erro) = &estado.ultimo_erro {
                    ui.colored_label(tema::AMBAR, format!("Último problema: {erro}"));
                }
            });
            ui.add_space(12.0);
            false
        }
        Conexao::SemHid(erro) => {
            cartao(ui, "O sistema não deixou falar com controles", |ui| {
                ui.colored_label(tema::AMBAR, erro);
            });
            ui.add_space(12.0);
            false
        }
    }
}

/// Barra do medidor de voz. O nível vai em decibéis, de -60 dB a 0 dB, para a
/// voz normal ocupar o meio da barra. Sem voz chegando, a barra fica vazia
/// com o aviso de espera.
fn barra_de_voz(ui: &mut Ui, voz: Option<f32>) {
    const PISO_EM_DB: f32 = -60.0;
    let p = tema::paleta(ui);
    let largura = ui.available_width().min(520.0);
    let (rect, _) = ui.allocate_exact_size(vec2(largura, 14.0), Sense::hover());
    let pintor = ui.painter();
    pintor.rect_filled(rect, 7.0, p.borda);
    let fracao = voz.map_or(0.0, |nivel| {
        let db = 20.0 * nivel.max(1e-6).log10();
        ((db - PISO_EM_DB) / -PISO_EM_DB).clamp(0.0, 1.0)
    });
    if fracao > 0.0 {
        let mut cheio = rect;
        cheio.set_width(rect.width() * fracao);
        let cor = if fracao > 0.9 {
            tema::AMBAR
        } else {
            tema::VERDE
        };
        pintor.rect_filled(cheio, 7.0, cor);
    }
    ui.add_space(4.0);
    if voz.is_none() {
        nota(ui, "Esperando a voz chegar do controle…");
    }
}

/// Bolinha de cor clicável, com brilho quando escolhida.
fn amostra_de_cor(ui: &mut Ui, cor: Color32, escolhida: bool) -> Response {
    let (rect, resposta) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
    let p = tema::paleta(ui);
    let t = ui
        .ctx()
        .animate_bool_with_time(resposta.id, escolhida || resposta.hovered(), 0.15);
    let pintor = ui.painter();
    tema::brilho(pintor, rect.center(), 30.0, cor, 0.25 + 0.45 * t);
    pintor.circle_filled(rect.center(), 13.0 + 2.0 * t, cor);
    if escolhida {
        pintor.circle_stroke(rect.center(), 17.0, Stroke::new(2.0, p.texto));
    }
    resposta.on_hover_cursor(CursorIcon::PointingHand)
}

/// O que se pede da janela pelo Menu rápido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PedidoDaJanela {
    /// Entrar na tela cheia (`true`) ou sair dela.
    TelaCheia(bool),
    /// Fechar a janela; o residente segue.
    Fechar,
    /// Encerrar o aplicativo inteiro.
    Encerrar,
}

impl Aplicativo {
    /// A central do controle: por onde se começa, com "Usar o PC" em foco.
    pub(super) fn pagina_inicio(&mut self, ui: &mut Ui, estado: &Estado) {
        desenho::cabecalho(ui, "O que você quer fazer?", "");
        conectado(ui, estado);
        if let Some(aviso) = &self.aviso_da_bandeja {
            ui.colored_label(
                tema::AMBAR,
                format!("Sem ícone na bandeja ({aviso}). Fechar a janela encerra o aplicativo."),
            );
        }

        let mut destino = None;
        let espaco = ui.spacing().item_spacing.x;
        if ui.available_width() + 0.5 >= 2.0 * MENOR_COLUNA + espaco {
            ui.columns(2, |colunas| {
                if let [esquerda, direita] = colunas {
                    let do_mapa = self.mapa_do_controle(esquerda, estado);
                    let das_acoes = self.acoes_do_inicio(direita);
                    destino = das_acoes.or(do_mapa);
                }
            });
        } else {
            // Na janela estreita as ações vêm primeiro: são o que a pessoa
            // veio fazer.
            let das_acoes = self.acoes_do_inicio(ui);
            ui.add_space(desenho::VAO_ENTRE_CARTOES);
            destino = das_acoes.or(self.mapa_do_controle(ui, estado));
        }
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        desenho::colunas_ou_empilhadas(ui, 3, 220.0, |coluna, indice| {
            let (pagina, titulo) = match indice {
                0 => (Pagina::Teclado, "Teclado na TV"),
                1 => (Pagina::Controle, "Testar controle"),
                _ => (Pagina::Atalhos, "Menu rápido"),
            };
            if desenho::botao_grande(coluna, None, titulo, pagina.descricao(), false, 76.0)
                .clicked()
            {
                destino = Some(pagina);
            }
        });
        if let Some(pagina) = destino {
            self.ir_para(ui.ctx(), pagina);
        }
    }

    /// As ações do início, uma embaixo da outra. Devolve a página escolhida.
    fn acoes_do_inicio(&mut self, ui: &mut Ui) -> Option<Pagina> {
        let mut destino = None;
        ui.spacing_mut().item_spacing.y = desenho::VAO_ENTRE_CARTOES;
        let mouse = if self.mouse_ligado {
            "Touchpad · Mouse ligado"
        } else {
            "Touchpad · Mouse desligado"
        };
        let usar = desenho::botao_grande(ui, None, "Usar o PC", mouse, true, 84.0);
        self.foco_inicial(&usar);
        if usar.clicked() {
            destino = Some(Pagina::Touchpad);
        }
        let para_jogos = match self.desejado.para_jogos {
            ParaJogos::Nenhum => "Os jogos veem o controle real".to_owned(),
            outro => format!("Os jogos veem: {}", outro.nome()),
        };
        if desenho::botao_grande(ui, None, "Jogar", &para_jogos, false, 84.0).clicked() {
            destino = Some(Pagina::Jogar);
        }
        let todos = desenho::botao_grande(
            ui,
            None,
            "Todos os ajustes",
            Pagina::Ajustes.descricao(),
            false,
            84.0,
        );
        if todos.clicked() {
            destino = Some(Pagina::Ajustes);
        }
        destino
    }

    /// O controle em 3D e, embaixo, os atalhos para o ajuste de cada parte
    /// dele. Devolve a página escolhida.
    fn mapa_do_controle(&mut self, ui: &mut Ui, estado: &Estado) -> Option<Pagina> {
        let cor_da_luz = self.cor_da_luz(ui, estado);
        // No Início o controle é o desenho plano, parado: mostra as teclas
        // apertadas, os toques e o curso de L2 e R2 em barra. O modelo em
        // três dimensões, que gira atrás das teclas, fica em Testar controle.
        desenho::controle(
            ui,
            &Cena {
                entrada: estado.entrada.as_ref(),
                rastros: &self.rastros,
                cor_da_luz,
                leds_de_jogador: self.desejado.leds_de_jogador,
                led_do_mudo: self.desejado.microfone_no_mudo,
                botao_xbox: false,
                inclinacao: [0.0; 2],
                tremor: 0.0,
                lado_do_tremor: 0.0,
                largura_maxima: 400.0,
                // Aqui as teclas navegam: o controle não gira atrás delas.
                seguir_teclas: false,
            },
        );
        let mut destino = None;
        ui.horizontal_wrapped(|ui| {
            for (rotulo, pagina) in [
                ("Touchpad", Pagina::Touchpad),
                ("Luz", Pagina::Luz),
                ("L2 / R2", Pagina::Gatilhos),
                ("Áudio", Pagina::Audio),
                ("Movimento", Pagina::Sensores),
            ] {
                if ui.button(rotulo).clicked() {
                    destino = Some(pagina);
                }
            }
        });
        destino
    }

    /// Todos os ajustes, por categoria.
    pub(super) fn pagina_ajustes(&mut self, ui: &mut Ui) {
        desenho::cabecalho(
            ui,
            "Todos os ajustes",
            "Cada função do controle e do aplicativo.",
        );
        let espaco = ui.spacing().item_spacing.x;
        let por_linha = (1..=3usize)
            .rev()
            .find(|n| {
                let n = *n as f32;
                ui.available_width() + 0.5 >= n * 240.0 + (n - 1.0) * espaco
            })
            .unwrap_or(1);
        let mut destino = None;
        for linha in Pagina::DOS_AJUSTES.chunks(por_linha) {
            ui.columns(por_linha, |colunas| {
                for (coluna, pagina) in colunas.iter_mut().zip(linha) {
                    if desenho::botao_grande(
                        coluna,
                        Some(pagina.icone()),
                        pagina.nome(),
                        pagina.descricao(),
                        false,
                        80.0,
                    )
                    .clicked()
                    {
                        destino = Some(*pagina);
                    }
                }
            });
            ui.add_space(2.0);
        }
        if let Some(pagina) = destino {
            self.ir_para(ui.ctx(), pagina);
        }
    }

    /// O menu rápido: o que se quer mudar sem procurar, e a saída para quem
    /// ficou sem mouse. Abre com □ de qualquer tela e fecha com □ ou ○.
    pub(super) fn pagina_atalhos(&mut self, ui: &mut Ui, estado: &Estado) {
        desenho::cabecalho(
            ui,
            "Menu rápido",
            "Abre com □ de qualquer tela. ○ ou □ de novo voltam para onde você estava.",
        );
        let mut mudou = false;
        cartao(ui, "", |ui| {
            mudou |= desenho::linha_com_chave(
                ui,
                "Touchpad como mouse",
                "Se o ponteiro sumiu, ligue aqui: esta chave se alcança só com o controle.",
                &mut self.mouse_ligado,
            );
            if let Some(aviso) = &estado.aviso_do_mouse {
                ui.colored_label(tema::AMBAR, aviso);
            }
            ui.add_space(6.0);
            let mut microfone = !self.desejado.microfone_no_mudo;
            if desenho::linha_com_chave(
                ui,
                "Microfone ligado",
                "O botão de mudo do controle faz o mesmo.",
                &mut microfone,
            ) {
                self.desejado.microfone_no_mudo = !microfone;
                mudou = true;
            }
        });
        if mudou {
            self.aplicar();
        }
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        let mut destino = None;
        desenho::colunas_ou_empilhadas(ui, 3, 220.0, |coluna, indice| {
            let (pagina, titulo, detalhe) = match indice {
                0 => (
                    Pagina::Touchpad,
                    "Touchpad",
                    "Sensibilidade, rolagem e clique",
                ),
                1 => (Pagina::Audio, "Áudio", "Som e microfone"),
                _ => (
                    Pagina::Jogar,
                    "Controle para os jogos",
                    "O que o jogo reconhece",
                ),
            };
            if desenho::botao_grande(coluna, Some(pagina.icone()), titulo, detalhe, false, 76.0)
                .clicked()
            {
                destino = Some(pagina);
            }
        });
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        if desenho::botao_grande(
            ui,
            Some(Pagina::Teclado.icone()),
            "Teclado na TV",
            Pagina::Teclado.descricao(),
            false,
            64.0,
        )
        .clicked()
        {
            destino = Some(Pagina::Teclado);
        }
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        if desenho::botao_grande(ui, None, "Voltar à tela anterior", "", true, 56.0).clicked() {
            self.voltar(ui.ctx());
            return;
        }
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        let janela = self.janela_pelo_controle(ui);
        if let Some(pagina) = destino {
            self.ir_para(ui.ctx(), pagina);
        } else if let Some(pedido) = janela {
            self.atender_a_janela(ui.ctx(), pedido);
        }
    }

    /// A janela, só com o controle: em tela cheia os botões de fechar e
    /// minimizar do sistema somem, e sem ponteiro não havia como sair.
    fn janela_pelo_controle(&self, ui: &mut Ui) -> Option<PedidoDaJanela> {
        let p = tema::paleta(ui);
        ui.label(RichText::new("Janela").strong().size(17.0).color(p.texto));
        let cheia = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let mut pedido = None;
        desenho::colunas_ou_empilhadas(ui, 3, 220.0, |coluna, indice| {
            let (este, titulo, detalhe) = match indice {
                0 if cheia => (
                    PedidoDaJanela::TelaCheia(false),
                    "Sair da tela cheia",
                    "Volta a ser uma janela",
                ),
                0 => (
                    PedidoDaJanela::TelaCheia(true),
                    "Tela cheia",
                    "A janela toma a tela toda",
                ),
                1 => (
                    PedidoDaJanela::Fechar,
                    "Fechar a janela",
                    "O DSR segue cuidando do controle",
                ),
                _ if self.encerrar_pedido => (
                    PedidoDaJanela::Encerrar,
                    "Encerrar mesmo?",
                    "Escolha de novo para confirmar",
                ),
                _ => (
                    PedidoDaJanela::Encerrar,
                    "Encerrar o DSR",
                    "Fecha tudo, e o controle fica sem o DSR",
                ),
            };
            if desenho::botao_grande(coluna, None, titulo, detalhe, false, 76.0).clicked() {
                pedido = Some(este);
            }
        });
        pedido
    }

    /// Faz o que foi pedido em [`Self::janela_pelo_controle`]. Encerrar pede
    /// uma segunda escolha, para um aperto sem querer não fechar tudo.
    fn atender_a_janela(&mut self, ctx: &egui::Context, pedido: PedidoDaJanela) {
        let confirmado = std::mem::take(&mut self.encerrar_pedido);
        match pedido {
            PedidoDaJanela::TelaCheia(cheia) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(cheia));
            }
            PedidoDaJanela::Fechar => self.fechar_a_janela(ctx, false),
            PedidoDaJanela::Encerrar if confirmado => self.fechar_a_janela(ctx, true),
            PedidoDaJanela::Encerrar => {
                self.encerrar_pedido = true;
                self.avisar(ctx, "Escolha Encerrar de novo para confirmar");
            }
        }
        ctx.request_repaint();
    }

    pub(super) fn pagina_controle(&mut self, ui: &mut Ui, estado: &Estado) {
        // O aparelho fica na linha do título, à direita. A bateria fica no
        // resumo, embaixo.
        let aparelho = match &estado.conexao {
            Conexao::Conectado(aparelho) => Some(aparelho),
            _ => None,
        };
        desenho::cabecalho_com_lado(
            ui,
            "Controle",
            "Aperte as teclas: o controle gira até elas. Aqui ○, △ e □ também navegam.",
            |ui| {
                let Some(aparelho) = aparelho else {
                    return;
                };
                // Da direita para a esquerda: etiquetas e nome.
                ui.spacing_mut().item_spacing.x = 8.0;
                if let Some(firmware) = aparelho.firmware {
                    etiqueta(ui, &format!("Firmware 0x{firmware:08X}"), None);
                }
                if aparelho.imaginario {
                    etiqueta(ui, "Demonstração", Some(tema::AMBAR));
                } else {
                    etiqueta(
                        ui,
                        nome_do_transporte(aparelho.transporte),
                        Some(tema::destaque(ui)),
                    );
                }
                ui.label(RichText::new(aparelho.nome).size(18.0).strong());
            },
        );
        let ligado = conectado(ui, estado);
        let agora = ui.input(|i| i.time);
        let p = tema::paleta(ui);
        if let Some(aviso) = &self.aviso_da_bandeja {
            ui.colored_label(
                tema::AMBAR,
                format!("Sem ícone na bandeja ({aviso}). Fechar a janela encerra o aplicativo."),
            );
        }

        // O controle em 3D, solto no fundo.
        let tremor = if agora < self.vibrando_ate {
            ui.ctx().request_repaint_after(QUADRO_DA_ANIMACAO);
            1.0
        } else {
            0.0
        };
        let cor_da_luz = self.cor_da_luz(ui, estado);
        self.vista3d.mostrar(
            ui,
            &Cena {
                entrada: estado.entrada.as_ref(),
                rastros: &self.rastros,
                cor_da_luz,
                leds_de_jogador: self.desejado.leds_de_jogador,
                led_do_mudo: self.desejado.microfone_no_mudo,
                botao_xbox: false,
                inclinacao: [0.0; 2],
                tremor,
                lado_do_tremor: self.lado_da_vibracao,
                largura_maxima: 640.0,
                seguir_teclas: true,
            },
        );

        // Vibração de teste, à direita. A tecla apertada aparece no próprio 3D.
        // A linha de fora limita a altura; sem ela, a de dentro ocuparia o
        // resto da página.
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (rotulo, esquerdo, direito, lado) in [
                    ("Os dois", ESQUERDO_NO_TESTE, DIREITO_NO_TESTE, 0.0),
                    ("Direito", 0, DIREITO_NO_TESTE, 1.0),
                    ("Esquerdo", ESQUERDO_NO_TESTE, 0, -1.0),
                ] {
                    if ui
                        .add_enabled(ligado, egui::Button::new(rotulo))
                        .on_hover_text(
                            "No teste, os dois lados vibram com a mesma força sentida. Nos \
                             jogos, o esquerdo continua mais forte, como o motor pesado do \
                             Xbox.",
                        )
                        .clicked()
                    {
                        self.lado_da_vibracao = lado;
                        self.ligacao.enviar(ParaOResidente::Vibrar {
                            esquerdo,
                            direito,
                            duracao: DURACAO_DO_TESTE,
                        });
                        self.vibrando_ate = agora + DURACAO_DO_TESTE.as_secs_f64();
                    }
                }
                ui.label(RichText::new("Vibrar").small().color(p.texto_fraco));
            });
        });

        ui.add_space(16.0);
        self.resumo(ui, estado, cor_da_luz);
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        let mut destino = None;
        desenho::colunas_ou_empilhadas(ui, 2, MENOR_COLUNA, |coluna, indice| {
            let (pagina, titulo, detalhe) = if indice == 0 {
                (
                    Pagina::Sensores,
                    "Ver sensores",
                    "Giroscópio e acelerômetro ao vivo",
                )
            } else {
                (
                    Pagina::Jogar,
                    "Conferir o que o jogo vê",
                    "O caminho do controle até o jogo",
                )
            };
            if desenho::botao_grande(coluna, Some(pagina.icone()), titulo, detalhe, false, 68.0)
                .clicked()
            {
                destino = Some(pagina);
            }
        });
        if let Some(pagina) = destino {
            self.ir_para(ui.ctx(), pagina);
        }
    }

    /// Faixa de cartões com o que está valendo agora. Um clique leva à aba.
    fn resumo(&mut self, ui: &mut Ui, estado: &Estado, cor_da_luz: Color32) {
        let p = tema::paleta(ui);
        let luz = self.desejado.luz;
        let gatilhos = self.gatilhos;
        let mouse = self.mouse_ligado;
        let bateria = estado
            .entrada
            .as_ref()
            .map(|entrada| (entrada.bateria.percentual.min(100), entrada.bateria.estado));
        let valor = |texto: &str| RichText::new(texto).size(16.0).strong().color(p.texto);
        let detalhe = |texto: &str| RichText::new(texto).small().color(p.texto_fraco);
        let mut ir_para = None;
        desenho::faixa_de_resumo(ui, 4, |ui, indice, largura| match indice {
            0 => {
                let resposta =
                    desenho::cartao_de_resumo(ui, largura, Icone::Luz, "Luz", true, |ui| {
                        ui.horizontal(|ui| {
                            desenho::bolinha(ui, cor_da_luz);
                            ui.label(valor(luz.efeito.nome()));
                        });
                        ui.label(detalhe(&format!("brilho {}%", luz.brilho)));
                    });
                if resposta.clicked() {
                    ir_para = Some(Pagina::Luz);
                }
            }
            1 => {
                let resposta = desenho::cartao_de_resumo(
                    ui,
                    largura,
                    Icone::Gatilhos,
                    "Gatilhos",
                    true,
                    |ui| {
                        for (nome, escolha) in [("L2", gatilhos[0]), ("R2", gatilhos[1])] {
                            ui.horizontal(|ui| {
                                ui.label(detalhe(nome));
                                ui.label(valor(escolha.tipo.nome()).size(14.5));
                            });
                        }
                    },
                );
                if resposta.clicked() {
                    ir_para = Some(Pagina::Gatilhos);
                }
            }
            2 => {
                let resposta = desenho::cartao_de_resumo(
                    ui,
                    largura,
                    Icone::Touchpad,
                    "Touchpad",
                    true,
                    |ui| {
                        ui.horizontal(|ui| {
                            desenho::bolinha(ui, if mouse { tema::VERDE } else { p.borda });
                            ui.label(valor(if mouse {
                                "Mouse ligado"
                            } else {
                                "Mouse desligado"
                            }));
                        });
                        ui.label(detalhe(if mouse {
                            "um dedo move o ponteiro"
                        } else {
                            "ligue na aba Touchpad"
                        }));
                    },
                );
                if resposta.clicked() {
                    ir_para = Some(Pagina::Touchpad);
                }
            }
            _ => {
                // A bateria não tem aba: o cartão só mostra.
                desenho::cartao_de_resumo(ui, largura, Icone::Controle, "Bateria", false, |ui| {
                    if let Some((percentual, situacao)) = bateria {
                        ui.horizontal(|ui| {
                            desenho::bateria(ui, percentual);
                            ui.label(
                                RichText::new(format!("{percentual}%"))
                                    .size(16.0)
                                    .strong()
                                    .color(desenho::cor_da_carga(percentual)),
                            );
                        });
                        ui.label(detalhe(nome_do_estado_da_bateria(situacao)));
                    } else {
                        ui.label(valor("—"));
                        ui.label(detalhe("sem controle"));
                    }
                });
            }
        });
        if let Some(pagina) = ir_para {
            self.ir_para(ui.ctx(), pagina);
        }
    }

    pub(super) fn pagina_luz(&mut self, ui: &mut Ui, estado: &Estado) {
        let padrao = Desejado::PADRAO;
        let no_padrao = self.desejado.luz == padrao.luz
            && self.desejado.leds_de_jogador == padrao.leds_de_jogador;
        let mut mudou = false;
        desenho::cabecalho_com_lado(
            ui,
            "Luz",
            "Cor e efeito da barra de luz e LEDs de jogador.",
            |ui| {
                if ui
                    .add_enabled(!no_padrao, egui::Button::new("Restaurar o padrão"))
                    .on_hover_text(
                        "Volta ao azul fixo com brilho de 100% e ao LED de jogador do meio.",
                    )
                    .clicked()
                {
                    self.desejado.luz = padrao.luz;
                    self.desejado.leds_de_jogador = padrao.leds_de_jogador;
                    mudou = true;
                }
            },
        );
        let cor_da_luz = self.cor_da_luz(ui, estado);

        self.vista3d.mostrar(
            ui,
            &Cena {
                entrada: estado.entrada.as_ref(),
                rastros: &self.rastros,
                cor_da_luz,
                leds_de_jogador: self.desejado.leds_de_jogador,
                led_do_mudo: self.desejado.microfone_no_mudo,
                botao_xbox: false,
                inclinacao: [0.0; 2],
                tremor: 0.0,
                lado_do_tremor: 0.0,
                largura_maxima: 400.0,
                seguir_teclas: false,
            },
        );
        ui.add_space(12.0);

        let luz = &mut self.desejado.luz;
        cartao(ui, "Cor", |ui| {
            let mut rgb = [luz.cor.vermelho, luz.cor.verde, luz.cor.azul];
            ui.horizontal_wrapped(|ui| {
                for (nome, pronta) in CORES_PRONTAS {
                    let cor = Color32::from_rgb(pronta[0], pronta[1], pronta[2]);
                    if amostra_de_cor(ui, cor, rgb == pronta)
                        .on_hover_text(nome)
                        .clicked()
                    {
                        rgb = pronta;
                        mudou = true;
                    }
                }
                // O rótulo e o botão descem juntos quando não cabem na linha:
                // um grupo dentro da linha que quebra nunca quebra sozinho.
                let fonte = egui::TextStyle::Body.resolve(ui.style());
                let rotulo = ui
                    .painter()
                    .layout_no_wrap("Outra:".to_owned(), fonte, Color32::WHITE)
                    .size()
                    .x;
                let grupo = 8.0 + rotulo + 2.0 * ui.spacing().item_spacing.x + 48.0;
                if ui.available_size_before_wrap().x < grupo {
                    ui.end_row();
                } else {
                    ui.add_space(8.0);
                }
                ui.horizontal(|ui| {
                    ui.label("Outra:");
                    mudou |= ui.color_edit_button_srgb(&mut rgb).changed();
                });
            });
            luz.cor = Cor {
                vermelho: rgb[0],
                verde: rgb[1],
                azul: rgb[2],
            };
        });
        ui.add_space(12.0);

        cartao(ui, "Efeito", |ui| {
            ui.horizontal_wrapped(|ui| {
                for efeito in EfeitoDeLuz::TODOS {
                    mudou |= ui
                        .selectable_value(&mut luz.efeito, efeito, efeito.nome())
                        .changed();
                }
            });
            mudou |= desenho::deslizante(
                ui,
                egui::Slider::new(&mut luz.brilho, 0..=100).suffix("%"),
                "brilho",
            )
            .changed();
            mudou |= ui
                .add_enabled_ui(luz.efeito.animado(), |ui| {
                    desenho::deslizante(
                        ui,
                        egui::Slider::new(&mut luz.velocidade, 1..=10),
                        "velocidade",
                    )
                })
                .inner
                .changed();
            match luz.efeito {
                EfeitoDeLuz::Fixa => nota(ui, "A cor escolhida, parada."),
                EfeitoDeLuz::Respirar => nota(ui, "A cor escolhida acende e apaga devagar."),
                EfeitoDeLuz::ArcoIris => nota(ui, "Passa por todas as cores."),
                EfeitoDeLuz::Bateria => {
                    nota(
                        ui,
                        "Verde com a bateria cheia, amarela no meio, vermelha no fim.",
                    );
                }
            }
        });
        ui.add_space(12.0);

        cartao(ui, "LEDs de jogador", |ui| {
            ui.horizontal(|ui| {
                for bit in 0..5u8 {
                    let mascara = 1u8 << bit;
                    let mut aceso = self.desejado.leds_de_jogador & mascara != 0;
                    if desenho::chave(ui, &mut aceso).changed() {
                        self.desejado.leds_de_jogador ^= mascara;
                        mudou = true;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (rotulo, leds) in [
                    ("Jogador 1", 0b0_0100),
                    ("Jogador 2", 0b0_1010),
                    ("Jogador 3", 0b1_0101),
                    ("Jogador 4", 0b1_1011),
                    ("Apagados", 0),
                ] {
                    if ui
                        .selectable_label(self.desejado.leds_de_jogador == leds, rotulo)
                        .clicked()
                    {
                        self.desejado.leds_de_jogador = leds;
                        mudou = true;
                    }
                }
            });
        });

        if mudou {
            self.aplicar();
        }
    }

    pub(super) fn pagina_gatilhos(&mut self, ui: &mut Ui, estado: &Estado) {
        desenho::cabecalho(
            ui,
            "Gatilhos",
            "Efeitos dos gatilhos adaptáveis. Aperte L2 e R2 para sentir.",
        );
        let mut mudou = false;
        let cursos = estado
            .entrada
            .as_ref()
            .map(|e| [e.gatilho_esquerdo, e.gatilho_direito]);
        desenho::colunas_ou_empilhadas(ui, 2, MENOR_COLUNA, |coluna, indice| {
            let nome = if indice == 0 { "L2" } else { "R2" };
            let Some(escolha) = self.gatilhos.get_mut(indice) else {
                return;
            };
            cartao(coluna, nome, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for tipo in TipoDeEfeito::TODOS {
                        mudou |= ui
                            .selectable_value(&mut escolha.tipo, tipo, tipo.nome())
                            .changed();
                    }
                });
                ui.add_space(4.0);
                let mut deslizante = |ui: &mut Ui,
                                      valor: &mut u8,
                                      faixa: std::ops::RangeInclusive<u8>,
                                      texto: &str| {
                    mudou |=
                        desenho::deslizante(ui, egui::Slider::new(valor, faixa), texto).changed();
                };
                match escolha.tipo {
                    TipoDeEfeito::Livre => nota(ui, "Sem resistência."),
                    TipoDeEfeito::Resistencia => {
                        deslizante(ui, &mut escolha.posicao, 0..=9, "começa na zona");
                        deslizante(ui, &mut escolha.forca, 1..=8, "força");
                    }
                    TipoDeEfeito::Arma => {
                        deslizante(ui, &mut escolha.inicio, 2..=7, "começa na zona");
                        let minimo = escolha.inicio.saturating_add(1);
                        deslizante(ui, &mut escolha.fim, minimo..=8, "cede na zona");
                        deslizante(ui, &mut escolha.forca, 1..=8, "força");
                    }
                    TipoDeEfeito::Vibracao => {
                        deslizante(ui, &mut escolha.posicao, 0..=9, "começa na zona");
                        deslizante(ui, &mut escolha.amplitude, 1..=8, "amplitude");
                        deslizante(ui, &mut escolha.frequencia, 1..=255, "hertz");
                    }
                }
                escolha.corrigir();
                if let Some(curso) = cursos.and_then(|c| c.get(indice).copied()) {
                    ui.add_space(4.0);
                    let fracao = desenho::animar_valor(
                        ui,
                        egui::Id::unique(("curso-do-gatilho", indice)),
                        f32::from(curso) / 255.0,
                        0.06,
                    );
                    ui.add(
                        egui::ProgressBar::new(fracao)
                            .desired_height(10.0)
                            .corner_radius(5)
                            .fill(tema::destaque(ui)),
                    );
                    nota(
                        ui,
                        &format!("Curso agora: {}%", u32::from(curso) * 100 / 255),
                    );
                }
            });
        });
        ui.add_space(12.0);
        if ui.button("Soltar os dois gatilhos").clicked() {
            for escolha in &mut self.gatilhos {
                escolha.tipo = TipoDeEfeito::Livre;
            }
            mudou = true;
        }
        if mudou {
            let [esquerdo, direito] = self.gatilhos;
            self.desejado.gatilho_esquerdo = esquerdo.efeito();
            self.desejado.gatilho_direito = direito.efeito();
            self.aplicar();
        }
    }

    pub(super) fn pagina_touchpad(&mut self, ui: &mut Ui, estado: &Estado) {
        desenho::cabecalho(
            ui,
            "Touchpad",
            "Use o touchpad do controle como mouse do computador.",
        );
        let mut mudou = false;
        let imaginario = matches!(&estado.conexao, Conexao::Conectado(a) if a.imaginario);
        // Sem controle, o aviso diz o que falta. Os ajustes seguem à mão: valem
        // quando o controle voltar.
        conectado(ui, estado);

        cartao(ui, "", |ui| {
            mudou |= desenho::linha_com_chave(
                ui,
                "Touchpad como mouse",
                "Vale para o sistema todo enquanto o aplicativo estiver aberto.",
                &mut self.mouse_ligado,
            );
            if imaginario {
                nota(
                    ui,
                    "No modo demonstração o ponteiro de verdade não se mexe.",
                );
            }
            if let Some(aviso) = &estado.aviso_do_mouse {
                ui.colored_label(tema::AMBAR, aviso);
            }
        });
        ui.add_space(12.0);

        cartao(ui, "Ao vivo", |ui| {
            let clicado = estado.entrada.as_ref().is_some_and(|e| e.botoes.touchpad());
            desenho::touchpad(ui, &self.rastros, clicado, 560.0);
            if estado.entrada.is_none() {
                nota(ui, "Sem controle conectado.");
            } else if imaginario {
                nota(
                    ui,
                    "Demonstração: os dedos são de mentira. O teste fica dentro desta página.",
                );
            } else {
                nota(
                    ui,
                    "Deslize e toque no touchpad para testar. Com a chave desligada, o \
                     ponteiro do sistema não se mexe.",
                );
            }
        });
        ui.add_space(12.0);

        desenho::colunas_ou_empilhadas(ui, 2, MENOR_COLUNA, |coluna, indice| {
            if indice == 0 {
                cartao(coluna, "Ajustes", |ui| {
                    let ajustes = &mut self.ajustes_do_mouse;
                    mudou |= desenho::deslizante(
                        ui,
                        egui::Slider::new(
                            &mut ajustes.sensibilidade,
                            SENSIBILIDADE_MINIMA..=SENSIBILIDADE_MAXIMA,
                        )
                        .suffix("%"),
                        "sensibilidade",
                    )
                    .changed();
                    mudou |= ui
                        .checkbox(&mut ajustes.aceleracao, "Acelerar em movimento rápido")
                        .changed();
                    mudou |= ui
                        .checkbox(&mut ajustes.rolagem_com_dois_dedos, "Rolar com dois dedos")
                        .changed();
                    mudou |= ui
                        .checkbox(&mut ajustes.inverter_rolagem, "Rolagem invertida (natural)")
                        .changed();
                    mudou |= ui
                        .checkbox(&mut ajustes.toque_para_clicar, "Tocar para clicar")
                        .changed();
                });
            } else {
                cartao(coluna, "Como usar", |ui| {
                    for linha in [
                        "Um dedo move o ponteiro.",
                        "Apertar o touchpad clica: metade esquerda é o botão esquerdo, metade direita é o direito.",
                        "Dois dedos rolam a página.",
                        "Um toque curto clica; com dois dedos, é o botão direito.",
                    ] {
                        ui.label(format!("•  {linha}"));
                    }
                });
            }
        });
        ui.add_space(12.0);
        nota(
            ui,
            "No Windows, o ponteiro não age sobre janelas abertas como administrador. No macOS, \
             o sistema pede a permissão de Acessibilidade. No Linux, funciona no X11; no \
             Wayland depende do ambiente.",
        );

        if mudou {
            self.aplicar_mouse();
        }
    }

    pub(super) fn pagina_sensores(&mut self, ui: &mut Ui, estado: &Estado) {
        let movimento = estado.movimento.filter(|_| estado.entrada.is_some());
        let zerando = movimento.is_some_and(|m| m.zerando);
        desenho::cabecalho_com_lado(
            ui,
            "Sensores",
            "Giroscópio e acelerômetro ao vivo. Gire e incline o controle.",
            |ui| {
                let rotulo = if zerando { "Zerando…" } else { "Zerar" };
                if ui
                    .add_enabled(movimento.is_some() && !zerando, egui::Button::new(rotulo))
                    .on_hover_text(
                        "Com o controle parado na mesa: tira o desvio do giroscópio e marca a \
                         posição de repouso do 3D.",
                    )
                    .clicked()
                {
                    self.ligacao.enviar(ParaOResidente::ZerarSensores);
                }
            },
        );
        if !conectado(ui, estado) {
            self.historico_dos_sensores.limpar();
            return;
        }
        let Some(movimento) = movimento else {
            self.historico_dos_sensores.limpar();
            return;
        };
        let agora = ui.input(|i| i.time);
        self.historico_dos_sensores
            .guardar(agora, movimento.leitura, JANELA_DO_GRAFICO);
        // O gráfico e a inclinação andam sozinhos: o serviço não avisa a cada
        // leitura dos sensores. Com o controle sendo mexido, cada quadro conta.
        if movimento.leitura.em_movimento() {
            desenho::animar_ao_vivo(ui.ctx());
        } else {
            desenho::animar_medidor(ui.ctx());
        }
        let p = tema::paleta(ui);

        // O controle em 3D inclina junto com o de verdade.
        let cor_da_luz = self.cor_da_luz(ui, estado);
        self.vista3d.mostrar(
            ui,
            &Cena {
                entrada: estado.entrada.as_ref(),
                rastros: &self.rastros,
                cor_da_luz,
                leds_de_jogador: self.desejado.leds_de_jogador,
                led_do_mudo: self.desejado.microfone_no_mudo,
                botao_xbox: false,
                inclinacao: movimento.inclinacao,
                tremor: 0.0,
                lado_do_tremor: 0.0,
                largura_maxima: 440.0,
                seguir_teclas: false,
            },
        );
        let [frente, lados] = movimento.inclinacao.map(f32::to_degrees);
        ui.horizontal_wrapped(|ui| {
            for (nome, angulo) in [("Frente", frente), ("Lados", lados)] {
                // Sem "-0°": perto de zero, é zero.
                let angulo = if angulo.abs() < 0.5 { 0.0 } else { angulo };
                ui.label(RichText::new(nome).color(p.texto_fraco));
                ui.label(
                    RichText::new(format!("{angulo:>+4.0}°"))
                        .monospace()
                        .size(18.0)
                        .color(p.texto),
                );
                ui.add_space(18.0);
            }
        });
        if zerando {
            nota(ui, "Deixe o controle parado por um segundo…");
        }
        let calibrado =
            matches!(&estado.conexao, Conexao::Conectado(a) if a.calibrado || a.imaginario);
        if !calibrado {
            nota(
                ui,
                "O controle não mandou a calibração dos sensores: os números são aproximados.",
            );
        }
        ui.add_space(12.0);

        let leitura = movimento.leitura;
        let pontos = |eixos: fn(&Leitura) -> [f32; 3]| -> Vec<(f64, [f32; 3])> {
            self.historico_dos_sensores
                .amostras()
                .map(|(quando, l)| (*quando, eixos(l)))
                .collect()
        };
        let giros = pontos(|l| l.giro);
        let aceleracoes = pontos(|l| l.aceleracao);
        cartao(ui, "Giroscópio", |ui| {
            nota(
                ui,
                "Velocidade de giro, em graus por segundo: X levanta a frente (arfagem), Y \
                 vira para os lados (guinada) e Z inclina para os lados (rolagem). Parado, \
                 fica perto de zero.",
            );
            desenho::valores_dos_eixos(ui, ["X", "Y", "Z"], leitura.giro, 4, 1, "°/s");
            desenho::grafico(ui, &giros, agora, JANELA_DO_GRAFICO, 45.0, "°/s");
        });
        ui.add_space(12.0);
        cartao(ui, "Acelerômetro", |ui| {
            nota(
                ui,
                &format!(
                    "Aceleração, em g. Parado, mede só a gravidade: 1 g para cima. Agora: {:.2} g \
                     no total.",
                    leitura.forca()
                ),
            );
            desenho::valores_dos_eixos(ui, ["X", "Y", "Z"], leitura.aceleracao, 1, 2, "g");
            desenho::grafico(ui, &aceleracoes, agora, JANELA_DO_GRAFICO, 1.0, "g");
        });
    }

    pub(super) fn pagina_audio(&mut self, ui: &mut Ui, estado: &Estado) {
        desenho::cabecalho(ui, "Áudio", "Microfone, fone e alto-falante do controle.");
        if !conectado(ui, estado) {
            return;
        }
        let Conexao::Conectado(aparelho) = &estado.conexao else {
            return;
        };
        let bluetooth = aparelho.transporte == Transporte::Bluetooth;
        if let Some(entrada) = &estado.entrada {
            cartao(ui, "", |ui| {
                ui.horizontal(|ui| {
                    let cor = |v: bool| if v { Some(tema::VERDE) } else { None };
                    etiqueta(
                        ui,
                        if entrada.fone_conectado {
                            "Fone conectado"
                        } else {
                            "Sem fone"
                        },
                        cor(entrada.fone_conectado),
                    );
                    etiqueta(
                        ui,
                        if entrada.microfone_conectado {
                            "Microfone externo conectado"
                        } else {
                            "Sem microfone externo"
                        },
                        cor(entrada.microfone_conectado),
                    );
                });
            });
            ui.add_space(12.0);
        }

        let mut mudou = false;
        cartao(ui, "Microfone", |ui| {
            let mut ligado = !self.desejado.microfone_no_mudo;
            if desenho::linha_com_chave(
                ui,
                "Microfone ligado",
                "O botão de mudo do controle faz o mesmo. Desligado, a luz laranja do botão \
                 acende.",
                &mut ligado,
            ) {
                self.desejado.microfone_no_mudo = !ligado;
                mudou = true;
            }
            ui.add_space(6.0);
            if ligado {
                etiqueta(ui, "Ligado", Some(tema::VERDE));
            } else {
                etiqueta(ui, "Desligado (no mudo)", Some(COR_DO_MUDO));
            }
            if bluetooth {
                ui.add_space(10.0);
                mudou |= self.medidor_de_voz(ui, estado, ligado);
            }
        });
        ui.add_space(12.0);

        if bluetooth {
            mudou |= self.cartao_do_som_do_pc(ui, estado);
        } else {
            mudou |= self.cartao_da_saida_de_som(ui);
        }
        if mudou {
            self.aplicar();
        }
    }

    /// Pelo Bluetooth: a chave do medidor de voz, a barra com o nível e o
    /// aviso sobre a Steam. Diz se algo mudou.
    fn medidor_de_voz(&mut self, ui: &mut Ui, estado: &Estado, microfone_ligado: bool) -> bool {
        if !crate::sistema::TEM_MEDIDOR_DE_VOZ {
            nota(ui, "O medidor de voz, por enquanto, só existe no Windows.");
            return false;
        }
        // Ler o registro a cada quadro seria desperdício: uma vez por segundo.
        let agora = ui.input(|i| i.time);
        if agora - self.steam_aberta.0 >= 1.0 {
            self.steam_aberta = (agora, som_do_pc::steam_aberta());
        }
        let steam_aberta = self.steam_aberta.1;
        ui.ctx().request_repaint_after(Duration::from_secs(1));

        let antes = self.desejado.medidor_de_voz;
        let mudou = desenho::linha_com_chave(
            ui,
            "Medidor de voz",
            "Mostra o nível da sua voz no microfone do controle. Desliga sozinho ao fechar o \
             aplicativo.",
            &mut self.desejado.medidor_de_voz,
        );
        if mudou && self.desejado.medidor_de_voz && !antes {
            self.aviso_do_medidor = false;
        }
        if steam_aberta {
            etiqueta(ui, "A Steam está aberta", Some(COR_DO_MUDO));
        }
        nota(
            ui,
            "Feche a Steam antes de ligar o medidor: com ela aberta, o controle desliga. A voz \
             ainda não vai para o Discord nem para os jogos.",
        );
        if self.aviso_do_medidor {
            nota(
                ui,
                "O controle desligou com o medidor ligado, e o medidor foi desligado. Feche a \
                 Steam e ligue de novo.",
            );
        }
        if self.desejado.medidor_de_voz {
            ui.add_space(6.0);
            // O serviço não avisa a cada pacote de voz: a barra anda sozinha.
            desenho::animar_medidor(ui.ctx());
            barra_de_voz(ui, estado.voz);
            if !microfone_ligado {
                nota(ui, "O microfone está no mudo: a barra fica parada.");
            }
        }
        mudou
    }

    /// Pelo Bluetooth: a chave que manda o som do PC ao alto-falante do
    /// controle, com o volume. Diz se algo mudou.
    fn cartao_do_som_do_pc(&mut self, ui: &mut Ui, estado: &Estado) -> bool {
        let mut mudou = false;
        cartao(ui, "Som do PC no controle", |ui| {
            if !crate::sistema::TEM_SOM_DO_PC {
                ui.label("Por enquanto, só no Windows.");
                return;
            }
            let som = &mut self.desejado.som_do_pc;
            mudou |= desenho::linha_com_chave(
                ui,
                "Tocar o som do PC no controle",
                "O alto-falante do controle toca o que sai na saída de som padrão do Windows. \
                 O som continua saindo também no PC.",
                &mut som.ligado,
            );
            ui.add_space(6.0);
            match &estado.som_do_pc {
                SituacaoDoSom::Desligado => etiqueta(ui, "Desligado", None),
                SituacaoDoSom::Silencio => etiqueta(ui, "Ligado, esperando som do PC", None),
                SituacaoDoSom::Tocando => etiqueta(ui, "Tocando", Some(tema::VERDE)),
                SituacaoDoSom::Falhou(motivo) => {
                    etiqueta(ui, "Não funcionou", Some(COR_DO_MUDO));
                    nota(ui, motivo);
                }
            }
            mudou |= desenho::deslizante(
                ui,
                egui::Slider::new(&mut som.volume, 0..=VOLUME_MAXIMO),
                "volume",
            )
            .changed();
            nota(
                ui,
                "O controle não aparece como saída de som no Windows: é o aplicativo que copia \
                 o som para ele, com um pequeno atraso.",
            );
        });
        mudou
    }

    /// Pelo cabo, o controle é uma placa de som do sistema: para onde vai o
    /// som e os volumes. Diz se algo mudou.
    fn cartao_da_saida_de_som(&mut self, ui: &mut Ui) -> bool {
        let mut mudou = false;
        cartao(ui, "Saída de som", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (saida, nome) in [
                    (SaidaDeAudio::Fone, "Fone"),
                    (SaidaDeAudio::AltoFalante, "Alto-falante"),
                    (SaidaDeAudio::FoneEAltoFalante, "Os dois"),
                    (SaidaDeAudio::FoneMono, "Fone mono"),
                ] {
                    mudou |= ui
                        .selectable_value(&mut self.audio.saida, saida, nome)
                        .changed();
                }
            });
            mudou |= desenho::deslizante(
                ui,
                egui::Slider::new(&mut self.audio.volume_do_alto_falante, 0..=255),
                "volume do alto-falante",
            )
            .changed();
            mudou |= desenho::deslizante(
                ui,
                egui::Slider::new(&mut self.audio.volume_do_fone, 0..=127),
                "volume do fone",
            )
            .changed();
            nota(
                ui,
                "O alto-falante toca só o canal direito do som que o sistema manda ao controle.",
            );
        });
        if mudou {
            self.desejado.audio = Some(self.audio);
        }
        mudou
    }

    /// Aparência: de que distância a janela é usada, e as cores.
    pub(super) fn pagina_temas(&mut self, ui: &mut Ui) {
        desenho::cabecalho(
            ui,
            "Aparência",
            "Como você usa o DSR, e as cores do aplicativo.",
        );
        let mut escolhido = None;
        desenho::colunas_ou_empilhadas(ui, 3, 200.0, |coluna, indice| {
            let Some(modo) = Modo::TODOS.get(indice).copied() else {
                return;
            };
            let resposta = desenho::botao_grande(
                coluna,
                None,
                modo.nome(),
                modo.descricao(),
                self.modo == modo,
                76.0,
            );
            if resposta.clicked() {
                escolhido = Some(modo);
            }
        });
        if let Some(modo) = escolhido.filter(|modo| *modo != self.modo) {
            self.modo = modo;

            // Na demonstração a escolha vale só até fechar.
            self.aviso_do_modo = if self.demonstracao {
                None
            } else {
                preferencias::escolher_modo(modo).err()
            };
            ui.ctx().request_repaint();
        }
        if let Some(aviso) = &self.aviso_do_modo {
            ui.colored_label(tema::AMBAR, format!("Não deu para guardar: {aviso}"));
        }
        nota(
            ui,
            "O modo muda o tamanho de tudo. As cores abaixo são só do aplicativo: a luz do \
             controle se escolhe em Luz.",
        );
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        let p = tema::paleta(ui);
        ui.label(
            RichText::new("Cores do aplicativo")
                .strong()
                .size(17.0)
                .color(p.texto),
        );
        nota(
            ui,
            "\"Seguir o sistema\" troca sozinho entre claro e escuro.",
        );
        let por_linha = if ui.available_width() >= 620.0 { 3 } else { 2 };
        for linha in Tema::TODOS.chunks(por_linha) {
            ui.columns(por_linha, |colunas| {
                for (coluna, tema_da_linha) in colunas.iter_mut().zip(linha) {
                    if desenho::cartao_de_tema(coluna, *tema_da_linha, self.tema == *tema_da_linha)
                        .clicked()
                    {
                        self.tema = *tema_da_linha;
                        tema::aplicar(coluna.ctx(), self.tema);
                    }
                }
            });
            ui.add_space(6.0);
        }
    }

    /// Jogar: o que o jogo reconhece, por onde o controle chega até ele e
    /// como desfazer. Nenhum driver liga sozinho: o padrão é o controle real.
    pub(super) fn pagina_jogar(&mut self, ui: &mut Ui, estado: &Estado) {
        desenho::cabecalho(
            ui,
            "Jogar",
            "O que o jogo deve reconhecer? O controle de verdade continua ligado ao computador.",
        );
        conectado(ui, estado);
        let antes = self.desejado.para_jogos;
        let mut destino = None;
        desenho::colunas_ou_empilhadas(ui, 2, MENOR_COLUNA, |coluna, indice| {
            if indice == 0 {
                coluna.spacing_mut().item_spacing.y = desenho::VAO_ENTRE_CARTOES;
                for tipo in ParaJogos::TODOS {
                    let (titulo, detalhe) = match tipo {
                        ParaJogos::Nenhum => (
                            "Controle real",
                            "Para o jogo que já reconhece o DualSense. Nada é instalado nem \
                             escondido.",
                        ),
                        ParaJogos::Xbox360 => (
                            "Controle de Xbox",
                            "Para o jogo que só entende controle de Xbox. A vibração do jogo \
                             chega ao DualSense.",
                        ),
                        ParaJogos::DualSense => (
                            "DualSense de cabo",
                            "Para o jogo que conhece o DualSense: luz, gatilhos e vibração.",
                        ),
                    };
                    let resposta =
                        desenho::botao_grande(coluna, None, titulo, detalhe, antes == tipo, 80.0);
                    if antes == tipo {
                        self.foco_inicial(&resposta);
                    }
                    if resposta.clicked() {
                        self.desejado.para_jogos = tipo;
                    }
                }
                if desenho::botao_grande(
                    coluna,
                    Some(Pagina::Controle.icone()),
                    "Testar controle",
                    Pagina::Controle.descricao(),
                    false,
                    64.0,
                )
                .clicked()
                {
                    destino = Some(Pagina::Controle);
                }
            } else {
                self.caminho_do_sinal(coluna, estado);
            }
        });
        if self.desejado.para_jogos != antes {
            self.aplicar();
        }
        if let Some(pagina) = destino {
            self.ir_para(ui.ctx(), pagina);
        }
    }

    /// O caminho do controle até o jogo, passo a passo, com o que falta e
    /// como desfazer.
    fn caminho_do_sinal(&self, ui: &mut Ui, estado: &Estado) {
        let p = tema::paleta(ui);
        let escolha = self.desejado.para_jogos;
        let passo = |ui: &mut Ui, numero: &str, titulo: &str, detalhe: &str| {
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(numero).strong().color(p.destaque));
                ui.vertical(|ui| {
                    ui.label(RichText::new(titulo).strong().color(p.texto));
                    if !detalhe.is_empty() {
                        nota(ui, detalhe);
                    }
                });
            });
        };
        cartao(ui, "Caminho do sinal", |ui| {
            let fisico = match &estado.conexao {
                Conexao::Conectado(aparelho) if aparelho.imaginario => {
                    "Controle de mentira (demonstração)".to_owned()
                }
                Conexao::Conectado(aparelho) => {
                    format!("Ligado por {}", nome_do_transporte(aparelho.transporte))
                }
                Conexao::Procurando => "Desconectado: o DSR está procurando".to_owned(),
                Conexao::SemHid(_) => "O sistema não deixou falar com controles".to_owned(),
            };
            passo(ui, "1", "DualSense de verdade", &fisico);
            if escolha == ParaJogos::Nenhum {
                passo(
                    ui,
                    "2",
                    "Ligação direta",
                    "O DSR não fica no meio do caminho.",
                );
            } else {
                passo(
                    ui,
                    "2",
                    "DSR · ponte para um controle virtual",
                    "Pelo usbip-win2. O HidHide esconde o controle de verdade dos jogos.",
                );
                let situacao = &estado.controle_para_jogos;
                let cor = match situacao {
                    SituacaoDoVirtual::Falhou(_) => Some(tema::AMBAR),
                    SituacaoDoVirtual::Ligado(_) => Some(tema::VERDE),
                    _ => None,
                };
                etiqueta(ui, &situacao.to_string(), cor);
            }
            let visto = match escolha {
                ParaJogos::Nenhum => "O DualSense como o sistema o mostra",
                ParaJogos::Xbox360 => "Um controle de Xbox 360 com fio",
                ParaJogos::DualSense => "Um DualSense de cabo",
            };
            passo(ui, "3", "O jogo vê", visto);
            ui.add_space(6.0);
            match escolha {
                ParaJogos::Nenhum => nota(
                    ui,
                    "Muitos jogos só entendem controle de Xbox: se o jogo não reagir, escolha \
                     Controle de Xbox.",
                ),
                ParaJogos::Xbox360 => {
                    nota(ui, "O botão PS vira o botão Xbox, também para a Game Bar.")
                }
                ParaJogos::DualSense => nota(
                    ui,
                    "O som e a háptica que os jogos mandam ainda não chegam ao controle.",
                ),
            }
            if let Err(falta) = controle_virtual::ferramentas_instaladas() {
                ui.colored_label(
                    tema::AMBAR,
                    format!(
                        "O controle virtual precisa do usbip-win2 e do HidHide instalados, \
                         drivers de outros projetos, já assinados. Agora: {falta}. O DSR não \
                         instala nenhum dos dois."
                    ),
                );
            }
            nota(
                ui,
                "Experimental, só pelo Bluetooth. O usbip-win2 já deu tela azul em algumas \
                 máquinas.",
            );
            if escolha != ParaJogos::Nenhum {
                nota(
                    ui,
                    "Para desfazer, escolha Controle real: o virtual some e o controle de \
                     verdade volta a aparecer para os jogos. Se aparecerem dois controles no \
                     jogo, faça isso e escolha de novo.",
                );
            }
        });
    }

    pub(super) fn pagina_configuracoes(&mut self, ui: &mut Ui) {
        desenho::cabecalho(
            ui,
            "Configurações",
            "Como o aplicativo convive com o sistema.",
        );
        cartao(ui, "", |ui| {
            if desenho::linha_com_chave(
                ui,
                "Começar com o sistema",
                "Ao entrar no sistema, o aplicativo abre sozinho, escondido na bandeja.",
                &mut self.com_o_sistema,
            ) {
                self.trocar_o_inicio();
            }
            if let Some(aviso) = &self.aviso_do_inicio {
                ui.colored_label(tema::AMBAR, format!("Não deu para mudar: {aviso}"));
            }
            if self.demonstracao {
                ui.add_space(8.0);
                nota(
                    ui,
                    "No modo demonstração o sistema não é tocado: a chave só muda aqui.",
                );
            }
        });
        ui.add_space(12.0);
        let para_jogos = match self.desejado.para_jogos {
            ParaJogos::Nenhum => "Os jogos veem o controle real".to_owned(),
            outro => format!("Experimental · os jogos veem: {}", outro.nome()),
        };
        if desenho::botao_grande(
            ui,
            Some(Pagina::Jogar.icone()),
            "Controle para os jogos",
            &para_jogos,
            false,
            68.0,
        )
        .clicked()
        {
            self.ir_para(ui.ctx(), Pagina::Jogar);
        }
        if desenho::botao_grande(
            ui,
            Some(Pagina::Temas.icone()),
            "Aparência",
            Pagina::Temas.descricao(),
            false,
            68.0,
        )
        .clicked()
        {
            self.ir_para(ui.ctx(), Pagina::Temas);
        }
        ui.add_space(12.0);
        cartao(ui, "Bandeja", |ui| {
            if self.aviso_da_bandeja.is_some() {
                ui.label(
                    "A bandeja não abriu neste sistema: a janela fica sempre à vista e fechar \
                     encerra o aplicativo.",
                );
                return;
            }
            if desenho::linha_com_chave(
                ui,
                "Manter na bandeja ao fechar",
                "Fechar a janela deixa o aplicativo na bandeja, cuidando do controle; um clique \
                 no ícone traz a janela de volta. Desligada, fechar a janela encerra o \
                 aplicativo.",
                &mut self.manter_na_bandeja,
            ) {
                self.trocar_a_bandeja();
            }
            if let Some(aviso) = &self.aviso_da_escolha_da_bandeja {
                ui.colored_label(tema::AMBAR, format!("Não deu para guardar: {aviso}"));
            }
            ui.add_space(8.0);
            nota(
                ui,
                if self.demonstracao {
                    "No modo demonstração a escolha não é guardada: vale só até fechar."
                } else {
                    "Com a chave ligada, para encerrar de vez use \"Sair\" no menu do ícone \
                     (botão direito)."
                },
            );
        });
        ui.add_space(12.0);
        cartao(ui, "Ajustes guardados", |ui| {
            ui.label(
                "Luz, LEDs, gatilhos, touchpad, áudio e tema ficam guardados: ao abrir de \
                 novo, voltam como estavam, e o controle recebe tudo a cada conexão.",
            );
            if let Some(aviso) = &self.aviso_dos_ajustes {
                ui.colored_label(tema::AMBAR, aviso);
            }
            ui.add_space(8.0);
            if self.demonstracao {
                nota(
                    ui,
                    "No modo demonstração nada é lido nem guardado: tudo vale só até fechar.",
                );
            } else if let Ok(pasta) = inicio::pasta_de_configuracao() {
                nota(
                    ui,
                    &format!(
                        "Arquivo: {}",
                        pasta.join(crate::guardados::ARQUIVO).display()
                    ),
                );
            }
        });
    }

    /// Guarda a escolha da chave "Manter na bandeja ao fechar". Na
    /// demonstração, a escolha vale só até fechar.
    fn trocar_a_bandeja(&mut self) {
        if self.demonstracao {
            return;
        }
        self.aviso_da_escolha_da_bandeja =
            preferencias::escolher_manter_na_bandeja(self.manter_na_bandeja).err();
    }

    /// Leva ao sistema a escolha da chave "Começar com o sistema" e mostra o
    /// que ficou valendo de fato.
    fn trocar_o_inicio(&mut self) {
        if self.demonstracao {
            return;
        }
        let escolha = inicio::escolher(self.com_o_sistema);
        let agora = inicio::ligado();
        self.aviso_do_inicio = escolha.err().or_else(|| agora.as_ref().err().cloned());
        if let Ok(ligado) = agora {
            self.com_o_sistema = ligado;
        }
    }

    pub(super) fn pagina_sobre(&mut self, ui: &mut Ui) {
        desenho::cabecalho(
            ui,
            "Sobre",
            "O que já funciona, o que é experimental e o que vem por aí.",
        );
        let lista = |ui: &mut Ui, itens: &[&str]| {
            for item in itens {
                ui.label(format!("•  {item}"));
            }
        };
        cartao(ui, "Já funciona", |ui| {
            lista(
                ui,
                &[
                    "Touchpad como mouse do computador.",
                    "Luz, LEDs de jogador e gatilhos adaptáveis.",
                    "Sensores ao vivo, bateria e teste de vibração.",
                    "Áudio do controle e, no Windows, o som do PC no alto-falante dele.",
                    "Uso do sofá: direcional, xis, ○, △ e □ navegam pela janela.",
                ],
            );
        });
        ui.add_space(12.0);
        cartao(ui, "Experimental", |ui| {
            lista(
                ui,
                &[
                    "Controle virtual para os jogos (Xbox ou DualSense de cabo): só no \
                     Windows, só pelo Bluetooth, e precisa do usbip-win2 e do HidHide. Fica \
                     em Jogar.",
                    "Teclado na TV, no Laboratório.",
                ],
            );
        });
        ui.add_space(12.0);
        cartao(ui, "Em breve", |ui| {
            lista(
                ui,
                &[
                    "Som e háptica dos jogos pelo Bluetooth.",
                    "Perfis por jogo e atalho no controle para ligar o mouse.",
                    "Menu rápido por cima do jogo.",
                ],
            );
        });
        ui.add_space(12.0);
        cartao(ui, "Modo demonstração", |ui| {
            ui.label(
                "Para ver a interface sem controle, abra com a opção --demonstracao: um \
                 controle imaginário aperta as teclas sozinho, e nada do sistema é tocado.",
            );
        });
        ui.add_space(12.0);
        if desenho::botao_grande(
            ui,
            Some(Pagina::Laboratorio.icone()),
            "Laboratório",
            Pagina::Laboratorio.descricao(),
            false,
            64.0,
        )
        .clicked()
        {
            self.ir_para(ui.ctx(), Pagina::Laboratorio);
        }
        ui.add_space(12.0);
        nota(ui, &format!("DSR {}", env!("CARGO_PKG_VERSION")));
    }
}
