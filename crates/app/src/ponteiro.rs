//! Entrega ao sistema os eventos de mouse que o núcleo tira do touchpad.
//!
//! Usa a biblioteca `enigo`, que no Windows chama `SendInput`, no macOS gera
//! eventos do Quartz (pede a permissão de Acessibilidade) e no Linux fala
//! com o X11. No Wayland, a injeção depende do compositor e pode falhar; o
//! erro aparece na página do touchpad.
//!
//! O `SendInput` do Windows não alcança janelas de programas rodando como
//! administrador quando este aplicativo roda como usuário comum (UIPI). Isso
//! fica como está até a decisão sobre o driver (issue 16).

use enigo::{Axis, Button, Coordinate, Direction, Enigo, Mouse as _, Settings};

use ds_nucleo::toque::{Botao, Evento};

/// Um "dente" da roda do mouse, na unidade de [`Evento::Rolar`].
const DENTE_DA_RODA: i32 = 120;

/// Ponteiro do sistema, aberto na primeira vez que é preciso.
pub struct Ponteiro {
    enigo: Option<Enigo>,
    /// Se o pedido de permissão já foi mostrado nesta abertura do aplicativo.
    ja_pediu: bool,
    resto_vertical: i32,
    resto_horizontal: i32,
}

impl Ponteiro {
    /// Ainda sem falar com o sistema.
    pub const fn novo() -> Self {
        Self {
            enigo: None,
            ja_pediu: false,
            resto_vertical: 0,
            resto_horizontal: 0,
        }
    }

    /// Entrega os eventos em ordem. Para no primeiro que o sistema recusar.
    ///
    /// # Errors
    ///
    /// A mensagem do sistema, em texto para a interface.
    pub fn aplicar(&mut self, eventos: impl Iterator<Item = Evento>) -> Result<(), String> {
        for evento in eventos {
            match evento {
                Evento::Mover { dx, dy } => {
                    self.sistema()?
                        .move_mouse(dx, dy, Coordinate::Rel)
                        .map_err(|e| format!("mover o ponteiro: {e}"))?;
                }
                Evento::Rolar {
                    vertical,
                    horizontal,
                } => self.rolar(vertical, horizontal)?,
                Evento::Botao { botao, apertado } => {
                    let botao = match botao {
                        Botao::Esquerdo => Button::Left,
                        Botao::Direito => Button::Right,
                    };
                    let direcao = if apertado {
                        Direction::Press
                    } else {
                        Direction::Release
                    };
                    self.sistema()?
                        .button(botao, direcao)
                        .map_err(|e| format!("botão do mouse: {e}"))?;
                }
            }
        }
        Ok(())
    }

    /// O `enigo` só rola em dentes inteiros; o que sobra fica para a próxima.
    /// Rolagem suave, em frações de dente, fica para depois.
    fn rolar(&mut self, vertical: i32, horizontal: i32) -> Result<(), String> {
        self.resto_vertical = self.resto_vertical.saturating_add(vertical);
        self.resto_horizontal = self.resto_horizontal.saturating_add(horizontal);
        let dentes_verticais = self.resto_vertical / DENTE_DA_RODA;
        let dentes_horizontais = self.resto_horizontal / DENTE_DA_RODA;
        self.resto_vertical %= DENTE_DA_RODA;
        self.resto_horizontal %= DENTE_DA_RODA;
        if dentes_verticais != 0 {
            // No `enigo`, positivo rola para baixo; no núcleo, para cima.
            self.sistema()?
                .scroll(dentes_verticais.saturating_neg(), Axis::Vertical)
                .map_err(|e| format!("rolar: {e}"))?;
        }
        if dentes_horizontais != 0 {
            self.sistema()?
                .scroll(dentes_horizontais, Axis::Horizontal)
                .map_err(|e| format!("rolar: {e}"))?;
        }
        Ok(())
    }

    fn sistema(&mut self) -> Result<&mut Enigo, String> {
        if self.enigo.is_none() {
            let enigo = Enigo::new(&self.ajustes_da_abertura())
                .map_err(|e| format!("o sistema não deixou controlar o mouse: {e}"))?;
            self.enigo = Some(enigo);
        }
        self.enigo
            .as_mut()
            .ok_or_else(|| "o ponteiro do sistema não abriu".to_owned())
    }

    /// Os ajustes de cada tentativa de abrir o ponteiro.
    ///
    /// No macOS, abrir sem a permissão de Acessibilidade faz o sistema
    /// mostrar o pedido. A abertura é tentada de novo a cada toque enquanto
    /// falhar, então só a primeira tentativa pede: as seguintes conferem em
    /// silêncio se a permissão já foi dada. Nos outros sistemas a opção não
    /// faz nada.
    fn ajustes_da_abertura(&mut self) -> Settings {
        let pedir = !self.ja_pediu;
        self.ja_pediu = true;
        Settings {
            open_prompt_to_get_permissions: pedir,
            ..Settings::default()
        }
    }
}

#[cfg(test)]
mod testes {
    use super::Ponteiro;

    #[test]
    fn so_a_primeira_tentativa_de_abrir_pede_a_permissao() {
        let mut ponteiro = Ponteiro::novo();
        assert!(
            ponteiro
                .ajustes_da_abertura()
                .open_prompt_to_get_permissions
        );
        assert!(
            !ponteiro
                .ajustes_da_abertura()
                .open_prompt_to_get_permissions
        );
        assert!(
            !ponteiro
                .ajustes_da_abertura()
                .open_prompt_to_get_permissions
        );
    }
}
