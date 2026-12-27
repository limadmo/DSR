//! Linha de comando: `ds-sonda [--indice N] <comando> [argumentos]`.

use ds_nucleo::gatilho::EfeitoGatilho;
use ds_nucleo::saida::{Cor, ModoDeVibracao, SaidaDeAudio};
use ds_nucleo::som::{self, Destino};

use crate::audio;
use crate::falha::Falha;
use crate::haptica::{AMPLITUDE_MAXIMA, AMPLITUDE_PADRAO, Junto, Lado, Pedido};
use crate::tocar;

/// Texto de ajuda.
pub(crate) const AJUDA: &str = "\
Uso: ds-sonda [--indice N] <comando> [argumentos]

Comandos:
  listar                  lista as entradas HID do DualSense e diz qual a sonda usa
  ler [segundos]          lê a calibração e os relatórios de entrada (padrão: 3 s)
                          e confere o que o núcleo entendeu
  luz <R> <G> <B>         muda a cor da barra de luz (cada valor de 0 a 255);
                          com --sem-liberar, manda só a cor, sem a liberação antes
  mudo <aceso|apagado>    acende ou apaga a luz do botão de mudo
  microfone <mudo|aberto> põe o microfone do controle no mudo ou tira do mudo,
                          sem mexer na luz do botão
  som <fone|mono|ambos|alto-falante>
                          escolhe onde tocam os canais 1 e 2 do áudio do controle
  volume <alto-falante|fone> <N>
                          volume do alto-falante (0 a 255) ou do fone (0 a 127)
  versao                  lê a versão do controle e diz o modo de vibração indicado
  vibrar [ms] [--modo M]  liga os dois motores em força média por ms milissegundos
                          (padrão: 300) e desliga; M é classico (padrão) ou v2
  gatilho <efeito>        aplica o efeito nos dois gatilhos:
                          desligado, resistencia, arma ou vibracao
  leds <0-31>             acende os LEDs de jogador, um bit por LED
  haptica [lado] [ms] [hz]
                          experimento, só por Bluetooth: manda um tom aos atuadores
                          de háptica; lado é ambos (padrão), esquerdo ou direito;
                          padrões: 1500 ms e 150 Hz. Opções só deste comando:
                          --amplitude N    pico do tom, de 1 a 127 (padrão: 100)
                          --sem-neutro     não manda o estado neutro antes do tom
                          --lendo          lê os relatórios de entrada durante o tom
                          --com-comandos   manda cor e efeito de gatilho durante o tom
  tocar [destino] [ms] [hz]
                          experimento, só por Bluetooth: manda um tom em Opus ao
                          controle; destino é alto-falante (padrão, sub-pacote 0x13),
                          ps5 (0x15) ou fone (0x16); padrões: 2000 ms e 440 Hz.
                          Opções só deste comando:
                          --volume N       volume pedido ao controle (padrão: 100)
                          --reserva N      reserva de som pedida ao controle, de 0 a 255
                                           (padrão: 255); com pouca, o som pode picotar
                          --ambiente       no lugar do tom, um som ambiente sintetizado
  escutar [ms]            experimento, só por Bluetooth: liga o microfone do controle,
                          capta (padrão: 6000 ms), mede o nível e grava escuta.wav
                          na pasta atual
  audio listar            mostra o áudio do controle (só existe por USB)
  audio tom <canal> [ms] [hz]
                          toca um tom num canal só da saída de áudio do controle;
                          padrões: 1500 ms e 440 Hz
  audio ouvir [ms]        capta o microfone do controle e mede o nível (padrão: 3000 ms)
  ajuda                  mostra este texto

Opções:
  --indice N              usa a entrada N de `listar` em vez da escolha automática
";

