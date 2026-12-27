//! Navegação pelo controle, para usar a janela do sofá (issue 56).
//!
//! O direcional anda pelo foco, ✕ escolhe, ○ volta, △ vai ao início e □ abre
//! o menu rápido. Aqui as teclas do controle viram [`Comando`]s; quem os
//! atende é a janela. Um comando sai quando a tecla desce, e o direcional
//! repete enquanto fica apertado.
//!
//! Nada aqui é global: os comandos só saem com a janela do DSR em foco.
//! Com um jogo na frente, o controle é só do jogo, e nenhuma tecla fica
//! reservada.

use ds_nucleo::entrada::{Direcional, Entrada};

/// Quanto o direcional fica apertado até começar a repetir, em segundos.
const ESPERA_DA_REPETICAO: f64 = 0.42;
/// Intervalo entre as repetições do direcional, em segundos.
const PASSO_DA_REPETICAO: f64 = 0.13;

/// Para onde o foco anda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direcao {
    Cima,
    Baixo,
    Esquerda,
    Direita,
}

/// O que a pessoa pediu pelo controle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comando {
    /// Direcional: o foco anda, ou a barra em foco muda de valor.
    Andar(Direcao),
    /// ✕: escolhe o que está em foco.
    Escolher,
    /// ○: volta à tela anterior.
    Voltar,
    /// △: vai ao início.
    Inicio,
    /// □: abre ou fecha o menu rápido.
    Atalhos,
}

/// As teclas que navegam, como estão num instante.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Teclas {
    direcao: Option<Direcao>,
    xis: bool,
    circulo: bool,
    triangulo: bool,
    quadrado: bool,
}

impl Teclas {
    /// Lê as teclas de navegação. Uma diagonal do direcional não anda para
    /// lado nenhum: não dá para saber qual dos dois a pessoa quis.
    const fn de(entrada: &Entrada) -> Self {
        // Com L1 e R1 presos, o direcional é o gesto da troca de monitor.
        let gesto = entrada.botoes.l1() && entrada.botoes.r1();
        let direcao = match entrada.direcional {
            _ if gesto => None,
            Direcional::Cima => Some(Direcao::Cima),
            Direcional::Baixo => Some(Direcao::Baixo),
            Direcional::Esquerda => Some(Direcao::Esquerda),
            Direcional::Direita => Some(Direcao::Direita),
            _ => None,
        };
        Self {
            direcao,
            xis: entrada.botoes.xis(),
            circulo: entrada.botoes.circulo(),
            triangulo: entrada.botoes.triangulo(),
            quadrado: entrada.botoes.quadrado(),
        }
    }
}

/// Acompanha as teclas do controle e diz o que a pessoa pediu.
#[derive(Debug, Default)]
pub struct Leitor {
    /// As teclas na última leitura. `None` sem controle, ou antes da primeira.
    antes: Option<Teclas>,
    /// Quando o direcional apertado repete (relógio de quem chama).
    repete_em: f64,
}

impl Leitor {
    /// Os comandos desde a última leitura, em `agora` segundos.
    ///
    /// Com `ativa` falsa (a janela não está em foco) nada sai, mas as teclas
    /// seguem acompanhadas: a tecla que já vinha apertada quando a janela
    /// ganha o foco não vale como um aperto novo.
    pub fn comandos(&mut self, entrada: Option<&Entrada>, agora: f64, ativa: bool) -> Vec<Comando> {
        let Some(teclas) = entrada.map(Teclas::de) else {
            self.antes = None;
            return Vec::new();
        };
        // Na primeira leitura não se sabe o que já vinha apertado.
        let Some(antes) = self.antes.replace(teclas) else {
            return Vec::new();
        };
        let mut comandos = Vec::new();
        if teclas.direcao != antes.direcao {
            if let Some(direcao) = teclas.direcao {
                comandos.push(Comando::Andar(direcao));
                self.repete_em = agora + ESPERA_DA_REPETICAO;
            }
        } else if let Some(direcao) = teclas.direcao
            && agora >= self.repete_em
        {
            comandos.push(Comando::Andar(direcao));
            self.repete_em = agora + PASSO_DA_REPETICAO;
        }
        for (apertou, comando) in [
            (teclas.xis && !antes.xis, Comando::Escolher),
            (teclas.circulo && !antes.circulo, Comando::Voltar),
            (teclas.triangulo && !antes.triangulo, Comando::Inicio),
            (teclas.quadrado && !antes.quadrado, Comando::Atalhos),
        ] {
            if apertou {
                comandos.push(comando);
            }
        }
        if !ativa {
            comandos.clear();
        }
        comandos
    }

