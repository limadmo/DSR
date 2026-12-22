//! O efeito escolhido para um gatilho, com os parâmetros que a tela mostra.
//!
//! A tela guarda todos os parâmetros, mesmo os do efeito que não está em
//! uso, para a pessoa voltar a um efeito e achar como deixou. Antes de virar
//! [`EfeitoGatilho`], cada valor é posto na faixa que o núcleo aceita.

use ds_nucleo::gatilho::EfeitoGatilho;

/// Os efeitos que a tela oferece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDeEfeito {
    /// Gatilho livre.
    Livre,
    /// Resistência contínua a partir de uma zona.
    Resistencia,
    /// Resiste entre duas zonas e cede depois, como um gatilho de arma.
    Arma,
    /// Vibra a partir de uma zona.
    Vibracao,
}

impl TipoDeEfeito {
    /// Todos, na ordem da tela.
    pub const TODOS: [Self; 4] = [Self::Livre, Self::Resistencia, Self::Arma, Self::Vibracao];

    /// Nome na tela.
    pub fn nome(self) -> &'static str {
        let t = crate::idioma::t();
        match self {
            Self::Livre => t.gatilho_livre,
            Self::Resistencia => t.gatilho_resistencia,
            Self::Arma => t.gatilho_arma,
            Self::Vibracao => t.gatilho_vibracao,
        }
    }
}

/// Escolha da pessoa para um gatilho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EscolhaDeGatilho {
    /// Efeito em uso.
    pub tipo: TipoDeEfeito,
    /// Zona onde a resistência ou a vibração começa, de 0 a 9.
    pub posicao: u8,
    /// Força da resistência ou da arma, de 1 a 8.
    pub forca: u8,
    /// Zona onde a arma começa a resistir, de 2 a 7.
    pub inicio: u8,
    /// Zona onde a arma cede, depois do início e até 8.
    pub fim: u8,
    /// Amplitude da vibração, de 1 a 8.
    pub amplitude: u8,
    /// Frequência da vibração, em hertz.
    pub frequencia: u8,
}

impl Default for EscolhaDeGatilho {
    fn default() -> Self {
        Self {
            tipo: TipoDeEfeito::Livre,
            posicao: 2,
            forca: 5,
            inicio: 3,
            fim: 6,
            amplitude: 5,
            frequencia: 30,
        }
    }
}

impl EscolhaDeGatilho {
    /// Põe cada valor na faixa aceita. O fim da arma vai para depois do
    /// início quando a pessoa move o início para além dele.
    pub fn corrigir(&mut self) {
        self.posicao = self.posicao.min(9);
        self.forca = self.forca.clamp(1, 8);
        self.inicio = self.inicio.clamp(2, 7);
        self.fim = self.fim.clamp(self.inicio.saturating_add(1), 8);
        self.amplitude = self.amplitude.clamp(1, 8);
        self.frequencia = self.frequencia.max(1);
    }

    /// O efeito para o núcleo. Valores fora da faixa são corrigidos antes;
    /// se ainda assim o núcleo recusar, o gatilho fica livre.
    pub fn efeito(&self) -> EfeitoGatilho {
        let mut escolha = *self;
        escolha.corrigir();
        let efeito = match escolha.tipo {
            TipoDeEfeito::Livre => return EfeitoGatilho::desligado(),
            TipoDeEfeito::Resistencia => EfeitoGatilho::resistencia(escolha.posicao, escolha.forca),
            TipoDeEfeito::Arma => EfeitoGatilho::arma(escolha.inicio, escolha.fim, escolha.forca),
            TipoDeEfeito::Vibracao => {
                EfeitoGatilho::vibracao(escolha.posicao, escolha.amplitude, escolha.frequencia)
            }
        };
        efeito.unwrap_or(EfeitoGatilho::desligado())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn livre_por_padrao() {
        assert_eq!(
            EscolhaDeGatilho::default().efeito(),
            EfeitoGatilho::desligado()
        );
    }

    #[test]
    fn cada_efeito_com_os_valores_padrao_e_aceito_pelo_nucleo() {
        for tipo in TipoDeEfeito::TODOS {
            let escolha = EscolhaDeGatilho {
                tipo,
                ..EscolhaDeGatilho::default()
            };
            let esperado = match tipo {
                TipoDeEfeito::Livre => Ok(EfeitoGatilho::desligado()),
                TipoDeEfeito::Resistencia => EfeitoGatilho::resistencia(2, 5),
                TipoDeEfeito::Arma => EfeitoGatilho::arma(3, 6, 5),
                TipoDeEfeito::Vibracao => EfeitoGatilho::vibracao(2, 5, 30),
            };
            assert_eq!(Ok(escolha.efeito()), esperado, "{tipo:?}");
        }
    }

    #[test]
    fn fim_da_arma_vai_para_depois_do_inicio() {
        let mut escolha = EscolhaDeGatilho {
            tipo: TipoDeEfeito::Arma,
            inicio: 7,
            fim: 4,
            ..EscolhaDeGatilho::default()
        };
        escolha.corrigir();
        assert_eq!((escolha.inicio, escolha.fim), (7, 8));
        assert_eq!(Ok(escolha.efeito()), EfeitoGatilho::arma(7, 8, 5));
    }

    #[test]
    fn valores_fora_da_faixa_nunca_deixam_o_nucleo_recusar() {
        for tipo in TipoDeEfeito::TODOS {
            for valor in [0, 1, 2, 7, 8, 9, 10, 255] {
                let escolha = EscolhaDeGatilho {
                    tipo,
                    posicao: valor,
                    forca: valor,
                    inicio: valor,
                    fim: valor,
                    amplitude: valor,
                    frequencia: valor,
                };
                let efeito = escolha.efeito();
                if tipo != TipoDeEfeito::Livre {
                    assert_ne!(efeito, EfeitoGatilho::desligado(), "{tipo:?} com {valor}");
                }
            }
        }
    }
}