/// Segundos de leitura quando `ler` vem sem número.
const SEGUNDOS_PADRAO: u64 = 3;
/// Maior leitura aceita, em segundos.
const SEGUNDOS_MAXIMO: u64 = 3600;
/// Milissegundos de vibração quando `vibrar` vem sem número.
const MILISSEGUNDOS_PADRAO: u64 = 300;
/// Maior vibração aceita, em milissegundos.
const MILISSEGUNDOS_MAXIMO: u64 = 10_000;
/// Milissegundos do tom de háptica quando `haptica` vem sem número.
const HAPTICA_MILISSEGUNDOS_PADRAO: u64 = 1500;
/// Frequência do tom de háptica quando `haptica` vem sem ela.
const HAPTICA_HERTZ_PADRAO: u64 = 150;
/// Maior tom de háptica aceito, em milissegundos.
const HAPTICA_MILISSEGUNDOS_MAXIMO: u64 = 60_000;
/// Maior frequência aceita: metade das 3000 amostras por segundo.
const HAPTICA_HERTZ_MAXIMO: u64 = 1500;
/// Milissegundos de captação quando `escutar` vem sem número.
const ESCUTAR_MILISSEGUNDOS_PADRAO: u64 = 6000;
/// Maior captação aceita em `escutar`, em milissegundos.
const ESCUTAR_MILISSEGUNDOS_MAXIMO: u64 = 30_000;
/// Milissegundos do tom quando `tocar` vem sem número.
const TOCAR_MILISSEGUNDOS_PADRAO: u64 = 2000;
/// Frequência do tom quando `tocar` vem sem ela.
const TOCAR_HERTZ_PADRAO: u64 = 440;
/// Maior tom aceito em `tocar`, em milissegundos.
const TOCAR_MILISSEGUNDOS_MAXIMO: u64 = 30_000;
/// Faixa de frequência aceita em `tocar`.
const TOCAR_HERTZ_MINIMO: u64 = 50;
/// Maior frequência aceita em `tocar`.
const TOCAR_HERTZ_MAXIMO: u64 = 15_000;
/// Milissegundos do tom de áudio quando `audio tom` vem sem número.
const AUDIO_MILISSEGUNDOS_PADRAO: u64 = 1500;
/// Frequência do tom de áudio quando `audio tom` vem sem ela.
const AUDIO_HERTZ_PADRAO: u64 = 440;
/// Maior frequência aceita no tom de áudio.
const AUDIO_HERTZ_MAXIMO: u64 = 20_000;
/// Milissegundos de captação quando `audio ouvir` vem sem número.
const AUDIO_CAPTACAO_PADRAO: u64 = 3000;
/// Maior tom ou captação de áudio aceitos, em milissegundos.
const AUDIO_MILISSEGUNDOS_MAXIMO: u64 = 60_000;
/// Força média dos motores, de 0 a 255.
pub(crate) const FORCA_MEDIA_DOS_MOTORES: u8 = 128;

/// O que a sonda vai fazer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Comando {
    /// Lista as entradas HID do DualSense.
    Listar,
    /// Lê calibração e relatórios de entrada.
    Ler {
        /// Por quanto tempo ler.
        segundos: u64,
    },
    /// Muda a barra de luz.
    Luz {
        /// Cor pedida.
        cor: Cor,
        /// Manda a liberação da barra de luz antes da cor.
        liberar: bool,
    },
    /// Acende ou apaga o LED do botão de mudo.
    Mudo {
        /// Aceso ou apagado.
        aceso: bool,
    },
    /// Põe o microfone no mudo ou tira do mudo.
    Microfone {
        /// No mudo ou aberto.
        mudo: bool,
    },
    /// Escolhe onde tocam os canais 1 e 2 do áudio do controle.
    Som {
        /// Fone, alto-falante ou os dois.
        saida: SaidaDeAudio,
    },
    /// Muda o volume do alto-falante ou do fone do controle.
    Volume {
        /// Verdadeiro para o fone, falso para o alto-falante.
        do_fone: bool,
        /// Volume pedido.
        volume: u8,
    },
    /// Lê a versão do controle.
    Versao,
    /// Liga os motores, espera e desliga.
    Vibrar {
        /// Por quanto tempo vibrar.
        milissegundos: u64,
        /// Como o controle interpreta os motores.
        modo: ModoDeVibracao,
    },
    /// Aplica um efeito nos dois gatilhos.
    Gatilho {
        /// Nome do efeito, como foi pedido.
        nome: &'static str,
        /// Efeito montado pelo núcleo.
        efeito: EfeitoGatilho,
    },
    /// Acende os LEDs de jogador.
    Leds {
        /// Um bit por LED, de 0 a 31.
        leds: u8,
    },
    /// Manda um tom aos atuadores de háptica, por Bluetooth.
    Haptica(Pedido),
    /// Manda um tom em Opus ao alto-falante ou ao fone, por Bluetooth.
    Tocar(tocar::Pedido),
    /// Capta o microfone do controle, por Bluetooth.
    Escutar {
        /// Por quanto tempo captar.
        milissegundos: u64,
    },
    /// Usa o dispositivo de áudio do controle, que só existe por USB.
    Audio(audio::Pedido),
    /// Mostra a ajuda.
    Ajuda,
}

