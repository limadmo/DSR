//! Efeitos dos gatilhos adaptáveis.
//!
//! Cada gatilho recebe um byte de modo e dez de parâmetros. O curso do
//! gatilho é dividido em dez zonas, de 0 (solto) a 9 (fundo), e a força vai
//! de 1 a 8.

const MODO_DESLIGADO: u8 = 0x05;
const MODO_RESISTENCIA: u8 = 0x21;
const MODO_ARMA: u8 = 0x25;
const MODO_VIBRACAO: u8 = 0x26;

/// Parâmetro fora da faixa que o controle aceita.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroGatilho {
    /// Zona do curso fora da faixa permitida para o efeito.
    PosicaoInvalida,
    /// Força ou amplitude fora de 1 a 8.
    ForcaInvalida,
}

/// Efeito aplicado a um gatilho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EfeitoGatilho {
    pub(crate) modo: u8,
    pub(crate) parametros: [u8; 10],
}

impl EfeitoGatilho {
    /// Sem efeito: o gatilho volta a ser livre.
    #[must_use]
    pub const fn desligado() -> Self {
        Self::bruto(MODO_DESLIGADO, [0; 10])
    }

    /// Resistência contínua a partir de uma zona do curso.
    ///
    /// # Errors
    ///
    /// `posicao` vai de 0 a 9 e `forca` de 1 a 8.
    pub fn resistencia(posicao: u8, forca: u8) -> Result<Self, ErroGatilho> {
        if posicao > 9 {
            return Err(ErroGatilho::PosicaoInvalida);
        }
        if !(1..=8).contains(&forca) {
            return Err(ErroGatilho::ForcaInvalida);
        }
        Ok(Self::bruto(
            MODO_RESISTENCIA,
            Self::zonas_a_partir_de(posicao, forca, 0),
        ))
    }

    /// Gatilho de arma: resiste entre duas zonas e cede depois da segunda.
    ///
    /// # Errors
    ///
    /// `inicio` vai de 2 a 7, `fim` de `inicio + 1` a 8 e `forca` de 1 a 8.
    pub fn arma(inicio: u8, fim: u8, forca: u8) -> Result<Self, ErroGatilho> {
        if !(2..=7).contains(&inicio) || fim <= inicio || fim > 8 {
            return Err(ErroGatilho::PosicaoInvalida);
        }
        if !(1..=8).contains(&forca) {
            return Err(ErroGatilho::ForcaInvalida);
        }
        let zonas: u16 = (1 << inicio) | (1 << fim);
        let [baixo, alto] = zonas.to_le_bytes();
        let mut parametros = [0u8; 10];
        parametros[0] = baixo;
        parametros[1] = alto;
        parametros[2] = forca.saturating_sub(1);
        Ok(Self::bruto(MODO_ARMA, parametros))
    }

    /// Vibração do gatilho a partir de uma zona do curso.
    ///
    /// # Errors
    ///
    /// `posicao` vai de 0 a 9 e `amplitude` de 1 a 8. `frequencia` é em hertz.
    pub fn vibracao(posicao: u8, amplitude: u8, frequencia: u8) -> Result<Self, ErroGatilho> {
        if posicao > 9 {
            return Err(ErroGatilho::PosicaoInvalida);
        }
        if !(1..=8).contains(&amplitude) {
            return Err(ErroGatilho::ForcaInvalida);
        }
        Ok(Self::bruto(
            MODO_VIBRACAO,
            Self::zonas_a_partir_de(posicao, amplitude, frequencia),
        ))
    }

    /// Modo e parâmetros informados diretamente, para efeitos que este crate
    /// ainda não descreve.
    #[must_use]
    pub const fn bruto(modo: u8, parametros: [u8; 10]) -> Self {
        Self { modo, parametros }
    }

