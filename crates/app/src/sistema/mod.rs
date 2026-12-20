//! O que muda de um sistema para outro (issue 50).
//!
//! O código do aplicativo é um só para Windows, Linux e macOS. O que cada
//! sistema faz do seu jeito mora aqui, num arquivo por sistema, e os três
//! oferecem as mesmas coisas com os mesmos nomes. O resto do aplicativo usa
//! `sistema::…` sem saber em qual está, e levar o aplicativo a outro sistema
//! é preencher o arquivo dele.
//!
//! Aqui não entra regra do aplicativo: só a resposta de cada sistema. O que
//! fazer com a resposta fica no código comum (para o vídeo, em
//! [`crate::video`]).
//!
//! Por ora só a escolha da API de vídeo passa por aqui. O que já existia
//! separado por sistema dentro dos outros módulos (começo com o sistema, som
//! do PC, controle virtual) vem para cá na issue 50.

#[cfg(not(any(windows, target_os = "macos")))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(not(any(windows, target_os = "macos")))]
use linux as deste;
#[cfg(target_os = "macos")]
use macos as deste;
#[cfg(windows)]
use windows as deste;

pub use deste::APIS_DE_VIDEO;