/// Comando e opções lidos da linha de comando.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Opcoes {
    /// Entrada HID escolhida à mão, pelo número de `listar`.
    pub(crate) indice: Option<usize>,
    /// O que fazer.
    pub(crate) comando: Comando,
}

/// Lê os argumentos, sem o nome do programa.
///
/// # Errors
///
/// [`Falha::uso`] com o motivo quando algo não confere.
pub(crate) fn interpretar(argumentos: &[String]) -> Result<Opcoes, Falha> {
    let mut indice = None;
    let mut modo = None;
    let mut sem_liberar = false;
    let mut amplitude = None;
    let mut sem_neutro = false;
    let mut lendo = false;
    let mut com_comandos = false;
    let mut volume = None;
    let mut reserva = None;
    let mut ambiente = false;
    let mut posicionais: Vec<&str> = Vec::new();
    let mut resto = argumentos.iter();
    while let Some(argumento) = resto.next() {
        match argumento.as_str() {
            "--indice" => {
                let valor = resto
                    .next()
                    .ok_or_else(|| Falha::uso("--indice precisa de um número"))?;
                indice = Some(valor.parse::<usize>().map_err(|_| {
                    Falha::uso(format!("--indice: \"{valor}\" não é um número válido"))
                })?);
            }
            "--modo" => {
                let valor = resto
                    .next()
                    .ok_or_else(|| Falha::uso("--modo precisa de classico ou v2"))?;
                modo = Some(match valor.as_str() {
                    "classico" => ModoDeVibracao::Classico,
                    "v2" => ModoDeVibracao::V2,
                    outro => {
                        return Err(Falha::uso(format!(
                            "--modo: \"{outro}\" não existe; use classico ou v2"
                        )));
                    }
                });
            }
            "--sem-liberar" => sem_liberar = true,
            "--amplitude" => {
                let valor = resto
                    .next()
                    .ok_or_else(|| Falha::uso("--amplitude precisa de um número"))?;
                amplitude = Some(
                    valor
                        .parse::<u8>()
                        .ok()
                        .filter(|a| (1..=AMPLITUDE_MAXIMA).contains(a))
                        .ok_or_else(|| {
                            Falha::uso(format!(
                                "--amplitude: \"{valor}\" não é um número de 1 a {AMPLITUDE_MAXIMA}"
                            ))
                        })?,
                );
            }
            "--volume" => {
                let valor = resto
                    .next()
                    .ok_or_else(|| Falha::uso("--volume precisa de um número"))?;
                volume = Some(byte(valor, "--volume")?);
            }
            "--reserva" => {
                let valor = resto
                    .next()
                    .ok_or_else(|| Falha::uso("--reserva precisa de um número"))?;
                reserva = Some(byte(valor, "--reserva")?);
            }
            "--ambiente" => ambiente = true,
            "--sem-neutro" => sem_neutro = true,
            "--lendo" => lendo = true,
            "--com-comandos" => com_comandos = true,
            "-h" | "--help" | "--ajuda" => posicionais.push("ajuda"),
            outro if outro.starts_with("--") => {
                return Err(Falha::uso(format!("opção desconhecida: {outro}")));
            }
            outro => posicionais.push(outro),
        }
    }

    let (nome, parametros) = posicionais
        .split_first()
        .map_or(("ajuda", &[][..]), |(nome, parametros)| (*nome, parametros));

    let comando = match nome {
        "listar" => {
            sem_parametros(nome, parametros)?;
            Comando::Listar
        }
        "ler" => Comando::Ler {
            segundos: opcional(parametros, nome, SEGUNDOS_PADRAO, 1..=SEGUNDOS_MAXIMO)?,
        },
        "luz" => match parametros {
            [r, g, b] => Comando::Luz {
                cor: Cor {
                    vermelho: byte(r, "R")?,
                    verde: byte(g, "G")?,
                    azul: byte(b, "B")?,
                },
                liberar: !sem_liberar,
            },
            _ => return Err(Falha::uso("luz precisa de três números: R G B")),
        },
        "vibrar" => Comando::Vibrar {
            milissegundos: opcional(
                parametros,
                nome,
                MILISSEGUNDOS_PADRAO,
                1..=MILISSEGUNDOS_MAXIMO,
            )?,
            modo: modo.unwrap_or(ModoDeVibracao::Classico),
        },
        "gatilho" => match parametros {
            [efeito] => gatilho(efeito)?,
            _ => {
                return Err(Falha::uso(
                    "gatilho precisa de um efeito: desligado, resistencia, arma ou vibracao",
                ));
            }
        },
        "leds" => match parametros {
            [valor] => {
                let leds = byte(valor, "leds")?;
                if leds > 31 {
                    return Err(Falha::uso(format!("leds: {leds} passa de 31")));
                }
                Comando::Leds { leds }
            }
            _ => return Err(Falha::uso("leds precisa de um número de 0 a 31")),
        },
        "haptica" => {
            let (lado, numeros) = match parametros {
                [primeiro, resto @ ..] => match Lado::do_nome(primeiro) {
                    Some(lado) => (lado, resto),
                    None => (Lado::Ambos, parametros),
                },
                [] => (Lado::Ambos, parametros),
            };
            let (duracao, frequencia) = match numeros {
                [] => (&[][..], &[][..]),
                [_] => (numeros, &[][..]),
                [_, _] => numeros.split_at(1),
                _ => {
                    return Err(Falha::uso(
                        "haptica recebe no máximo: lado, milissegundos e hertz",
                    ));
                }
            };
            let junto = match (lendo, com_comandos) {
                (true, true) => {
                    return Err(Falha::uso(
                        "--lendo e --com-comandos não valem juntos: use um por vez",
                    ));
                }
                (true, false) => Junto::Leitura,
                (false, true) => Junto::Comandos,
                (false, false) => Junto::Nada,
            };
            Comando::Haptica(Pedido {
                lado,
                milissegundos: opcional(
                    duracao,
                    nome,
                    HAPTICA_MILISSEGUNDOS_PADRAO,
                    1..=HAPTICA_MILISSEGUNDOS_MAXIMO,
                )?,
                hertz: opcional(
                    frequencia,
                    nome,
                    HAPTICA_HERTZ_PADRAO,
                    1..=HAPTICA_HERTZ_MAXIMO,
                )?,
                amplitude: amplitude.unwrap_or(AMPLITUDE_PADRAO),
                neutro: !sem_neutro,
                junto,
            })
        }
        "tocar" => {
            let (destino, numeros) = match parametros {
                [primeiro, resto @ ..] => match tocar::destino_do_nome(primeiro) {
                    Some(destino) => (destino, resto),
                    None => (Destino::AltoFalante, parametros),
                },
                [] => (Destino::AltoFalante, parametros),
            };
            let (duracao, frequencia) = match numeros {
                [] => (&[][..], &[][..]),
                [_] => (numeros, &[][..]),
                [_, _] => numeros.split_at(1),
                _ => {
                    return Err(Falha::uso(
                        "tocar recebe no máximo: destino, milissegundos e hertz",
                    ));
                }
            };
            Comando::Tocar(tocar::Pedido {
                destino,
                milissegundos: opcional(
                    duracao,
                    nome,
                    TOCAR_MILISSEGUNDOS_PADRAO,
                    1..=TOCAR_MILISSEGUNDOS_MAXIMO,
                )?,
                hertz: opcional(
                    frequencia,
                    nome,
                    TOCAR_HERTZ_PADRAO,
                    TOCAR_HERTZ_MINIMO..=TOCAR_HERTZ_MAXIMO,
                )?,
                volume: volume.unwrap_or(tocar::VOLUME_PADRAO),
                reserva: reserva.unwrap_or(som::RESERVA),
                ambiente,
            })
        }
        "escutar" => Comando::Escutar {
            milissegundos: opcional(
                parametros,
                nome,
                ESCUTAR_MILISSEGUNDOS_PADRAO,
                1..=ESCUTAR_MILISSEGUNDOS_MAXIMO,
            )?,
        },
        "mudo" => match parametros {
            ["aceso"] => Comando::Mudo { aceso: true },
            ["apagado"] => Comando::Mudo { aceso: false },
            _ => return Err(Falha::uso("mudo precisa de aceso ou apagado")),
        },
        "microfone" => match parametros {
            ["mudo"] => Comando::Microfone { mudo: true },
            ["aberto"] => Comando::Microfone { mudo: false },
            _ => return Err(Falha::uso("microfone precisa de mudo ou aberto")),
        },
        "som" => match parametros {
            ["fone"] => Comando::Som {
                saida: SaidaDeAudio::Fone,
            },
            ["mono"] => Comando::Som {
                saida: SaidaDeAudio::FoneMono,
            },
            ["ambos"] => Comando::Som {
                saida: SaidaDeAudio::FoneEAltoFalante,
            },
            ["alto-falante"] => Comando::Som {
                saida: SaidaDeAudio::AltoFalante,
            },
            _ => {
                return Err(Falha::uso(
                    "som precisa de fone, mono, ambos ou alto-falante",
                ));
            }
        },
        "volume" => match parametros {
            ["alto-falante", valor] => Comando::Volume {
                do_fone: false,
                volume: byte(valor, "volume")?,
            },
            ["fone", valor] => {
                let volume = byte(valor, "volume")?;
                if volume > 127 {
                    return Err(Falha::uso(format!(
                        "volume: {volume} passa de 127, o máximo do fone"
                    )));
                }
                Comando::Volume {
                    do_fone: true,
                    volume,
                }
            }
            _ => {
                return Err(Falha::uso(
                    "volume precisa de alto-falante ou fone e de um número",
                ));
            }
        },
        "versao" => {
            sem_parametros(nome, parametros)?;
            Comando::Versao
        }
        "audio" => Comando::Audio(audio(parametros)?),
        "ajuda" => Comando::Ajuda,
        outro => return Err(Falha::uso(format!("comando desconhecido: {outro}"))),
    };

    if modo.is_some() && !matches!(comando, Comando::Vibrar { .. }) {
        return Err(Falha::uso("--modo só vale para vibrar"));
    }
    if sem_liberar && !matches!(comando, Comando::Luz { .. }) {
        return Err(Falha::uso("--sem-liberar só vale para luz"));
    }
    if (amplitude.is_some() || sem_neutro || lendo || com_comandos)
        && !matches!(comando, Comando::Haptica(_))
    {
        return Err(Falha::uso(
            "--amplitude, --sem-neutro, --lendo e --com-comandos só valem para haptica",
        ));
    }
    if (volume.is_some() || reserva.is_some() || ambiente) && !matches!(comando, Comando::Tocar(_))
    {
        return Err(Falha::uso(
            "--volume, --reserva e --ambiente só valem para tocar",
        ));
    }
    Ok(Opcoes { indice, comando })
}

