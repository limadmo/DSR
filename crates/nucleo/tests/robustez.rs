//! Robustez: o núcleo não pode entrar em pânico, seja qual for o buffer que
//! receba ou o valor que mandem montar.
//!
//! Dentro de um driver de kernel um pânico derruba o sistema, e o que chega
//! do controle (ou de um aparelho que se passa por ele) não é de confiança.
//! Estes testes não precisam do controle: passam ao núcleo milhares de
//! buffers de todos os tamanhos, de 0 a [`MAIOR_BUFFER`] bytes, e todos os
//! valores de entrada das funções que montam relatórios.
//!
//! Os buffers são pseudoaleatórios com semente fixa, então o teste é sempre
//! o mesmo. Os testes rodam com a conferência de estouro de inteiros ligada:
//! uma conta que estoura também aparece aqui, como pânico.

use ds_nucleo::calibracao::{self, Calibracao};
use ds_nucleo::crc::{SEMENTE_CONFIGURACAO, SEMENTE_ENTRADA, SEMENTE_SAIDA, crc32_com_semente};
use ds_nucleo::entrada::{self, ErroEntrada};
use ds_nucleo::gatilho::EfeitoGatilho;
use ds_nucleo::haptica::{self, Amostra, Fluxo, Quadro};
use ds_nucleo::saida::{self, Cor, ModoDeVibracao, Saida, SaidaDeAudio};
use ds_nucleo::versao::{self, Versao};
use ds_nucleo::{ID_PRODUTO_DUALSENSE, ID_PRODUTO_DUALSENSE_EDGE, Transporte};

/// Maior buffer testado, em bytes. Passa do maior relatório de entrada (78).
const MAIOR_BUFFER: usize = 128;
/// Buffers por tamanho, em cada recheio.
const RODADAS: usize = 48;
/// Identificadores que o núcleo conhece, mais dois que ele só envia.
const IDENTIFICADORES: [u8; 6] = [0x01, 0x31, 0x05, 0x20, 0x02, 0x32];
/// Bytes que costumam achar erro de conta: zero, tudo ligado e as bordas do sinal.
const BYTES_DE_BORDA: [u8; 4] = [0x00, 0xFF, 0x80, 0x7F];
/// Leituras brutas de sensor nas bordas do `i16`.
const LEITURAS_DE_BORDA: [i16; 5] = [i16::MIN, -1, 0, 1, i16::MAX];
const TRANSPORTES: [Transporte; 2] = [Transporte::Usb, Transporte::Bluetooth];

/// Gerador pseudoaleatório pequeno, de sequência fixa (xorshift de 64 bits).
struct Gerador(u64);

impl Gerador {
    const fn novo() -> Self {
        Self(0x9E37_79B9_7F4A_7C15)
    }

