//! Curso dos analógicos, dos gatilhos, do touchpad e dos sensores durante uma
//! leitura: o menor e o maior valor que cada um teve.
//!
//! Serve aos testes em que alguém mexe no controle, para conferir limites,
//! eixos e sinais. Nada aqui entra no código de saída da sonda.

use std::collections::BTreeSet;

use ds_nucleo::calibracao::{
    ACELEROMETRO_UNIDADES_POR_G, Calibracao, GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO,
};
use ds_nucleo::entrada::{Direcional, Entrada};

/// Unidades do relógio dos sensores em um segundo: um terço de microssegundo cada.
const UNIDADES_DO_RELOGIO_POR_SEGUNDO: f64 = 3_000_000.0;

/// Menor e maior valor visto.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Extremos<T>(Option<(T, T)>);

impl<T> Default for Extremos<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: PartialOrd + Copy> Extremos<T> {
    fn ver(&mut self, valor: T) {
        self.0 = Some(match self.0 {
            None => (valor, valor),
            Some((menor, maior)) => (
                if valor < menor { valor } else { menor },
                if valor > maior { valor } else { maior },
            ),
        });
    }

    fn texto(&self, formatar: impl Fn(T) -> String) -> String {
        match self.0 {
            None => "nada visto".to_owned(),
            Some((menor, maior)) => format!("de {} a {}", formatar(menor), formatar(maior)),
        }
    }
}

/// O que se moveu durante a leitura.
#[derive(Debug, Default)]
pub(crate) struct Curso {
    /// Esquerdo x, esquerdo y, direito x, direito y.
    analogicos: [Extremos<u8>; 4],
    /// L2 e R2.
    gatilhos: [Extremos<u8>; 2],
    /// Maior diferença de L2 e de R2 entre dois relatórios seguidos.
    maior_passo_dos_gatilhos: [u8; 2],
    toque_x: Extremos<u16>,
    toque_y: Extremos<u16>,
    ids_de_toque: BTreeSet<u8>,
    relatorios_com_dois_toques: u64,
    dois_toques_com_o_mesmo_id: u64,
    /// Posições do direcional, fora o neutro, na ordem em que apareceram.
    direcionais: Vec<Direcional>,
    /// Arfagem, guinada e rolagem, em graus por segundo.
    giroscopio: [Extremos<f64>; 3],
    /// Giro somado ao longo da leitura, em graus.
    angulo: [f64; 3],
    /// Eixos x, y e z, em g.
    acelerometro: [Extremos<f64>; 3],
}

impl Curso {
    /// Junta um relatório lido. `anterior` é o relatório lido logo antes.
    pub(crate) fn somar(
        &mut self,
        e: &Entrada,
        anterior: Option<&Entrada>,
        calibracao: Option<&Calibracao>,
    ) {
        for (extremos, valor) in self.analogicos.iter_mut().zip([
            e.analogico_esquerdo.x,
            e.analogico_esquerdo.y,
            e.analogico_direito.x,
            e.analogico_direito.y,
        ]) {
            extremos.ver(valor);
        }

        let gatilhos = [e.gatilho_esquerdo, e.gatilho_direito];
        for (extremos, valor) in self.gatilhos.iter_mut().zip(gatilhos) {
            extremos.ver(valor);
        }
        if let Some(antes) = anterior {
            let de_antes = [antes.gatilho_esquerdo, antes.gatilho_direito];
            for ((maior, agora), antes) in self
                .maior_passo_dos_gatilhos
                .iter_mut()
                .zip(gatilhos)
                .zip(de_antes)
            {
                *maior = (*maior).max(agora.abs_diff(antes));
            }
        }

        for toque in e.toques.iter().filter(|t| t.ativo) {
            self.toque_x.ver(toque.x);
            self.toque_y.ver(toque.y);
            self.ids_de_toque.insert(toque.id);
        }
        if let [a, b] = e.toques
            && a.ativo
            && b.ativo
        {
            self.relatorios_com_dois_toques += 1;
            if a.id == b.id {
                self.dois_toques_com_o_mesmo_id += 1;
            }
        }

        if e.direcional != Direcional::Neutro && !self.direcionais.contains(&e.direcional) {
            self.direcionais.push(e.direcional);
        }

        let Some(c) = calibracao else {
            return;
        };
        let por_grau = f64::from(GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO);
        let giro = c.giroscopio(e.giroscopio).map(|v| f64::from(v) / por_grau);
        for (extremos, valor) in self.giroscopio.iter_mut().zip(giro) {
            extremos.ver(valor);
        }
        if let Some(antes) = anterior {
            let avanco = e
                .marca_de_tempo_dos_sensores
                .wrapping_sub(antes.marca_de_tempo_dos_sensores);
            // Um avanço de mais de meio ciclo do relógio é relatório fora de ordem.
            if avanco < (1 << 31) {
                let segundos = f64::from(avanco) / UNIDADES_DO_RELOGIO_POR_SEGUNDO;
                for (angulo, velocidade) in self.angulo.iter_mut().zip(giro) {
                    *angulo += velocidade * segundos;
                }
            }
        }
        let um_g = f64::from(ACELEROMETRO_UNIDADES_POR_G);
        let aceleracao = c.acelerometro(e.acelerometro).map(|v| f64::from(v) / um_g);
        for (extremos, valor) in self.acelerometro.iter_mut().zip(aceleracao) {
            extremos.ver(valor);
        }
    }

