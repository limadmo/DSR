//! O que a tela mostra sem controle: tudo o que mostrava com ele, com os
//! últimos valores e travado para edição (dono, 29/12/2026, issue 84).
//!
//! O estado de verdade segue mandando na faixa do alto, no pé e na navegação;
//! só o conteúdo das páginas usa o que está aqui.

use ds_nucleo::Transporte;
use ds_nucleo::entrada::Entrada;

use crate::sensores::Movimento;
use crate::servico::{Aparelho, Conexao, Estado};

/// O que o último controle mostrou antes de desconectar. Sem controle desde
/// que a janela abriu, não há nada.
#[derive(Debug, Clone, Default)]
pub struct Ultimo {
    aparelho: Option<Aparelho>,
    entrada: Option<Entrada>,
    movimento: Option<Movimento>,
}

/// Há controle conectado, e os ajustes dele se mudam?
pub fn ligado(estado: &Estado) -> bool {
    matches!(estado.conexao, Conexao::Conectado(_))
}

impl Ultimo {
    /// Guarda o que o controle conectado mostra agora.
    pub fn acompanhar(&mut self, estado: &Estado) {
        let Conexao::Conectado(aparelho) = &estado.conexao else {
            return;
        };
        if self.aparelho.as_ref() != Some(aparelho) {
            // Outro controle: os valores do anterior não são dele.
            *self = Self {
                aparelho: Some(aparelho.clone()),
                ..Self::default()
            };
        }
        self.entrada = estado.entrada.or(self.entrada);
        self.movimento = estado.movimento.or(self.movimento);
    }

    /// O estado que as páginas mostram: o de verdade com controle e, sem ele,
    /// o de verdade com as últimas leituras. As teclas aparecem soltas: quem
    /// desliga o controle está segurando o PS.
    pub fn para_mostrar(&self, estado: Estado) -> Estado {
        if ligado(&estado) {
            return estado;
        }
        Estado {
            entrada: self.entrada.map(Entrada::largada),
            movimento: self.movimento.map(|movimento| Movimento {
                zerando: false,
                ..movimento
            }),
            ..estado
        }
    }

    /// O controle de agora ou, sem ele, o último.
    pub fn aparelho(&self) -> Option<&Aparelho> {
        self.aparelho.as_ref()
    }

    /// Por onde o controle está ou estava ligado. Sem nenhum ainda, o
    /// Bluetooth, que é o que tem mais ajustes de som.
    pub fn transporte(&self) -> Transporte {
        self.aparelho
            .as_ref()
            .map_or(Transporte::Bluetooth, |aparelho| aparelho.transporte)
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::demonstracao;

    fn conectado(nome: &'static str) -> Estado {
        // Neste instante o controle de mentira está com o triângulo apertado.
        let entrada = ds_nucleo::entrada::interpretar(&demonstracao::relatorio(0.1)).unwrap();
        assert!(entrada.botoes.triangulo());
        Estado {
            conexao: Conexao::Conectado(Aparelho {
                nome,
                transporte: Transporte::Usb,
                firmware: None,
                calibrado: true,
                imaginario: false,
            }),
            entrada: Some(entrada),
            movimento: Some(Movimento {
                inclinacao: [0.2, 0.1],
                zerando: true,
                ..Movimento::default()
            }),
            ..Estado::default()
        }
    }

    #[test]
    fn com_controle_mostra_o_estado_de_verdade() {
        let mut ultimo = Ultimo::default();
        let estado = conectado("DualSense");
        ultimo.acompanhar(&estado);
        assert_eq!(ultimo.para_mostrar(estado.clone()), estado);
    }

    #[test]
    fn sem_controle_ficam_os_ultimos_valores_com_as_teclas_soltas() {
        let mut ultimo = Ultimo::default();
        let antes = conectado("DualSense");
        ultimo.acompanhar(&antes);
        ultimo.acompanhar(&Estado::default());
        let mostrado = ultimo.para_mostrar(Estado::default());
        assert_eq!(mostrado.conexao, Conexao::Procurando);
        let entrada = mostrado.entrada.unwrap();
        assert_eq!(entrada.bateria, antes.entrada.unwrap().bateria);
        assert!(!entrada.botoes.triangulo());
        let movimento = mostrado.movimento.unwrap();
        assert_eq!(movimento.inclinacao, [0.2, 0.1]);
        assert!(!movimento.zerando);
        assert_eq!(ultimo.transporte(), Transporte::Usb);
    }

    #[test]
    fn outro_controle_nao_herda_os_valores_do_anterior() {
        let mut ultimo = Ultimo::default();
        ultimo.acompanhar(&conectado("DualSense"));
        ultimo.acompanhar(&Estado {
            entrada: None,
            movimento: None,
            ..conectado("DualSense Edge")
        });
        let mostrado = ultimo.para_mostrar(Estado::default());
        assert_eq!(mostrado.entrada, None);
        assert_eq!(ultimo.aparelho().unwrap().nome, "DualSense Edge");
    }
}
