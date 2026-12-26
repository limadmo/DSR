//! Os monitores: levar a imagem, o som e o HDR da mesa para a TV pelo
//! controle (cartão DIE-229).
//!
//! Uma **cena** guarda em quais monitores há imagem, a resolução, o HDR e a
//! saída de som. Segurar L1, R1 e um lado do direcional por 2 segundos leva a
//! uma cena, também dentro de um jogo; sem um ✕ em 15 segundos, a imagem volta
//! sozinha.
//!
//! - [`cenas`] e [`arquivo`]: o que é uma cena, e onde elas ficam;
//! - [`computador`]: os monitores e as saídas de som que há, e o que uma cena
//!   quer dizer neles;
//! - [`gesto`]: L1, R1 e o direcional;
//! - [`troca`]: guardar, trocar, perguntar e voltar;
//! - [`volta`]: quem devolve a imagem se o DSR cair no meio;
//! - [`trabalho`]: a thread que junta tudo isso ao controle e à tela;
//! - [`mensagens`] e [`avisos`]: o que vai à tela e ao aviso por cima do jogo;
//! - [`imaginaria`]: o computador de mentira, para a demonstração e os testes.
//!
//! O que cada sistema faz do seu jeito fica em [`crate::sistema::monitores`].

pub mod arquivo;
pub mod avisos;
pub mod cenas;
pub mod computador;
pub mod gesto;
pub mod imaginaria;
pub mod mensagens;
pub mod trabalho;
pub mod troca;
pub mod volta;