    /// Mostra o curso de cada coisa.
    pub(crate) fn imprimir(&self) {
        let inteiro = |v: u8| v.to_string();
        let [ex, ey, dx, dy] = self.analogicos;
        println!(
            "analógico esquerdo: x {}; y {}",
            ex.texto(inteiro),
            ey.texto(inteiro)
        );
        println!(
            "analógico direito: x {}; y {}",
            dx.texto(inteiro),
            dy.texto(inteiro)
        );
        for ((nome, extremos), passo) in ["L2", "R2"]
            .into_iter()
            .zip(self.gatilhos)
            .zip(self.maior_passo_dos_gatilhos)
        {
            println!(
                "gatilho {nome}: {}; maior passo entre dois relatórios seguidos: {passo}",
                extremos.texto(inteiro)
            );
        }
        println!(
            "touchpad: x {}; y {}; identificadores vistos: {:?}; relatórios com dois toques: {} ({} com o mesmo identificador nos dois)",
            self.toque_x.texto(|v| v.to_string()),
            self.toque_y.texto(|v| v.to_string()),
            self.ids_de_toque,
            self.relatorios_com_dois_toques,
            self.dois_toques_com_o_mesmo_id
        );
        println!("direcional, posições vistas: {:?}", self.direcionais);

        let velocidade = |v: f64| format!("{v:+.0}");
        let [arfagem, guinada, rolagem] = self.giroscopio;
        println!(
            "giroscópio, em °/s: arfagem {}; guinada {}; rolagem {}",
            arfagem.texto(velocidade),
            guinada.texto(velocidade),
            rolagem.texto(velocidade)
        );
        println!(
            "giro somado, em graus: arfagem {:+.0}; guinada {:+.0}; rolagem {:+.0}",
            self.angulo[0], self.angulo[1], self.angulo[2]
        );
        let aceleracao = |v: f64| format!("{v:+.2}");
        let [x, y, z] = self.acelerometro;
        println!(
            "acelerômetro, em g: x {}; y {}; z {}",
            x.texto(aceleracao),
            y.texto(aceleracao),
            z.texto(aceleracao)
        );
    }
}

#[cfg(test)]
mod testes {
    use ds_nucleo::entrada;

    use super::*;

    /// Relatório de entrada por USB, com tudo em zero e nenhum toque.
    fn relatorio() -> [u8; entrada::TAMANHO_USB] {
        let mut r = [0u8; entrada::TAMANHO_USB];
        r[0] = 0x01;
        // Direcional neutro e os dois toques inativos.
        r[8] = 0x08;
        r[33] = 0x80;
        r[37] = 0x80;
        r
    }

    fn ler(r: &[u8]) -> Entrada {
        entrada::interpretar(r).expect("relatório de teste válido")
    }

    #[test]
    fn os_extremos_guardam_o_menor_e_o_maior() {
        let mut e = Extremos::default();
        assert_eq!(e.texto(|v: u8| v.to_string()), "nada visto");
        for valor in [7u8, 3, 200, 9] {
            e.ver(valor);
        }
        assert_eq!(e, Extremos(Some((3, 200))));
        assert_eq!(e.texto(|v| v.to_string()), "de 3 a 200");
    }

    #[test]
    fn os_gatilhos_tem_faixa_e_maior_passo() {
        let mut curso = Curso::default();
        let mut anterior = None;
        for (l2, r2) in [(0u8, 0u8), (10, 0), (90, 5), (255, 6)] {
            let mut r = relatorio();
            r[5] = l2;
            r[6] = r2;
            let e = ler(&r);
            curso.somar(&e, anterior.as_ref(), None);
            anterior = Some(e);
        }
        assert_eq!(
            curso.gatilhos,
            [Extremos(Some((0, 255))), Extremos(Some((0, 6)))]
        );
        assert_eq!(curso.maior_passo_dos_gatilhos, [165, 5]);
    }

    #[test]
    fn os_toques_dao_limites_e_identificadores() {
        let mut curso = Curso::default();
        let mut r = relatorio();
        // Toque 0: id 5, x 0x123 = 291, y 0x045 = 69.
        r[33..37].copy_from_slice(&[0x05, 0x23, 0x51, 0x04]);
        curso.somar(&ler(&r), None, None);
        assert_eq!(curso.relatorios_com_dois_toques, 0);
        // Toque 1 junto: id 6, x 1919 = 0x77F, y 1079 = 0x437.
        r[37..41].copy_from_slice(&[0x06, 0x7F, 0x77, 0x43]);
        curso.somar(&ler(&r), None, None);

        assert_eq!(curso.toque_x, Extremos(Some((291, 1919))));
        assert_eq!(curso.toque_y, Extremos(Some((69, 1079))));
        assert_eq!(
            curso.ids_de_toque.iter().copied().collect::<Vec<_>>(),
            [5, 6]
        );
        assert_eq!(curso.relatorios_com_dois_toques, 1);
        assert_eq!(curso.dois_toques_com_o_mesmo_id, 0);
    }

    #[test]
    fn o_direcional_guarda_cada_posicao_uma_vez_sem_o_neutro() {
        let mut curso = Curso::default();
        for valor in [0x08u8, 0x01, 0x01, 0x08, 0x03, 0x01] {
            let mut r = relatorio();
            r[8] = valor;
            curso.somar(&ler(&r), None, None);
        }
        assert_eq!(
            curso.direcionais,
            [Direcional::CimaDireita, Direcional::BaixoDireita]
        );
    }
}