    /// Em quantos segundos o direcional apertado repete, contados de
    /// `agora`. `None` com o direcional solto.
    pub fn proxima_repeticao(&self, agora: f64) -> Option<f64> {
        self.antes?.direcao?;
        Some((self.repete_em - agora).max(0.0))
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use ds_nucleo::entrada::{TAMANHO_USB, interpretar};

    /// Relatório de cabo com o direcional e as teclas de face pedidas.
    /// `face` são os bits 4 a 7 do byte: quadrado, xis, círculo e triângulo.
    fn entrada(direcional: u8, face: u8) -> Entrada {
        let mut dados = [0u8; TAMANHO_USB];
        dados[0] = 0x01;
        // Analógicos no centro.
        dados[1..5].fill(0x80);
        dados[8] = direcional | face;
        interpretar(&dados).expect("relatório de teste")
    }

    const NEUTRO: u8 = 8;
    const BAIXO: u8 = 4;
    const QUADRADO: u8 = 1 << 4;
    const XIS: u8 = 1 << 5;
    const CIRCULO: u8 = 1 << 6;
    const TRIANGULO: u8 = 1 << 7;

    #[test]
    fn o_relatorio_de_teste_e_lido_como_se_espera() {
        let e = entrada(BAIXO, XIS);
        assert_eq!(e.direcional, Direcional::Baixo);
        assert!(e.botoes.xis());
        assert!(!e.botoes.circulo());
    }

    #[test]
    fn cada_aperto_vale_um_comando_so() {
        let mut leitor = Leitor::default();
        assert!(
            leitor
                .comandos(Some(&entrada(NEUTRO, 0)), 0.0, true)
                .is_empty()
        );
        assert_eq!(
            leitor.comandos(Some(&entrada(NEUTRO, XIS)), 0.1, true),
            [Comando::Escolher]
        );
        // Segurar a tecla não repete a escolha.
        assert!(
            leitor
                .comandos(Some(&entrada(NEUTRO, XIS)), 2.0, true)
                .is_empty()
        );
        assert!(
            leitor
                .comandos(Some(&entrada(NEUTRO, 0)), 2.1, true)
                .is_empty()
        );
        assert_eq!(
            leitor.comandos(Some(&entrada(NEUTRO, CIRCULO)), 2.2, true),
            [Comando::Voltar]
        );
        assert_eq!(
            leitor.comandos(Some(&entrada(NEUTRO, TRIANGULO | QUADRADO)), 2.3, true),
            [Comando::Inicio, Comando::Atalhos]
        );
    }

    #[test]
    fn o_direcional_apertado_repete_depois_de_uma_espera() {
        let mut leitor = Leitor::default();
        leitor.comandos(Some(&entrada(NEUTRO, 0)), 0.0, true);
        let baixo = entrada(BAIXO, 0);
        assert_eq!(
            leitor.comandos(Some(&baixo), 1.0, true),
            [Comando::Andar(Direcao::Baixo)]
        );
        assert!(leitor.comandos(Some(&baixo), 1.2, true).is_empty());
        let falta = leitor.proxima_repeticao(1.0).expect("direcional apertado");
        assert!((falta - ESPERA_DA_REPETICAO).abs() < 1e-9);
        assert_eq!(
            leitor.comandos(Some(&baixo), 1.0 + ESPERA_DA_REPETICAO, true),
            [Comando::Andar(Direcao::Baixo)]
        );
        assert!(
            leitor
                .comandos(Some(&baixo), 1.01 + ESPERA_DA_REPETICAO, true)
                .is_empty()
        );
        leitor.comandos(Some(&entrada(NEUTRO, 0)), 3.0, true);
        assert_eq!(leitor.proxima_repeticao(3.0), None);
    }

    #[test]
    fn tecla_que_ja_vinha_apertada_nao_vale() {
        // Ao conectar com a tecla apertada.
        let mut leitor = Leitor::default();
        assert!(
            leitor
                .comandos(Some(&entrada(BAIXO, XIS)), 0.0, true)
                .is_empty()
        );
        // Depois de uma queda do controle.
        leitor.comandos(None, 1.0, true);
        assert!(
            leitor
                .comandos(Some(&entrada(NEUTRO, XIS)), 2.0, true)
                .is_empty()
        );
    }

    #[test]
    fn sem_foco_nada_sai_e_o_aperto_nao_fica_guardado() {
        let mut leitor = Leitor::default();
        leitor.comandos(Some(&entrada(NEUTRO, 0)), 0.0, false);
        // Apertou com um jogo na frente.
        assert!(
            leitor
                .comandos(Some(&entrada(BAIXO, XIS)), 1.0, false)
                .is_empty()
        );
        // A janela ganha o foco com as teclas ainda apertadas.
        assert!(
            leitor
                .comandos(Some(&entrada(BAIXO, XIS)), 1.1, true)
                .is_empty()
        );
    }

    #[test]
    fn diagonal_nao_anda() {
        let mut leitor = Leitor::default();
        leitor.comandos(Some(&entrada(NEUTRO, 0)), 0.0, true);
        // 3 é baixo e direita.
        assert!(leitor.comandos(Some(&entrada(3, 0)), 1.0, true).is_empty());
    }
}
