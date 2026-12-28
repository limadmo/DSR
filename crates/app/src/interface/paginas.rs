//! O conteúdo de cada página.

use std::time::Duration;

use eframe::egui::{self, Color32, CursorIcon, Response, RichText, Sense, Stroke, Ui, vec2};

use ds_nucleo::Transporte;
use ds_nucleo::saida::{Cor, SaidaDeAudio};
use ds_nucleo::toque::{SENSIBILIDADE_MAXIMA, SENSIBILIDADE_MINIMA};

use super::{Aplicativo, QUADRO_DA_ANIMACAO, nome_do_estado_da_bateria};
use crate::canal::ParaOResidente;
use crate::controle_virtual::{self, ParaJogos, Situacao as SituacaoDoVirtual};
use crate::desenho::{self, Cena, cartao, etiqueta, nota};
use crate::dualsense::COR_DO_MUDO;
use crate::gatilhos::TipoDeEfeito;
use crate::icones::Icone;
use crate::idioma::{self, Idioma, com, t};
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

/// Cores prontas da barra de luz, com o nome no idioma em uso.
fn cores_prontas() -> [(&'static str, [u8; 3]); 8] {
    let t = t();
    [
        (t.cor_azul, [0, 90, 255]),
        (t.cor_ciano, [0, 210, 230]),
        (t.cor_verde, [0, 220, 80]),
        (t.cor_amarelo, [255, 200, 0]),
        (t.cor_laranja, [255, 110, 0]),
        (t.cor_vermelho, [255, 20, 40]),
        (t.cor_rosa, [255, 60, 200]),
        (t.cor_roxo, [140, 50, 255]),
    ]
}

/// Mostra o aviso de "sem controle" e diz se há controle conectado.
fn conectado(ui: &mut Ui, estado: &Estado) -> bool {
    let t = t();
    match &estado.conexao {
        Conexao::Conectado(_) => true,
        Conexao::Procurando => {
            cartao(ui, "", |ui| {
                ui.horizontal(|ui| {
                    desenho::girador(ui);
                    ui.label(RichText::new(t.procurando_o_dualsense).strong().size(17.0));
                });
                nota(ui, t.como_ligar_o_controle);
                if let Some(erro) = &estado.ultimo_erro {
                    ui.colored_label(tema::AMBAR, com(t.ultimo_problema, &[erro]));
                }
            });
            ui.add_space(12.0);
            false
        }
        Conexao::SemHid(erro) => {
            cartao(ui, t.sistema_nao_deixou, |ui| {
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
        nota(ui, t().esperando_a_voz);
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

/// Os jogos comuns ficam sem os botões do controle que está ligado?
fn sem_os_botoes(escolha: ParaJogos, estado: &Estado) -> bool {
    let transporte = match &estado.conexao {
        Conexao::Conectado(aparelho) if !aparelho.imaginario => Some(aparelho.transporte),
        _ => None,
    };
    controle_virtual::jogos_sem_os_botoes(
        escolha,
        transporte,
        controle_virtual::SO_ENTENDE_O_SIMPLES,
    )
}

impl Aplicativo {
    /// A central do controle: por onde se começa, com "Usar o PC" em foco.
    pub(super) fn pagina_inicio(&mut self, ui: &mut Ui, estado: &Estado) {
        let t = t();
        desenho::cabecalho(ui, t.tela_inicio, "");
        conectado(ui, estado);
        if let Some(aviso) = &self.aviso_da_bandeja {
            ui.colored_label(tema::AMBAR, com(t.sem_icone_na_bandeja, &[aviso]));
        }
        // No alto: no fim da página o aviso ficava atrás da barra de baixo.
        let sem_botoes = sem_os_botoes(self.desejado.para_jogos, estado);
        if sem_botoes {
            ui.colored_label(tema::AMBAR, t.jogos_sem_os_botoes);
        }

        self.mapa_do_controle(ui, estado);
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        let cor_da_luz = self.cor_da_luz(ui, estado);
        self.resumo(ui, estado, cor_da_luz);
        if sem_botoes {
            return;
        }
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        let para_jogos = match self.desejado.para_jogos {
            ParaJogos::Nenhum => t.jogos_veem_o_real.to_owned(),
            outro => com(t.jogos_veem, &[&outro.nome()]),
        };
        nota(ui, &para_jogos);
    }

    /// O controle, parado, mostrando o que está apertado.
    fn mapa_do_controle(&mut self, ui: &mut Ui, estado: &Estado) {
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
                largura_maxima: 520.0,
                // Aqui as teclas navegam: o controle não gira atrás delas.
                seguir_teclas: false,
            },
        );
    }

    /// O menu rápido: o que se quer mudar sem procurar, e a saída para quem
    /// ficou sem mouse. Abre com □ de qualquer tela e fecha com □ ou ○.
    pub(super) fn pagina_atalhos(&mut self, ui: &mut Ui, estado: &Estado) {
        let t = t();
        desenho::cabecalho(ui, t.tela_atalhos, t.atalhos_ajuda);
        let mut mudou = false;
        cartao(ui, "", |ui| {
            mudou |= desenho::linha_com_chave(
                ui,
                t.touchpad_como_mouse,
                t.atalhos_mouse_ajuda,
                &mut self.mouse_ligado,
            );
            if let Some(aviso) = &estado.aviso_do_mouse {
                ui.colored_label(tema::AMBAR, aviso);
            }
            ui.add_space(6.0);
            let mut microfone = !self.desejado.microfone_no_mudo;
            if desenho::linha_com_chave(ui, t.microfone_ligado, t.mudo_faz_o_mesmo, &mut microfone)
            {
                self.desejado.microfone_no_mudo = !microfone;
                mudou = true;
            }
        });
        if mudou {
            self.aplicar();
        }
        self.cenas_no_menu(ui);
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        if desenho::botao_grande(ui, None, t.voltar_a_tela_anterior, "", true, 56.0).clicked() {
            self.voltar(ui.ctx());
            return;
        }
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        let janela = self.janela_pelo_controle(ui);
        if let Some(pedido) = janela {
            self.atender_a_janela(ui.ctx(), pedido);
        }
    }

    /// A janela, só com o controle: em tela cheia os botões de fechar e
    /// minimizar do sistema somem, e sem ponteiro não havia como sair.
    fn janela_pelo_controle(&self, ui: &mut Ui) -> Option<PedidoDaJanela> {
        let p = tema::paleta(ui);
        let t = t();
        ui.label(RichText::new(t.janela).strong().size(17.0).color(p.texto));
        let cheia = ui.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let mut pedido = None;
        desenho::colunas_ou_empilhadas(ui, 3, 220.0, |coluna, indice| {
            let (este, titulo, detalhe) = match indice {
                0 if cheia => (
                    PedidoDaJanela::TelaCheia(false),
                    t.sair_da_tela_cheia,
                    t.sair_da_tela_cheia_nota,
                ),
                0 => (
                    PedidoDaJanela::TelaCheia(true),
                    t.tela_cheia,
                    t.tela_cheia_nota,
                ),
                1 => (
                    PedidoDaJanela::Fechar,
                    t.fechar_a_janela,
                    t.fechar_a_janela_nota,
                ),
                _ if self.encerrar_pedido => (
                    PedidoDaJanela::Encerrar,
                    t.encerrar_mesmo,
                    t.encerrar_mesmo_nota,
                ),
                _ => (
                    PedidoDaJanela::Encerrar,
                    t.encerrar_o_dsr,
                    t.encerrar_o_dsr_nota,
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
                self.avisar(ctx, t().encerrar_confirmar);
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
        let t = t();
        desenho::cabecalho_com_lado(ui, t.tela_controle, t.testar_ajuda, |ui| {
            let Some(aparelho) = aparelho else {
                return;
            };
            // Da direita para a esquerda: etiquetas e nome.
            ui.spacing_mut().item_spacing.x = 8.0;
            if let Some(firmware) = aparelho.firmware {
                etiqueta(ui, &format!("Firmware 0x{firmware:08X}"), None);
            }
            if aparelho.imaginario {
                etiqueta(ui, t.demonstracao, Some(tema::AMBAR));
            } else {
                etiqueta(
                    ui,
                    nome_do_transporte(aparelho.transporte),
                    Some(tema::destaque(ui)),
                );
            }
            ui.label(RichText::new(aparelho.nome).size(18.0).strong());
        });
        let ligado = conectado(ui, estado);
        let agora = ui.input(|i| i.time);
        let p = tema::paleta(ui);
        if let Some(aviso) = &self.aviso_da_bandeja {
            ui.colored_label(tema::AMBAR, com(t.sem_icone_na_bandeja, &[aviso]));
        }

        // O movimento, ao vivo: o gráfico e a inclinação andam sozinhos, porque
        // o serviço não avisa a cada leitura dos sensores. Com o controle
        // sendo mexido, cada quadro conta.
        let movimento = estado.movimento.filter(|_| estado.entrada.is_some());
        let zerando = movimento.is_some_and(|m| m.zerando);
        if let Some(movimento) = movimento {
            self.historico_dos_sensores
                .guardar(agora, movimento.leitura, JANELA_DO_GRAFICO);
            if movimento.leitura.em_movimento() {
                desenho::animar_ao_vivo(ui.ctx());
            } else {
                desenho::animar_medidor(ui.ctx());
            }
        } else {
            self.historico_dos_sensores.limpar();
        }

        // O controle em 3D, solto no fundo: gira até a tecla apertada e
        // inclina junto com o de verdade.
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
                inclinacao: movimento.map_or([0.0; 2], |m| m.inclinacao),
                tremor,
                lado_do_tremor: self.lado_da_vibracao,
                largura_maxima: 640.0,
                seguir_teclas: true,
            },
        );

        // Embaixo do desenho, numa linha só: a inclinação e o Zerar à esquerda,
        // a vibração de teste à direita. A tecla apertada aparece no próprio
        // 3D. A linha de fora limita a altura; sem ela, a de dentro ocuparia o
        // resto da página.
        ui.horizontal(|ui| {
            if let Some(movimento) = movimento {
                let [frente, lados] = movimento.inclinacao.map(f32::to_degrees);
                for (nome, angulo) in [(t.inclinacao_frente, frente), (t.inclinacao_lados, lados)] {
                    // Sem "-0°": perto de zero, é zero.
                    let angulo = if angulo.abs() < 0.5 { 0.0 } else { angulo };
                    ui.label(RichText::new(nome).color(p.texto_fraco));
                    ui.label(
                        RichText::new(format!("{angulo:>+4.0}°"))
                            .monospace()
                            .size(18.0)
                            .color(p.texto),
                    );
                    ui.add_space(10.0);
                }
            }
            let rotulo = if zerando { t.zerando } else { t.zerar };
            if ui
                .add_enabled(movimento.is_some() && !zerando, egui::Button::new(rotulo))
                .on_hover_text(t.zerar_ajuda)
                .clicked()
            {
                self.ligacao.enviar(ParaOResidente::ZerarSensores);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (rotulo, esquerdo, direito, lado) in [
                    (t.os_dois, ESQUERDO_NO_TESTE, DIREITO_NO_TESTE, 0.0),
                    (t.lado_direito, 0, DIREITO_NO_TESTE, 1.0),
                    (t.lado_esquerdo, ESQUERDO_NO_TESTE, 0, -1.0),
                ] {
                    if ui
                        .add_enabled(ligado, egui::Button::new(rotulo))
                        .on_hover_text(t.vibrar_ajuda)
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
                ui.label(RichText::new(t.vibrar).small().color(p.texto_fraco));
            });
        });

        if zerando {
            nota(ui, t.deixe_parado);
        }
        if let Some(movimento) = movimento {
            let calibrado =
                matches!(&estado.conexao, Conexao::Conectado(a) if a.calibrado || a.imaginario);
            if !calibrado {
                nota(ui, t.sem_calibracao);
            }
            ui.add_space(12.0);
            self.graficos_do_movimento(ui, movimento.leitura, agora);
        }

        ui.add_space(16.0);
        self.resumo(ui, estado, cor_da_luz);
    }

    /// Giroscópio e acelerômetro ao vivo, lado a lado quando a janela dá.
    fn graficos_do_movimento(&self, ui: &mut Ui, leitura: Leitura, agora: f64) {
        let pontos = |eixos: fn(&Leitura) -> [f32; 3]| -> Vec<(f64, [f32; 3])> {
            self.historico_dos_sensores
                .amostras()
                .map(|(quando, l)| (*quando, eixos(l)))
                .collect()
        };
        let giros = pontos(|l| l.giro);
        let aceleracoes = pontos(|l| l.aceleracao);
        let t = t();
        desenho::colunas_ou_empilhadas(ui, 2, MENOR_COLUNA, |coluna, indice| {
            if indice == 0 {
                cartao(coluna, t.giroscopio, |ui| {
                    nota(ui, t.giroscopio_ajuda);
                    desenho::valores_dos_eixos(ui, ["X", "Y", "Z"], leitura.giro, 4, 1, "°/s");
                    desenho::grafico(ui, &giros, agora, JANELA_DO_GRAFICO, 45.0, "°/s");
                });
            } else {
                cartao(coluna, t.acelerometro, |ui| {
                    nota(
                        ui,
                        &com(t.acelerometro_ajuda, &[&format!("{:.2}", leitura.forca())]),
                    );
                    desenho::valores_dos_eixos(ui, ["X", "Y", "Z"], leitura.aceleracao, 1, 2, "g");
                    desenho::grafico(ui, &aceleracoes, agora, JANELA_DO_GRAFICO, 1.0, "g");
                });
            }
        });
    }

    /// Faixa de cartões com o que está valendo agora. Só mostra: cada ajuste
    /// se muda na tela dele.
    fn resumo(&mut self, ui: &mut Ui, estado: &Estado, cor_da_luz: Color32) {
        let p = tema::paleta(ui);
        let t = t();
        let luz = self.desejado.luz;
        let gatilhos = self.gatilhos;
        let mouse = self.mouse_ligado;
        let bateria = estado
            .entrada
            .as_ref()
            .map(|entrada| (entrada.bateria.percentual.min(100), entrada.bateria.estado));
        let valor = |texto: &str| RichText::new(texto).size(16.0).strong().color(p.texto);
        let detalhe = |texto: &str| RichText::new(texto).small().color(p.texto_fraco);
        desenho::faixa_de_resumo(ui, 4, |ui, indice, largura| match indice {
            0 => {
                desenho::cartao_de_resumo(ui, largura, Icone::Luz, t.tela_luz, false, |ui| {
                    ui.horizontal(|ui| {
                        desenho::bolinha(ui, cor_da_luz);
                        ui.label(valor(luz.efeito.nome()));
                    });
                    ui.label(detalhe(&com(t.brilho_de, &[&luz.brilho])));
                });
            }
            1 => {
                let titulo = t.tela_gatilhos;
                desenho::cartao_de_resumo(ui, largura, Icone::Gatilhos, titulo, false, |ui| {
                    for (nome, escolha) in [("L2", gatilhos[0]), ("R2", gatilhos[1])] {
                        ui.horizontal(|ui| {
                            ui.label(detalhe(nome));
                            ui.label(valor(escolha.tipo.nome()).size(14.5));
                        });
                    }
                });
            }
            2 => {
                desenho::cartao_de_resumo(ui, largura, Icone::Touchpad, t.mouse, false, |ui| {
                    ui.horizontal(|ui| {
                        desenho::bolinha(ui, if mouse { tema::VERDE } else { p.borda });
                        ui.label(valor(if mouse {
                            t.mouse_ligado
                        } else {
                            t.mouse_desligado
                        }));
                    });
                    ui.label(detalhe(if mouse {
                        t.um_dedo_move
                    } else {
                        t.ligue_na_tela_touchpad
                    }));
                });
            }
            _ => {
                // A bateria não tem aba: o cartão só mostra.
                desenho::cartao_de_resumo(ui, largura, Icone::Controle, t.bateria, false, |ui| {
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
                        ui.label(detalhe(t.sem_controle));
                    }
                });
            }
        });
    }

    pub(super) fn pagina_luz(&mut self, ui: &mut Ui, estado: &Estado) {
        let padrao = Desejado::PADRAO;
        let no_padrao = self.desejado.luz == padrao.luz
            && self.desejado.leds_de_jogador == padrao.leds_de_jogador;
        let mut mudou = false;
        let t = t();
        desenho::cabecalho_com_lado(ui, t.tela_luz, t.luz_ajuda, |ui| {
            if ui
                .add_enabled(!no_padrao, egui::Button::new(t.restaurar_o_padrao))
                .on_hover_text(t.luz_restaurar_ajuda)
                .clicked()
            {
                self.desejado.luz = padrao.luz;
                self.desejado.leds_de_jogador = padrao.leds_de_jogador;
                mudou = true;
            }
        });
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
        cartao(ui, t.cor, |ui| {
            let mut rgb = [luz.cor.vermelho, luz.cor.verde, luz.cor.azul];
            ui.horizontal_wrapped(|ui| {
                for (nome, pronta) in cores_prontas() {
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
                    .layout_no_wrap(t.outra_cor.to_owned(), fonte, Color32::WHITE)
                    .size()
                    .x;
                let grupo = 8.0 + rotulo + 2.0 * ui.spacing().item_spacing.x + 48.0;
                if ui.available_size_before_wrap().x < grupo {
                    ui.end_row();
                } else {
                    ui.add_space(8.0);
                }
                ui.horizontal(|ui| {
                    ui.label(t.outra_cor);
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

        cartao(ui, t.efeito, |ui| {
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
                t.brilho,
            )
            .changed();
            mudou |= ui
                .add_enabled_ui(luz.efeito.animado(), |ui| {
                    desenho::deslizante(
                        ui,
                        egui::Slider::new(&mut luz.velocidade, 1..=10),
                        t.velocidade,
                    )
                })
                .inner
                .changed();
            nota(
                ui,
                match luz.efeito {
                    EfeitoDeLuz::Fixa => t.luz_fixa_nota,
                    EfeitoDeLuz::Respirar => t.luz_respirar_nota,
                    EfeitoDeLuz::ArcoIris => t.luz_arco_iris_nota,
                    EfeitoDeLuz::Bateria => t.luz_bateria_nota,
                },
            );
        });
        ui.add_space(12.0);

        cartao(ui, t.leds_de_jogador, |ui| {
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
                let jogador = |numero: u8| com(t.jogador_n, &[&numero]);
                for (rotulo, leds) in [
                    (jogador(1), 0b0_0100),
                    (jogador(2), 0b0_1010),
                    (jogador(3), 0b1_0101),
                    (jogador(4), 0b1_1011),
                    (t.leds_apagados.to_owned(), 0),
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
        // O mesmo botão da Luz, no mesmo lugar: restaura o que vem de fábrica,
        // os dois gatilhos soltos.
        let no_padrao = self
            .gatilhos
            .iter()
            .all(|escolha| escolha.tipo == TipoDeEfeito::Livre);
        let mut mudou = false;
        let t = t();
        desenho::cabecalho_com_lado(ui, t.tela_gatilhos, t.gatilhos_ajuda, |ui| {
            if ui
                .add_enabled(!no_padrao, egui::Button::new(t.restaurar_o_padrao))
                .on_hover_text(t.gatilhos_restaurar_ajuda)
                .clicked()
            {
                for escolha in &mut self.gatilhos {
                    escolha.tipo = TipoDeEfeito::Livre;
                }
                mudou = true;
            }
        });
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
                    TipoDeEfeito::Livre => nota(ui, t.sem_resistencia),
                    TipoDeEfeito::Resistencia => {
                        deslizante(ui, &mut escolha.posicao, 0..=9, t.comeca_na_zona);
                        deslizante(ui, &mut escolha.forca, 1..=8, t.forca);
                    }
                    TipoDeEfeito::Arma => {
                        deslizante(ui, &mut escolha.inicio, 2..=7, t.comeca_na_zona);
                        let minimo = escolha.inicio.saturating_add(1);
                        deslizante(ui, &mut escolha.fim, minimo..=8, t.cede_na_zona);
                        deslizante(ui, &mut escolha.forca, 1..=8, t.forca);
                    }
                    TipoDeEfeito::Vibracao => {
                        deslizante(ui, &mut escolha.posicao, 0..=9, t.comeca_na_zona);
                        deslizante(ui, &mut escolha.amplitude, 1..=8, t.amplitude);
                        deslizante(ui, &mut escolha.frequencia, 1..=255, t.hertz);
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
                    nota(ui, &com(t.curso_agora, &[&(u32::from(curso) * 100 / 255)]));
                }
            });
        });
        if mudou {
            let [esquerdo, direito] = self.gatilhos;
            self.desejado.gatilho_esquerdo = esquerdo.efeito();
            self.desejado.gatilho_direito = direito.efeito();
            self.aplicar();
        }
    }

    pub(super) fn pagina_touchpad(&mut self, ui: &mut Ui, estado: &Estado) {
        let t = t();
        desenho::cabecalho(ui, t.tela_touchpad, t.touchpad_ajuda);
        let mut mudou = false;
        let imaginario = matches!(&estado.conexao, Conexao::Conectado(a) if a.imaginario);
        // Sem controle, o aviso diz o que falta. Os ajustes seguem à mão: valem
        // quando o controle voltar.
        conectado(ui, estado);

        cartao(ui, "", |ui| {
            mudou |= desenho::linha_com_chave(
                ui,
                t.touchpad_como_mouse,
                t.touchpad_vale,
                &mut self.mouse_ligado,
            );
            if imaginario {
                nota(ui, t.touchpad_demo_ponteiro);
            }
            if let Some(aviso) = &estado.aviso_do_mouse {
                ui.colored_label(tema::AMBAR, aviso);
            }
        });
        ui.add_space(12.0);

        cartao(ui, t.ao_vivo, |ui| {
            let clicado = estado.entrada.as_ref().is_some_and(|e| e.botoes.touchpad());
            desenho::touchpad(ui, &self.rastros, clicado, 560.0);
            if estado.entrada.is_none() {
                nota(ui, t.sem_controle_conectado);
            } else if imaginario {
                nota(ui, t.touchpad_demo_dedos);
            } else {
                nota(ui, t.touchpad_teste);
            }
        });
        ui.add_space(12.0);

        desenho::colunas_ou_empilhadas(ui, 2, MENOR_COLUNA, |coluna, indice| {
            if indice == 0 {
                cartao(coluna, t.ajustes, |ui| {
                    let ajustes = &mut self.ajustes_do_mouse;
                    mudou |= desenho::deslizante(
                        ui,
                        egui::Slider::new(
                            &mut ajustes.sensibilidade,
                            SENSIBILIDADE_MINIMA..=SENSIBILIDADE_MAXIMA,
                        )
                        .suffix("%"),
                        t.sensibilidade,
                    )
                    .changed();
                    mudou |= ui
                        .checkbox(&mut ajustes.aceleracao, t.mouse_aceleracao)
                        .changed();
                    mudou |= ui
                        .checkbox(&mut ajustes.rolagem_com_dois_dedos, t.mouse_dois_dedos)
                        .changed();
                    mudou |= ui
                        .checkbox(&mut ajustes.inverter_rolagem, t.mouse_invertida)
                        .changed();
                    mudou |= ui
                        .checkbox(&mut ajustes.toque_para_clicar, t.mouse_toque)
                        .changed();
                });
            } else {
                cartao(coluna, t.como_usar, |ui| {
                    for linha in [t.como_usar_1, t.como_usar_2, t.como_usar_3, t.como_usar_4] {
                        ui.label(format!("•  {linha}"));
                    }
                });
            }
        });
        ui.add_space(12.0);
        nota(ui, t.touchpad_sistemas);

        if mudou {
            self.aplicar_mouse();
        }
    }

    pub(super) fn pagina_audio(&mut self, ui: &mut Ui, estado: &Estado) {
        let t = t();
        desenho::cabecalho(ui, t.tela_audio, t.som_ajuda);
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
                            t.fone_conectado
                        } else {
                            t.sem_fone
                        },
                        cor(entrada.fone_conectado),
                    );
                    etiqueta(
                        ui,
                        if entrada.microfone_conectado {
                            t.microfone_externo_conectado
                        } else {
                            t.sem_microfone_externo
                        },
                        cor(entrada.microfone_conectado),
                    );
                });
            });
            ui.add_space(12.0);
        }

        let mut mudou = false;
        cartao(ui, t.microfone, |ui| {
            let mut ligado = !self.desejado.microfone_no_mudo;
            if desenho::linha_com_chave(ui, t.microfone_ligado, t.microfone_ajuda, &mut ligado) {
                self.desejado.microfone_no_mudo = !ligado;
                mudou = true;
            }
            ui.add_space(6.0);
            if ligado {
                etiqueta(ui, t.ligado, Some(tema::VERDE));
            } else {
                etiqueta(ui, t.desligado_no_mudo, Some(COR_DO_MUDO));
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
        let t = t();
        if !crate::sistema::TEM_MEDIDOR_DE_VOZ {
            nota(ui, t.medidor_so_windows);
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
            t.medidor_de_voz,
            t.medidor_ajuda,
            &mut self.desejado.medidor_de_voz,
        );
        if mudou && self.desejado.medidor_de_voz && !antes {
            self.aviso_do_medidor = false;
        }
        if steam_aberta {
            etiqueta(ui, t.steam_aberta, Some(COR_DO_MUDO));
        }
        nota(ui, t.medidor_steam);
        if self.aviso_do_medidor {
            nota(ui, t.medidor_queda);
        }
        if self.desejado.medidor_de_voz {
            ui.add_space(6.0);
            // O serviço não avisa a cada pacote de voz: a barra anda sozinha.
            desenho::animar_medidor(ui.ctx());
            barra_de_voz(ui, estado.voz);
            if !microfone_ligado {
                nota(ui, t.medidor_no_mudo);
            }
        }
        mudou
    }

    /// Pelo Bluetooth: a chave que manda o som do PC ao alto-falante do
    /// controle, com o volume. Diz se algo mudou.
    fn cartao_do_som_do_pc(&mut self, ui: &mut Ui, estado: &Estado) -> bool {
        let mut mudou = false;
        let t = t();
        cartao(ui, t.som_do_pc_titulo, |ui| {
            if !crate::sistema::TEM_SOM_DO_PC {
                ui.label(t.so_no_windows);
                return;
            }
            let som = &mut self.desejado.som_do_pc;
            mudou |=
                desenho::linha_com_chave(ui, t.som_do_pc_chave, t.som_do_pc_ajuda, &mut som.ligado);
            ui.add_space(6.0);
            match &estado.som_do_pc {
                SituacaoDoSom::Desligado => etiqueta(ui, t.desligado, None),
                SituacaoDoSom::Silencio => etiqueta(ui, t.som_esperando, None),
                SituacaoDoSom::Tocando => etiqueta(ui, t.tocando, Some(tema::VERDE)),
                SituacaoDoSom::Falhou(motivo) => {
                    etiqueta(ui, t.nao_funcionou, Some(COR_DO_MUDO));
                    nota(ui, motivo);
                }
            }
            mudou |= desenho::deslizante(
                ui,
                egui::Slider::new(&mut som.volume, 0..=VOLUME_MAXIMO),
                t.volume,
            )
            .changed();
            nota(ui, t.som_do_pc_nota);
        });
        mudou
    }

    /// Pelo cabo, o controle é uma placa de som do sistema: para onde vai o
    /// som e os volumes. Diz se algo mudou.
    fn cartao_da_saida_de_som(&mut self, ui: &mut Ui) -> bool {
        let mut mudou = false;
        let t = t();
        cartao(ui, t.saida_de_som, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (saida, nome) in [
                    (SaidaDeAudio::Fone, t.saida_fone),
                    (SaidaDeAudio::AltoFalante, t.saida_alto_falante),
                    (SaidaDeAudio::FoneEAltoFalante, t.os_dois),
                    (SaidaDeAudio::FoneMono, t.saida_fone_mono),
                ] {
                    mudou |= ui
                        .selectable_value(&mut self.audio.saida, saida, nome)
                        .changed();
                }
            });
            mudou |= desenho::deslizante(
                ui,
                egui::Slider::new(&mut self.audio.volume_do_alto_falante, 0..=255),
                t.volume_do_alto_falante,
            )
            .changed();
            mudou |= desenho::deslizante(
                ui,
                egui::Slider::new(&mut self.audio.volume_do_fone, 0..=127),
                t.volume_do_fone,
            )
            .changed();
            nota(ui, t.saida_nota);
        });
        if mudou {
            self.desejado.audio = Some(self.audio);
        }
        mudou
    }

    /// Aparência: de que distância a janela é usada, e as cores.
    pub(super) fn pagina_temas(&mut self, ui: &mut Ui) {
        let t = t();
        desenho::cabecalho(ui, t.tela_temas, t.aparencia_ajuda);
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
            ui.colored_label(tema::AMBAR, com(t.nao_deu_para_guardar, &[aviso]));
        }
        nota(ui, t.aparencia_nota);
        ui.add_space(desenho::VAO_ENTRE_CARTOES);
        let p = tema::paleta(ui);
        ui.label(
            RichText::new(t.cores_do_aplicativo)
                .strong()
                .size(17.0)
                .color(p.texto),
        );
        nota(ui, t.seguir_nota);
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
        let t = t();
        desenho::cabecalho(ui, t.tela_jogar, t.jogos_ajuda);
        conectado(ui, estado);
        let antes = self.desejado.para_jogos;
        desenho::colunas_ou_empilhadas(ui, 2, MENOR_COLUNA, |coluna, indice| {
            if indice == 0 {
                coluna.spacing_mut().item_spacing.y = desenho::VAO_ENTRE_CARTOES;
                for tipo in ParaJogos::TODOS {
                    let (titulo, detalhe) = match tipo {
                        ParaJogos::Nenhum => (t.controle_real, t.controle_real_nota),
                        ParaJogos::Xbox360 => (t.controle_de_xbox, t.controle_de_xbox_nota),
                        ParaJogos::DualSense => (t.dualsense_de_cabo, t.dualsense_de_cabo_nota),
                    };
                    let resposta =
                        desenho::botao_grande(coluna, None, titulo, detalhe, antes == tipo, 80.0);
                    if antes == tipo {
                        self.foco_inicial(&resposta);
                    }
                    if resposta.clicked() {
                        self.desejado.para_jogos = tipo;
                        // O clique do ponteiro não leva o foco: sem isto, o ✕
                        // do controle desfazia a escolha logo em seguida.
                        resposta.request_focus();
                    }
                }
            } else {
                self.caminho_do_sinal(coluna, estado);
            }
        });
        if self.desejado.para_jogos != antes {
            self.aplicar();
        }
    }

    /// O caminho do controle até o jogo, passo a passo, com o que falta e
    /// como desfazer.
    fn caminho_do_sinal(&self, ui: &mut Ui, estado: &Estado) {
        let t = t();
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
        cartao(ui, t.caminho_do_sinal, |ui| {
            let fisico = match &estado.conexao {
                Conexao::Conectado(aparelho) if aparelho.imaginario => {
                    t.controle_de_mentira.to_owned()
                }
                Conexao::Conectado(aparelho) => {
                    com(t.ligado_por, &[&nome_do_transporte(aparelho.transporte)])
                }
                Conexao::Procurando => t.desconectado_procurando.to_owned(),
                Conexao::SemHid(_) => t.sistema_sem_acesso.to_owned(),
            };
            passo(ui, "1", t.dualsense_de_verdade, &fisico);
            if escolha == ParaJogos::Nenhum {
                passo(ui, "2", t.ligacao_direta, t.ligacao_direta_nota);
            } else {
                passo(ui, "2", t.ponte, t.ponte_nota);
                let situacao = &estado.controle_para_jogos;
                let cor = match situacao {
                    SituacaoDoVirtual::Falhou(_) => Some(tema::AMBAR),
                    SituacaoDoVirtual::Ligado(_) => Some(tema::VERDE),
                    _ => None,
                };
                etiqueta(ui, &situacao.to_string(), cor);
            }
            let visto = match escolha {
                ParaJogos::Nenhum => t.visto_real,
                ParaJogos::Xbox360 => t.visto_xbox,
                ParaJogos::DualSense => t.visto_dualsense,
            };
            passo(ui, "3", t.o_jogo_ve, visto);
            ui.add_space(6.0);
            match escolha {
                ParaJogos::Nenhum if sem_os_botoes(escolha, estado) => {
                    ui.colored_label(tema::AMBAR, t.jogos_sem_os_botoes);
                }
                ParaJogos::Nenhum => nota(ui, t.jogos_nota_real),
                ParaJogos::Xbox360 => nota(ui, t.jogos_nota_xbox),
                ParaJogos::DualSense => nota(ui, t.jogos_nota_dualsense),
            }
            if let Err(falta) = controle_virtual::ferramentas_instaladas() {
                ui.colored_label(tema::AMBAR, com(t.virtual_precisa, &[&falta]));
            }
            nota(ui, t.virtual_experimental);
            if escolha != ParaJogos::Nenhum {
                nota(ui, t.virtual_desfazer);
            }
        });
    }

    pub(super) fn pagina_configuracoes(&mut self, ui: &mut Ui) {
        let t = t();
        desenho::cabecalho(ui, t.tela_configuracoes, t.sistema_ajuda);
        cartao(ui, t.idioma, |ui| {
            // A lista sai de `Idioma::TODOS`: idioma novo aparece sozinho.
            let antes = self.idioma;
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.idioma, None, t.idioma_automatico);
                for idioma in Idioma::TODOS {
                    ui.selectable_value(&mut self.idioma, Some(idioma), idioma.nome());
                }
            });
            if self.idioma != antes {
                // Vale a partir do próximo quadro; o residente recebe a
                // escolha com os outros ajustes e a guarda.
                idioma::usar(self.idioma);
                ui.ctx().request_repaint();
            }
            nota(ui, t.idioma_nota);
        });
        ui.add_space(12.0);
        cartao(ui, "", |ui| {
            if desenho::linha_com_chave(
                ui,
                t.comecar_com_o_sistema,
                t.comecar_com_o_sistema_nota,
                &mut self.com_o_sistema,
            ) {
                self.trocar_o_inicio();
            }
            if let Some(aviso) = &self.aviso_do_inicio {
                ui.colored_label(tema::AMBAR, com(t.nao_deu_para_mudar, &[aviso]));
            }
            if self.demonstracao {
                ui.add_space(8.0);
                nota(ui, t.demo_sistema);
            }
        });
        ui.add_space(12.0);
        ui.add_space(12.0);
        cartao(ui, t.bandeja, |ui| {
            if self.aviso_da_bandeja.is_some() {
                ui.label(t.bandeja_nao_abriu);
                return;
            }
            if desenho::linha_com_chave(
                ui,
                t.manter_na_bandeja,
                t.manter_na_bandeja_nota,
                &mut self.manter_na_bandeja,
            ) {
                self.trocar_a_bandeja();
            }
            if let Some(aviso) = &self.aviso_da_escolha_da_bandeja {
                ui.colored_label(tema::AMBAR, com(t.nao_deu_para_guardar, &[aviso]));
            }
            ui.add_space(8.0);
            nota(
                ui,
                if self.demonstracao {
                    t.demo_bandeja
                } else {
                    t.bandeja_sair_nota
                },
            );
        });
        ui.add_space(12.0);
        cartao(ui, t.ajustes_guardados, |ui| {
            ui.label(t.ajustes_guardados_nota);
            if let Some(aviso) = &self.aviso_dos_ajustes {
                ui.colored_label(tema::AMBAR, aviso);
            }
            ui.add_space(8.0);
            if self.demonstracao {
                nota(ui, t.demo_ajustes);
            } else if let Ok(pasta) = inicio::pasta_de_configuracao() {
                nota(
                    ui,
                    &com(
                        t.arquivo,
                        &[&pasta.join(crate::guardados::ARQUIVO).display()],
                    ),
                );
            }
        });
        ui.add_space(12.0);
        // A janela, só com o controle: tela cheia, fechar e encerrar.
        if let Some(pedido) = self.janela_pelo_controle(ui) {
            self.atender_a_janela(ui.ctx(), pedido);
        }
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
        let t = t();
        desenho::cabecalho(ui, t.tela_sobre, t.sobre_ajuda);
        let lista = |ui: &mut Ui, itens: &[&str]| {
            for item in itens {
                ui.label(format!("•  {item}"));
            }
        };
        cartao(ui, t.ja_funciona, |ui| {
            lista(
                ui,
                &[
                    t.ja_funciona_1,
                    t.ja_funciona_2,
                    t.ja_funciona_3,
                    t.ja_funciona_4,
                    t.ja_funciona_5,
                ],
            );
        });
        ui.add_space(12.0);
        cartao(ui, t.experimental, |ui| {
            lista(ui, &[t.experimental_1]);
        });
        ui.add_space(12.0);
        cartao(ui, t.em_breve, |ui| {
            lista(
                ui,
                &[t.em_breve_1, t.em_breve_2, t.em_breve_3, t.em_breve_4],
            );
        });
        ui.add_space(12.0);
        cartao(ui, t.modo_demonstracao, |ui| {
            ui.label(t.modo_demonstracao_nota);
        });
        ui.add_space(12.0);
        ui.add_space(12.0);
        nota(ui, &format!("DSR {}", env!("CARGO_PKG_VERSION")));
    }
}