fn sem_parametros(nome: &str, parametros: &[&str]) -> Result<(), Falha> {
    if parametros.is_empty() {
        Ok(())
    } else {
        Err(Falha::uso(format!("{nome} não recebe argumentos")))
    }
}

/// Número opcional único, dentro de uma faixa.
fn opcional(
    parametros: &[&str],
    nome: &str,
    padrao: u64,
    faixa: std::ops::RangeInclusive<u64>,
) -> Result<u64, Falha> {
    let valor = match parametros {
        [] => return Ok(padrao),
        [texto] => texto
            .parse::<u64>()
            .map_err(|_| Falha::uso(format!("{nome}: \"{texto}\" não é um número válido")))?,
        _ => return Err(Falha::uso(format!("{nome} recebe no máximo um número"))),
    };
    if faixa.contains(&valor) {
        Ok(valor)
    } else {
        Err(Falha::uso(format!(
            "{nome}: {valor} fora da faixa de {} a {}",
            faixa.start(),
            faixa.end()
        )))
    }
}

fn byte(texto: &str, nome: &str) -> Result<u8, Falha> {
    texto
        .parse::<u8>()
        .map_err(|_| Falha::uso(format!("{nome}: \"{texto}\" não é um número de 0 a 255")))
}

/// Lê o que vem depois de `audio`.
fn audio(parametros: &[&str]) -> Result<audio::Pedido, Falha> {
    match parametros {
        ["listar"] => Ok(audio::Pedido::Listar),
        ["tom", canal, numeros @ ..] => {
            let canal = canal
                .parse::<u16>()
                .ok()
                .filter(|c| *c >= 1)
                .ok_or_else(|| {
                    Falha::uso(format!(
                        "audio tom: \"{canal}\" não é um canal; conte a partir de 1"
                    ))
                })?;
            let (duracao, frequencia) = match numeros {
                [] => (&[][..], &[][..]),
                [_] => (numeros, &[][..]),
                [_, _] => numeros.split_at(1),
                _ => {
                    return Err(Falha::uso(
                        "audio tom recebe no máximo: canal, milissegundos e hertz",
                    ));
                }
            };
            Ok(audio::Pedido::Tom {
                canal,
                milissegundos: opcional(
                    duracao,
                    "audio tom",
                    AUDIO_MILISSEGUNDOS_PADRAO,
                    1..=AUDIO_MILISSEGUNDOS_MAXIMO,
                )?,
                hertz: opcional(
                    frequencia,
                    "audio tom",
                    AUDIO_HERTZ_PADRAO,
                    1..=AUDIO_HERTZ_MAXIMO,
                )?,
            })
        }
        ["ouvir", numeros @ ..] => Ok(audio::Pedido::Ouvir {
            milissegundos: opcional(
                numeros,
                "audio ouvir",
                AUDIO_CAPTACAO_PADRAO,
                1..=AUDIO_MILISSEGUNDOS_MAXIMO,
            )?,
        }),
        _ => Err(Falha::uso(
            "audio precisa de: listar, tom <canal> [ms] [hz] ou ouvir [ms]",
        )),
    }
}