    fn proximo(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn byte(&mut self) -> u8 {
        self.proximo().to_le_bytes()[4]
    }

    fn i16(&mut self) -> i16 {
        let b = self.proximo().to_le_bytes();
        i16::from_le_bytes([b[2], b[5]])
    }

    fn encher(&mut self, destino: &mut [u8]) {
        for byte in destino {
            *byte = self.byte();
        }
    }
}

/// Grava nos quatro últimos bytes dos `tamanho` primeiros o CRC que o núcleo
/// espera, para o buffer passar da conferência e chegar à leitura dos campos.
/// Buffer menor que `tamanho` fica como está.
fn selar(buffer: &mut [u8], tamanho: usize, semente: u8) {
    if buffer.len() >= tamanho {
        let crc = crc32_com_semente(semente, &buffer[..tamanho - 4]);
        buffer[tamanho - 4..tamanho].copy_from_slice(&crc.to_le_bytes());
    }
}

/// O que cada leitor conseguiu ler, para provar que o teste passou da porta.
#[derive(Default)]
struct Contagem {
    entradas_usb: usize,
    entradas_bluetooth: usize,
    audios_do_microfone: usize,
    calibracoes: usize,
    versoes: usize,
    buffers: usize,
}

/// O que `entrada::interpretar` tem de responder, escrito de novo aqui a
/// partir do formato, sem olhar para o núcleo. `None` é relatório lido.
fn entrada_esperada(buffer: &[u8]) -> Option<ErroEntrada> {
    match buffer.first() {
        Some(0x01) if buffer.len() == entrada::TAMANHO_USB => None,
        Some(0x01) => Some(ErroEntrada::ModoReduzido),
        Some(0x31) if buffer.len() < entrada::TAMANHO_BLUETOOTH => {
            Some(ErroEntrada::RelatorioDesconhecido)
        }
        Some(0x31) => {
            let crc = crc32_com_semente(SEMENTE_ENTRADA, &buffer[..74]);
            if crc.to_le_bytes() != buffer[74..78] {
                Some(ErroEntrada::CrcInvalido)
            } else if buffer[1] & 0x0F == 0x02 {
                Some(ErroEntrada::AudioDoMicrofone)
            } else {
                None
            }
        }
        _ => Some(ErroEntrada::RelatorioDesconhecido),
    }
}

/// Passa um buffer por todos os leitores do núcleo e usa o que eles devolvem.
fn passar_pelo_nucleo(buffer: &[u8], contagem: &mut Contagem) {
    contagem.buffers += 1;

    let lida = entrada::interpretar(buffer);
    assert_eq!(
        lida.err(),
        entrada_esperada(buffer),
        "entrada, buffer de {} bytes: {buffer:02X?}",
        buffer.len()
    );
    match lida {
        Ok(e) if e.transporte == Transporte::Usb => {
            contagem.entradas_usb += 1;
            assert_eq!(e.contador_do_bluetooth, None);
        }
        Ok(e) => {
            contagem.entradas_bluetooth += 1;
            assert!(e.contador_do_bluetooth.is_some_and(|c| c < 16));
        }
        Err(ErroEntrada::AudioDoMicrofone) => contagem.audios_do_microfone += 1,
        Err(_) => {}
    }
    if let Ok(e) = lida {
        assert!(e.bateria.percentual <= 100);
        assert!(e.toques.iter().all(|t| t.id < 128));
    }

    for transporte in TRANSPORTES {
        let calibracao = Calibracao::interpretar(buffer, transporte);
        if buffer.len() < calibracao::TAMANHO || buffer[0] != calibracao::ID_DO_RELATORIO {
            assert!(calibracao.is_err());
        }
        if let Ok(c) = calibracao {
            contagem.calibracoes += 1;
            usar_calibracao(&c, lida.ok().map(|e| (e.giroscopio, e.acelerometro)));
        }

        let versao = Versao::interpretar(buffer, transporte);
        if buffer.len() < versao::TAMANHO || buffer[0] != versao::ID_DO_RELATORIO {
            assert!(versao.is_err());
        }
        if let Ok(v) = versao {
            contagem.versoes += 1;
            assert_eq!(
                v.vibracao_indicada(ID_PRODUTO_DUALSENSE_EDGE),
                ModoDeVibracao::V2
            );
            let _ = v.vibracao_indicada(ID_PRODUTO_DUALSENSE);
        }
    }
}

/// Aplica a calibração às leituras de borda e, se houver, às de um relatório.
fn usar_calibracao(calibracao: &Calibracao, leituras: Option<([i16; 3], [i16; 3])>) {
    for borda in LEITURAS_DE_BORDA {
        let _ = calibracao.giroscopio([borda; 3]);
        let _ = calibracao.acelerometro([borda; 3]);
    }
    // No giroscópio o viés aplicado é zero: leitura parada dá zero, seja
    // qual for a calibração.
    assert_eq!(calibracao.giroscopio([0; 3]), [0; 3]);
    if let Some((giroscopio, acelerometro)) = leituras {
        let _ = calibracao.giroscopio(giroscopio);
        let _ = calibracao.acelerometro(acelerometro);
    }
}

#[test]
fn nenhum_buffer_derruba_os_leitores() {
    let mut gerador = Gerador::novo();
    let mut contagem = Contagem::default();
    let mut area = [0u8; MAIOR_BUFFER];

    for tamanho in 0..=MAIOR_BUFFER {
        let buffer = &mut area[..tamanho];

        // Bytes de borda repetidos, sozinhos e com cada identificador na frente.
        for borda in BYTES_DE_BORDA {
            buffer.fill(borda);
            passar_pelo_nucleo(buffer, &mut contagem);
            for id in IDENTIFICADORES {
                if let Some(primeiro) = buffer.first_mut() {
                    *primeiro = id;
                }
                passar_pelo_nucleo(buffer, &mut contagem);
            }
        }

        for _ in 0..RODADAS {
            // Tudo ao acaso: quase sempre para no identificador.
            gerador.encher(buffer);
            passar_pelo_nucleo(buffer, &mut contagem);

            // Com cada identificador na frente: passa do identificador e, no
            // Bluetooth, quase sempre para no CRC.
            for id in IDENTIFICADORES {
                gerador.encher(buffer);
                if let Some(primeiro) = buffer.first_mut() {
                    *primeiro = id;
                }
                passar_pelo_nucleo(buffer, &mut contagem);
            }

            // Com o CRC certo no lugar: chega à leitura dos campos.
            gerador.encher(buffer);
            if let Some(primeiro) = buffer.first_mut() {
                *primeiro = 0x31;
            }
            selar(buffer, entrada::TAMANHO_BLUETOOTH, SEMENTE_ENTRADA);
            passar_pelo_nucleo(buffer, &mut contagem);

            gerador.encher(buffer);
            if let Some(primeiro) = buffer.first_mut() {
                *primeiro = calibracao::ID_DO_RELATORIO;
            }
            selar(buffer, calibracao::TAMANHO, SEMENTE_CONFIGURACAO);
            passar_pelo_nucleo(buffer, &mut contagem);

            gerador.encher(buffer);
            if let Some(primeiro) = buffer.first_mut() {
                *primeiro = versao::ID_DO_RELATORIO;
            }
            selar(buffer, versao::TAMANHO, SEMENTE_CONFIGURACAO);
            passar_pelo_nucleo(buffer, &mut contagem);
        }
    }

    // O teste só vale se os buffers passaram da porta de cada leitor.
    assert!(contagem.buffers > 60_000, "{} buffers", contagem.buffers);
    assert!(contagem.entradas_usb >= RODADAS);
    assert!(contagem.entradas_bluetooth > 1_000);
    assert!(contagem.audios_do_microfone > 50);
    assert!(contagem.calibracoes > 5_000);
    assert!(contagem.versoes > 3_000);
}

/// Monta um relatório de calibração por USB (sem CRC) com os 17 campos dados.
fn relatorio_de_calibracao(campos: [i16; 17]) -> [u8; calibracao::TAMANHO] {
    let mut r = [0u8; calibracao::TAMANHO];
    r[0] = calibracao::ID_DO_RELATORIO;
    let (pares, _) = r[1..35].as_chunks_mut::<2>();
    for (par, campo) in pares.iter_mut().zip(campos) {
        *par = campo.to_le_bytes();
    }
    r
}

#[test]
fn calibracao_nas_bordas_nao_derruba_a_conta() {
    let mut combinacoes = 0usize;
    // Giroscópio: viés, mais, menos e as duas velocidades de referência, cada
    // um em cada borda do i16. O acelerômetro vai junto com dois deles.
    for vies in LEITURAS_DE_BORDA {
        for mais in LEITURAS_DE_BORDA {
            for menos in LEITURAS_DE_BORDA {
                for velocidade_mais in LEITURAS_DE_BORDA {
                    for velocidade_menos in LEITURAS_DE_BORDA {
                        let r = relatorio_de_calibracao([
                            vies,
                            vies,
                            vies,
                            mais,
                            menos,
                            mais,
                            menos,
                            mais,
                            menos,
                            velocidade_mais,
                            velocidade_menos,
                            mais,
                            menos,
                            menos,
                            mais,
                            velocidade_mais,
                            velocidade_menos,
                        ]);
                        let c = Calibracao::interpretar(&r, Transporte::Usb).unwrap();
                        usar_calibracao(&c, None);
                        combinacoes += 1;
                    }
                }
            }
        }
    }
    assert_eq!(combinacoes, 5 * 5 * 5 * 5 * 5);

    // E campos ao acaso, aplicados a leituras ao acaso.
    let mut gerador = Gerador::novo();
    for _ in 0..20_000 {
        let c = Calibracao::interpretar(
            &relatorio_de_calibracao(core::array::from_fn(|_| gerador.i16())),
            Transporte::Usb,
        )
        .unwrap();
        let leitura = [gerador.i16(), gerador.i16(), gerador.i16()];
        usar_calibracao(&c, Some((leitura, leitura)));
    }
}

#[test]
fn gatilhos_aceitam_so_a_faixa_documentada_e_nunca_derrubam() {
    for a in 0..=u8::MAX {
        for b in 0..=u8::MAX {
            assert_eq!(
                EfeitoGatilho::resistencia(a, b).is_ok(),
                a <= 9 && (1..=8).contains(&b),
                "resistencia({a}, {b})"
            );
        }
    }
    // Três parâmetros: todos os valores perto das faixas e as bordas do u8.
    let valores = || (0..=20u8).chain([127, 128, 254, 255]);
    for a in valores() {
        for b in valores() {
            for c in valores() {
                assert_eq!(
                    EfeitoGatilho::arma(a, b, c).is_ok(),
                    (2..=7).contains(&a) && b > a && b <= 8 && (1..=8).contains(&c),
                    "arma({a}, {b}, {c})"
                );
                assert_eq!(
                    EfeitoGatilho::vibracao(a, b, c).is_ok(),
                    a <= 9 && (1..=8).contains(&b),
                    "vibracao({a}, {b}, {c})"
                );
            }
        }
    }
}

/// Confere o CRC de um relatório de saída por Bluetooth, nos quatro últimos bytes.
fn crc_de_saida_confere(relatorio: &[u8]) -> bool {
    let (conteudo, crc) = relatorio.split_at(relatorio.len() - 4);
    crc32_com_semente(SEMENTE_SAIDA, conteudo).to_le_bytes() == crc
}

#[test]
fn saidas_com_qualquer_valor_saem_inteiras() {
    let mut gerador = Gerador::novo();
    let caminhos = [
        SaidaDeAudio::Fone,
        SaidaDeAudio::FoneMono,
        SaidaDeAudio::FoneEAltoFalante,
        SaidaDeAudio::AltoFalante,
    ];
    for rodada in 0..4_000usize {
        let efeito = EfeitoGatilho::bruto(gerador.byte(), core::array::from_fn(|_| gerador.byte()));
        let modo = if rodada % 2 == 0 {
            ModoDeVibracao::Classico
        } else {
            ModoDeVibracao::V2
        };
        let s = Saida::nova()
            .com_vibracao(gerador.byte(), gerador.byte(), modo)
            .com_barra_de_luz(Cor {
                vermelho: gerador.byte(),
                verde: gerador.byte(),
                azul: gerador.byte(),
            })
            .com_barra_de_luz_liberada()
            .com_leds_de_jogador(gerador.byte())
            .com_led_do_mudo(rodada % 3 == 0)
            .com_microfone_no_mudo(rodada % 5 == 0)
            .com_saida_de_audio(caminhos[rodada % caminhos.len()])
            .com_volume_do_alto_falante(gerador.byte())
            .com_volume_do_fone(gerador.byte())
            .com_gatilho_direito(efeito)
            .com_gatilho_esquerdo(efeito);

        let usb = s.para_usb();
        assert_eq!((usb.len(), usb[0]), (saida::TAMANHO_USB, 0x02));

        let sequencia = gerador.byte();
        let bluetooth = s.para_bluetooth(sequencia);
        assert_eq!(bluetooth.len(), saida::TAMANHO_BLUETOOTH);
        assert_eq!(bluetooth[0], 0x31);
        assert_eq!(bluetooth[1], (sequencia & 0x0F) << 4);
        assert!(crc_de_saida_confere(&bluetooth));
        // A parte comum é a mesma nos dois transportes.
        assert_eq!(usb[1..48], bluetooth[3..50]);
    }
    // Todas as sequências, inclusive as que passam dos 4 bits.
    for sequencia in 0..=u8::MAX {
        assert!(crc_de_saida_confere(
            &Saida::nova().para_bluetooth(sequencia)
        ));
    }
}

#[test]
fn haptica_com_qualquer_valor_sai_inteira() {
    let mut gerador = Gerador::novo();
    for sequencia in 0..=u8::MAX {
        for contador in [0, 1, 127, 128, 254, 255] {
            let quadro = Quadro::novo(core::array::from_fn(|_| Amostra {
                esquerda: gerador.byte().cast_signed(),
                direita: gerador.byte().cast_signed(),
            }));
            let r = haptica::relatorio(sequencia, contador, &quadro);
            assert_eq!(
                (r.len(), r[0]),
                (haptica::TAMANHO, haptica::ID_DO_RELATORIO)
            );
            assert_eq!(r[1], (sequencia & 0x0F) << 4);
            assert!(crc_de_saida_confere(&r));
        }
    }

    // Um fluxo longo: a sequência dá a volta em 15 e o contador em 255, sem
    // estourar.
    let mut fluxo = Fluxo::novo();
    let silencio = Quadro::silencio();
    for quadro in 0..5_000usize {
        let r = fluxo.proximo(&silencio);
        assert_eq!(usize::from(r[1] >> 4), quadro % 16);
        assert!(crc_de_saida_confere(&r));
    }
}
