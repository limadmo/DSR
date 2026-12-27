//! O que pode dar errado ao falar com o Windows.

use std::fmt;

/// Uma troca que o Windows não fez.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Erro {
    /// O Windows recusou, com este código.
    Recusou(i32),
    /// Um dos monitores pedidos não está ligado ao computador.
    SemTela,
    /// As placas de vídeo não têm como ligar esses monitores juntos.
    SemCaminho,
    /// O Windows aceitou, mas a imagem não ficou onde foi pedido.
    FicouDiferente,
    /// Esta versão do Windows não tem como trocar a saída de som.
    SomSemTroca,
    /// A saída de som pedida não está ligada.
    SemSaida,
    /// O texto de um retrato não é de um retrato.
    TextoEstranho,
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Recusou(codigo) => write!(f, "o Windows recusou (código {codigo:#x})"),
            Self::SemTela => f.write_str("monitor não encontrado"),
            Self::SemCaminho => f.write_str("a placa de vídeo não liga esses monitores juntos"),
            Self::FicouDiferente => f.write_str("a imagem não ficou onde foi pedido"),
            Self::SomSemTroca => f.write_str("este Windows não deixa trocar a saída de som"),
            Self::SemSaida => f.write_str("saída de som não encontrada"),
            Self::TextoEstranho => f.write_str("retrato ilegível"),
        }
    }
}

impl std::error::Error for Erro {}
