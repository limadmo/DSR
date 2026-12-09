//! Erro da sonda: uma mensagem para quem roda e um código de saída.

/// Argumentos errados.
pub(crate) const CODIGO_USO: u8 = 2;
/// Controle não encontrado ou não abriu.
pub(crate) const CODIGO_DISPOSITIVO: u8 = 3;
/// Leitura ou escrita falhou, ou o controle parou de responder.
pub(crate) const CODIGO_COMUNICACAO: u8 = 4;
/// Alguma conferência automática falhou.
pub(crate) const CODIGO_CONFERENCIA: u8 = 5;

/// Motivo de a sonda terminar com erro.
#[derive(Debug)]
pub(crate) struct Falha {
    /// Código de saída do processo.
    pub(crate) codigo: u8,
    /// O que mostrar para quem rodou.
    pub(crate) mensagem: String,
}

impl Falha {
    /// Argumentos errados.
    pub(crate) fn uso(mensagem: impl Into<String>) -> Self {
        Self {
            codigo: CODIGO_USO,
            mensagem: mensagem.into(),
        }
    }

    /// Controle não encontrado ou não abriu.
    pub(crate) fn dispositivo(mensagem: impl Into<String>) -> Self {
        Self {
            codigo: CODIGO_DISPOSITIVO,
            mensagem: mensagem.into(),
        }
    }

    /// Leitura ou escrita falhou.
    pub(crate) fn comunicacao(mensagem: impl Into<String>) -> Self {
        Self {
            codigo: CODIGO_COMUNICACAO,
            mensagem: mensagem.into(),
        }
    }

    /// Alguma conferência automática falhou.
    pub(crate) fn conferencia(mensagem: impl Into<String>) -> Self {
        Self {
            codigo: CODIGO_CONFERENCIA,
            mensagem: mensagem.into(),
        }
    }
}