/// Efeitos com parâmetros médios: começam na zona 3 do curso, força 5 de 8.
fn gatilho(nome: &str) -> Result<Comando, Falha> {
    let (nome, efeito): (&'static str, _) = match nome {
        "desligado" => ("desligado", Ok(EfeitoGatilho::desligado())),
        "resistencia" => ("resistencia", EfeitoGatilho::resistencia(3, 5)),
        "arma" => ("arma", EfeitoGatilho::arma(3, 6, 5)),
        "vibracao" => ("vibracao", EfeitoGatilho::vibracao(3, 5, 30)),
        outro => {
            return Err(Falha::uso(format!(
                "efeito desconhecido: {outro}; use desligado, resistencia, arma ou vibracao"
            )));
        }
    };
    let efeito = efeito
        .map_err(|e| Falha::uso(format!("o núcleo recusou os parâmetros de {nome}: {e:?}")))?;
    Ok(Comando::Gatilho { nome, efeito })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ler(texto: &str) -> Result<Opcoes, Falha> {
        let argumentos: Vec<String> = texto.split_whitespace().map(String::from).collect();
        interpretar(&argumentos)
    }

    #[test]
    fn sem_argumentos_mostra_a_ajuda() {
        assert_eq!(ler("").unwrap().comando, Comando::Ajuda);
    }

    #[test]
    fn ler_com_e_sem_segundos() {
        assert_eq!(ler("ler").unwrap().comando, Comando::Ler { segundos: 3 });
        assert_eq!(
            ler("ler 10").unwrap().comando,
            Comando::Ler { segundos: 10 }
        );
        assert!(ler("ler 0").is_err());
        assert!(ler("ler x").is_err());
    }

    #[test]
    fn luz_precisa_de_tres_bytes() {
        let cor = Cor {
            vermelho: 0,
            verde: 0,
            azul: 255,
        };
        assert_eq!(
            ler("luz 0 0 255").unwrap().comando,
            Comando::Luz { cor, liberar: true }
        );
        assert_eq!(
            ler("luz 0 0 255 --sem-liberar").unwrap().comando,
            Comando::Luz {
                cor,
                liberar: false
            }
        );
        assert!(ler("leds 1 --sem-liberar").is_err());
        assert!(ler("luz 0 0 256").is_err());
        assert!(ler("luz 0 0").is_err());
    }

    #[test]
    fn vibrar_aceita_modo_em_qualquer_posicao() {
        assert_eq!(
            ler("--modo v2 vibrar 500").unwrap().comando,
            Comando::Vibrar {
                milissegundos: 500,
                modo: ModoDeVibracao::V2
            }
        );
        assert_eq!(
            ler("vibrar").unwrap().comando,
            Comando::Vibrar {
                milissegundos: 300,
                modo: ModoDeVibracao::Classico
            }
        );
        assert!(ler("vibrar --modo v3").is_err());
        assert!(ler("luz 1 2 3 --modo v2").is_err());
    }

    #[test]
    fn leds_e_indice() {
        let o = ler("--indice 1 leds 21").unwrap();
        assert_eq!(o.indice, Some(1));
        assert_eq!(o.comando, Comando::Leds { leds: 21 });
        assert!(ler("leds 32").is_err());
    }

    fn pedido(lado: Lado, milissegundos: u64, hertz: u64) -> Pedido {
        Pedido {
            lado,
            milissegundos,
            hertz,
            amplitude: 100,
            neutro: true,
            junto: Junto::Nada,
        }
    }

    #[test]
    fn haptica_aceita_lado_duracao_e_frequencia_opcionais() {
        assert_eq!(
            ler("haptica").unwrap().comando,
            Comando::Haptica(pedido(Lado::Ambos, 1500, 150))
        );
        assert_eq!(
            ler("haptica esquerdo 800 200").unwrap().comando,
            Comando::Haptica(pedido(Lado::Esquerdo, 800, 200))
        );
        assert_eq!(
            ler("haptica 500").unwrap().comando,
            Comando::Haptica(pedido(Lado::Ambos, 500, 150))
        );
        assert_eq!(
            ler("haptica 30000").unwrap().comando,
            Comando::Haptica(pedido(Lado::Ambos, 30_000, 150))
        );
        assert!(ler("haptica 60001").is_err());
        assert!(ler("haptica direito 500 9999").is_err());
        assert!(ler("haptica cima").is_err());
        assert!(ler("haptica ambos 1 2 3").is_err());
    }

    #[test]
    fn tocar_aceita_destino_duracao_frequencia_e_volume() {
        let pedido = |destino, milissegundos, hertz, volume| {
            Comando::Tocar(tocar::Pedido {
                destino,
                milissegundos,
                hertz,
                volume,
                reserva: som::RESERVA,
                ambiente: false,
            })
        };
        assert_eq!(
            ler("tocar").unwrap().comando,
            pedido(Destino::AltoFalante, 2000, 440, 100)
        );
        assert_eq!(
            ler("tocar ps5 1000 880 --volume 80").unwrap().comando,
            pedido(Destino::FoneEAltoFalante, 1000, 880, 80)
        );
        assert_eq!(
            ler("tocar fone 500").unwrap().comando,
            pedido(Destino::Fone, 500, 440, 100)
        );
        assert!(ler("tocar 30001").is_err());
        assert!(ler("tocar alto-falante 500 20").is_err());
        assert!(ler("tocar caixa").is_err());
        assert!(ler("tocar --volume").is_err());
        assert!(ler("haptica --volume 50").is_err());
        assert_eq!(
            ler("tocar 8000 --ambiente").unwrap().comando,
            Comando::Tocar(tocar::Pedido {
                destino: Destino::AltoFalante,
                milissegundos: 8000,
                hertz: 440,
                volume: 100,
                reserva: som::RESERVA,
                ambiente: true,
            })
        );
        assert_eq!(
            ler("tocar 8000 --reserva 64").unwrap().comando,
            Comando::Tocar(tocar::Pedido {
                destino: Destino::AltoFalante,
                milissegundos: 8000,
                hertz: 440,
                volume: 100,
                reserva: 64,
                ambiente: false,
            })
        );
        assert!(ler("tocar --reserva 256").is_err());
        assert!(ler("haptica --reserva 64").is_err());
        assert!(ler("luz 0 0 255 --ambiente").is_err());
    }

    #[test]
    fn escutar_com_e_sem_duracao() {
        assert_eq!(
            ler("escutar").unwrap().comando,
            Comando::Escutar {
                milissegundos: 6000
            }
        );
        assert_eq!(
            ler("escutar 3000").unwrap().comando,
            Comando::Escutar {
                milissegundos: 3000
            }
        );
        assert!(ler("escutar 0").is_err());
        assert!(ler("escutar 30001").is_err());
        assert!(ler("escutar 1 2").is_err());
    }

    #[test]
    fn haptica_aceita_as_opcoes_dos_testes_de_uso_real() {
        assert_eq!(
            ler("haptica 2000 --amplitude 15 --sem-neutro")
                .unwrap()
                .comando,
            Comando::Haptica(Pedido {
                amplitude: 15,
                neutro: false,
                ..pedido(Lado::Ambos, 2000, 150)
            })
        );
        assert_eq!(
            ler("haptica --lendo").unwrap().comando,
            Comando::Haptica(Pedido {
                junto: Junto::Leitura,
                ..pedido(Lado::Ambos, 1500, 150)
            })
        );
        assert_eq!(
            ler("haptica --com-comandos").unwrap().comando,
            Comando::Haptica(Pedido {
                junto: Junto::Comandos,
                ..pedido(Lado::Ambos, 1500, 150)
            })
        );
        assert!(ler("haptica --lendo --com-comandos").is_err());
        assert!(ler("haptica --amplitude 0").is_err());
        assert!(ler("haptica --amplitude 128").is_err());
        assert!(ler("haptica --amplitude").is_err());
        assert!(ler("vibrar --amplitude 50").is_err());
        assert!(ler("ler --lendo").is_err());
    }

    #[test]
    fn mudo_e_versao() {
        assert_eq!(
            ler("mudo aceso").unwrap().comando,
            Comando::Mudo { aceso: true }
        );
        assert_eq!(
            ler("mudo apagado").unwrap().comando,
            Comando::Mudo { aceso: false }
        );
        assert!(ler("mudo").is_err());
        assert!(ler("mudo talvez").is_err());
        assert_eq!(
            ler("microfone mudo").unwrap().comando,
            Comando::Microfone { mudo: true }
        );
        assert_eq!(
            ler("microfone aberto").unwrap().comando,
            Comando::Microfone { mudo: false }
        );
        assert!(ler("microfone").is_err());
        assert!(ler("microfone aceso").is_err());
        assert_eq!(
            ler("som alto-falante").unwrap().comando,
            Comando::Som {
                saida: SaidaDeAudio::AltoFalante
            }
        );
        assert_eq!(
            ler("som ambos").unwrap().comando,
            Comando::Som {
                saida: SaidaDeAudio::FoneEAltoFalante
            }
        );
        assert!(ler("som").is_err());
        assert!(ler("som caixa").is_err());
        assert_eq!(
            ler("volume alto-falante 100").unwrap().comando,
            Comando::Volume {
                do_fone: false,
                volume: 100
            }
        );
        assert_eq!(
            ler("volume fone 127").unwrap().comando,
            Comando::Volume {
                do_fone: true,
                volume: 127
            }
        );
        assert!(ler("volume fone 128").is_err());
        assert!(ler("volume alto-falante 256").is_err());
        assert!(ler("volume alto-falante").is_err());
        assert_eq!(ler("versao").unwrap().comando, Comando::Versao);
        assert!(ler("versao 1").is_err());
    }

    #[test]
    fn audio_listar_tom_e_ouvir() {
        assert_eq!(
            ler("audio listar").unwrap().comando,
            Comando::Audio(audio::Pedido::Listar)
        );
        assert_eq!(
            ler("audio tom 3").unwrap().comando,
            Comando::Audio(audio::Pedido::Tom {
                canal: 3,
                milissegundos: 1500,
                hertz: 440
            })
        );
        assert_eq!(
            ler("audio tom 4 2000 60").unwrap().comando,
            Comando::Audio(audio::Pedido::Tom {
                canal: 4,
                milissegundos: 2000,
                hertz: 60
            })
        );
        assert_eq!(
            ler("audio ouvir").unwrap().comando,
            Comando::Audio(audio::Pedido::Ouvir {
                milissegundos: 3000
            })
        );
        assert_eq!(
            ler("audio ouvir 5000").unwrap().comando,
            Comando::Audio(audio::Pedido::Ouvir {
                milissegundos: 5000
            })
        );
        assert!(ler("audio").is_err());
        assert!(ler("audio tom").is_err());
        assert!(ler("audio tom 0").is_err());
        assert!(ler("audio tom esquerdo").is_err());
        assert!(ler("audio tom 1 2 3 4").is_err());
        assert!(ler("audio ouvir 0").is_err());
    }

    #[test]
    fn gatilho_conhece_os_quatro_efeitos() {
        for nome in ["desligado", "resistencia", "arma", "vibracao"] {
            assert!(
                matches!(ler(&format!("gatilho {nome}")).unwrap().comando, Comando::Gatilho { nome: n, .. } if n == nome)
            );
        }
        assert!(ler("gatilho mola").is_err());
    }
}