    /// Empacota a mesma força em todas as zonas de `posicao` até o fundo:
    /// um bit por zona ativa e três bits de força por zona.
    fn zonas_a_partir_de(posicao: u8, forca: u8, frequencia: u8) -> [u8; 10] {
        let valor = u32::from(forca.saturating_sub(1)) & 0x07;
        let mut ativas: u16 = 0;
        let mut forcas: u32 = 0;
        for zona in posicao..10 {
            ativas |= 1 << zona;
            forcas |= valor << (3 * u32::from(zona));
        }
        let a = ativas.to_le_bytes();
        let f = forcas.to_le_bytes();
        [a[0], a[1], f[0], f[1], f[2], f[3], 0, 0, frequencia, 0]
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn desligado_usa_o_modo_de_desligar() {
        let e = EfeitoGatilho::desligado();
        assert_eq!(e.modo, 0x05);
        assert_eq!(e.parametros, [0; 10]);
    }

    #[test]
    fn resistencia_maxima_no_curso_inteiro() {
        // Dez zonas ativas: 0x03FF. Força 8 vira 7 em cada grupo de 3 bits:
        // trinta bits ligados, 0x3FFFFFFF.
        let e = EfeitoGatilho::resistencia(0, 8).unwrap();
        assert_eq!(e.modo, 0x21);
        assert_eq!(
            e.parametros,
            [0xFF, 0x03, 0xFF, 0xFF, 0xFF, 0x3F, 0, 0, 0, 0]
        );
    }

    #[test]
    fn resistencia_so_na_ultima_zona() {
        // Zona 9: bit 9 das ativas. Força 3 vira 2, deslocada 27 bits.
        let e = EfeitoGatilho::resistencia(9, 3).unwrap();
        assert_eq!(e.parametros, [0x00, 0x02, 0, 0, 0, 0x10, 0, 0, 0, 0]);
    }

    #[test]
    fn arma_marca_inicio_e_fim() {
        // Zonas 2 e 5: 0b0010_0100. Força 8 vira 7.
        let e = EfeitoGatilho::arma(2, 5, 8).unwrap();
        assert_eq!(e.modo, 0x25);
        assert_eq!(e.parametros, [0x24, 0x00, 0x07, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn arma_com_fim_na_zona_oito() {
        // Zonas 7 e 8: 0x0180.
        let e = EfeitoGatilho::arma(7, 8, 1).unwrap();
        assert_eq!(e.parametros, [0x80, 0x01, 0x00, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn vibracao_leva_a_frequencia_no_nono_parametro() {
        let e = EfeitoGatilho::vibracao(0, 8, 40).unwrap();
        assert_eq!(e.modo, 0x26);
        assert_eq!(
            e.parametros,
            [0xFF, 0x03, 0xFF, 0xFF, 0xFF, 0x3F, 0, 0, 40, 0]
        );
    }

    #[test]
    fn recusa_parametros_fora_da_faixa() {
        assert_eq!(
            EfeitoGatilho::resistencia(10, 1),
            Err(ErroGatilho::PosicaoInvalida)
        );
        assert_eq!(
            EfeitoGatilho::resistencia(0, 0),
            Err(ErroGatilho::ForcaInvalida)
        );
        assert_eq!(
            EfeitoGatilho::resistencia(0, 9),
            Err(ErroGatilho::ForcaInvalida)
        );
        assert_eq!(
            EfeitoGatilho::arma(1, 5, 4),
            Err(ErroGatilho::PosicaoInvalida)
        );
        assert_eq!(
            EfeitoGatilho::arma(5, 5, 4),
            Err(ErroGatilho::PosicaoInvalida)
        );
        assert_eq!(
            EfeitoGatilho::arma(5, 9, 4),
            Err(ErroGatilho::PosicaoInvalida)
        );
        assert_eq!(
            EfeitoGatilho::arma(2, 5, 0),
            Err(ErroGatilho::ForcaInvalida)
        );
        assert_eq!(
            EfeitoGatilho::vibracao(0, 9, 10),
            Err(ErroGatilho::ForcaInvalida)
        );
    }
}
