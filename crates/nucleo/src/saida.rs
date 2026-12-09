//! Relatórios de saída: o que o controle recebe.
//!
//! O conteúdo é o mesmo no USB e no Bluetooth, com 47 bytes. Muda o
//! envelope: no USB há um byte de identificador antes; no Bluetooth há três
//! bytes antes, enchimento depois e um CRC32 nos quatro últimos.
//!
//! Cada recurso tem um bit de validade. O controle só aplica os campos cujo
//! bit está ligado e mantém o estado anterior dos outros. Por isso [`Saida`]
//! guarda só o que foi pedido, e o relatório liga só esses bits.

use crate::crc::{SEMENTE_SAIDA, crc32_com_semente};
use crate::gatilho::EfeitoGatilho;

/// Tamanho do relatório de saída completo por USB, com o identificador.
pub const TAMANHO_USB: usize = 63;
/// Tamanho do relatório de saída completo por Bluetooth, com o identificador e o CRC.
pub const TAMANHO_BLUETOOTH: usize = 78;

const ID_USB: u8 = 0x02;
const ID_BLUETOOTH: u8 = 0x31;
/// Marca que o relatório por Bluetooth precisa levar no terceiro byte.
const MARCA_BLUETOOTH: u8 = 0x10;
const TAMANHO_COMUM: usize = 47;
const INICIO_COMUM_USB: usize = 1;
const INICIO_COMUM_BLUETOOTH: usize = 3;
const INICIO_CRC: usize = TAMANHO_BLUETOOTH - 4;

// Deslocamentos dentro da parte comum.
const VALIDADE_0: usize = 0;
const VALIDADE_1: usize = 1;
const MOTOR_DIREITO: usize = 2;
const MOTOR_ESQUERDO: usize = 3;
const LED_DO_MUDO: usize = 8;
const MODO_GATILHO_DIREITO: usize = 10;
const PARAMETROS_GATILHO_DIREITO: usize = 11;
const MODO_GATILHO_ESQUERDO: usize = 21;
const PARAMETROS_GATILHO_ESQUERDO: usize = 22;
const VALIDADE_2: usize = 38;
const CONFIGURACAO_DA_BARRA_DE_LUZ: usize = 41;
const LEDS_DE_JOGADOR: usize = 43;
const BARRA_DE_LUZ: usize = 44;

// Bits de validade.
const VALIDADE_0_VIBRACAO_CLASSICA: u8 = 0x01;
const VALIDADE_0_SELECAO_DE_HAPTICA: u8 = 0x02;
const VALIDADE_0_GATILHO_DIREITO: u8 = 0x04;
const VALIDADE_0_GATILHO_ESQUERDO: u8 = 0x08;
const VALIDADE_1_LED_DO_MUDO: u8 = 0x01;
const VALIDADE_1_BARRA_DE_LUZ: u8 = 0x04;
const VALIDADE_1_LEDS_DE_JOGADOR: u8 = 0x10;
const VALIDADE_2_CONFIGURACAO_DA_BARRA_DE_LUZ: u8 = 0x02;
const VALIDADE_2_VIBRACAO_V2: u8 = 0x04;

/// Valor de configuração que encerra a animação de início da barra de luz.
const BARRA_DE_LUZ_ENCERRAR_ANIMACAO: u8 = 0x02;

/// Os cinco LEDs de jogador ocupam os bits 0 a 4.
const MASCARA_LEDS_DE_JOGADOR: u8 = 0x1F;

/// Cor da barra de luz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cor {
    /// Vermelho, de 0 a 255.
    pub vermelho: u8,
    /// Verde, de 0 a 255.
    pub verde: u8,
    /// Azul, de 0 a 255.
    pub azul: u8,
}

/// Como o controle interpreta os valores dos motores.
///
/// Este crate não sabe qual vale para cada controle: quem decide é a casca,
/// pela versão do firmware e pelo modelo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoDeVibracao {
    /// Vibração compatível clássica, para firmware anterior a 2.21.
    Classico,
    /// Vibração compatível da segunda versão, para firmware a partir de 2.21
    /// e para o DualSense Edge.
    V2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Vibracao {
    esquerdo: u8,
    direito: u8,
    modo: ModoDeVibracao,
}

/// O que enviar ao controle. Só o que foi pedido entra no relatório.
///
/// Monte com [`Saida::nova`] e os métodos `com_*`, e serialize com
/// [`Saida::para_usb`] ou [`Saida::para_bluetooth`]. Pedir o mesmo recurso
/// de novo substitui o pedido anterior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Saida {
    vibracao: Option<Vibracao>,
    barra_de_luz: Option<Cor>,
    leds_de_jogador: Option<u8>,
    led_do_mudo: Option<bool>,
    gatilho_direito: Option<EfeitoGatilho>,
    gatilho_esquerdo: Option<EfeitoGatilho>,
    liberar_barra_de_luz: bool,
}

impl Default for Saida {
    fn default() -> Self {
        Self::nova()
    }
}

impl Saida {
    /// Nada pedido: o relatório não muda nada no controle.
    #[must_use]
    pub const fn nova() -> Self {
        Self {
            vibracao: None,
            barra_de_luz: None,
            leds_de_jogador: None,
            led_do_mudo: None,
            gatilho_direito: None,
            gatilho_esquerdo: None,
            liberar_barra_de_luz: false,
        }
    }

    /// Força dos dois motores de vibração, de 0 (parado) a 255.
    ///
    /// O esquerdo é o motor forte, de vibração grave; o direito é o fraco, de
    /// vibração aguda. Zero nos dois para a vibração.
    #[must_use]
    pub const fn com_vibracao(self, esquerdo: u8, direito: u8, modo: ModoDeVibracao) -> Self {
        Self {
            vibracao: Some(Vibracao {
                esquerdo,
                direito,
                modo,
            }),
            ..self
        }
    }

    /// Cor da barra de luz.
    #[must_use]
    pub const fn com_barra_de_luz(self, cor: Cor) -> Self {
        Self {
            barra_de_luz: Some(cor),
            ..self
        }
    }

    /// Encerra a animação que o controle faz na barra de luz ao ligar.
    ///
    /// No Bluetooth o controle acende a barra sozinho ao conectar e ignora a
    /// cor pedida até receber esta reconfiguração. Envie uma vez, logo depois
    /// de abrir o controle e antes de [`Saida::com_barra_de_luz`]. No USB não
    /// é necessário, mas não atrapalha.
    ///
    /// Conferido num DualSense real em 09/12/2026, recém-ligado por Bluetooth:
    /// sem esta reconfiguração a cor foi ignorada; com ela antes, a mesma cor
    /// foi aceita.
    #[must_use]
    pub const fn com_barra_de_luz_liberada(self) -> Self {
        Self {
            liberar_barra_de_luz: true,
            ..self
        }
    }

    /// LEDs de jogador abaixo do touchpad, um bit por LED, da esquerda para a
    /// direita nos bits 0 a 4. Os bits acima do quinto são descartados.
    #[must_use]
    pub const fn com_leds_de_jogador(self, leds: u8) -> Self {
        Self {
            leds_de_jogador: Some(leds & MASCARA_LEDS_DE_JOGADOR),
            ..self
        }
    }

    /// Acende ou apaga o LED do botão de mudo. Só muda a luz: não liga nem
    /// desliga o microfone.
    #[must_use]
    pub const fn com_led_do_mudo(self, aceso: bool) -> Self {
        Self {
            led_do_mudo: Some(aceso),
            ..self
        }
    }

    /// Efeito do gatilho direito (R2).
    #[must_use]
    pub const fn com_gatilho_direito(self, efeito: EfeitoGatilho) -> Self {
        Self {
            gatilho_direito: Some(efeito),
            ..self
        }
    }

    /// Efeito do gatilho esquerdo (L2).
    #[must_use]
    pub const fn com_gatilho_esquerdo(self, efeito: EfeitoGatilho) -> Self {
        Self {
            gatilho_esquerdo: Some(efeito),
            ..self
        }
    }

    /// Relatório de saída por USB, com o byte de identificador na frente.
    #[must_use]
    pub fn para_usb(&self) -> [u8; TAMANHO_USB] {
        let mut relatorio = [0u8; TAMANHO_USB];
        relatorio[0] = ID_USB;
        gravar(&mut relatorio, INICIO_COMUM_USB, &self.parte_comum());
        relatorio
    }

    /// Relatório de saída por Bluetooth, com identificador, sequência e CRC.
    ///
    /// Só os quatro bits baixos de `sequencia` contam. Quem chama incrementa
    /// a sequência a cada envio, de 0 a 15, e volta a 0 depois do 15.
    #[must_use]
    pub fn para_bluetooth(&self, sequencia: u8) -> [u8; TAMANHO_BLUETOOTH] {
        let mut relatorio = [0u8; TAMANHO_BLUETOOTH];
        relatorio[0] = ID_BLUETOOTH;
        relatorio[1] = (sequencia & 0x0F) << 4;
        relatorio[2] = MARCA_BLUETOOTH;
        gravar(&mut relatorio, INICIO_COMUM_BLUETOOTH, &self.parte_comum());
        if let Some(conteudo) = relatorio.get(..INICIO_CRC) {
            let crc = crc32_com_semente(SEMENTE_SAIDA, conteudo);
            gravar(&mut relatorio, INICIO_CRC, &crc.to_le_bytes());
        }
        relatorio
    }

    /// Os 47 bytes que são iguais nos dois transportes.
    fn parte_comum(&self) -> [u8; TAMANHO_COMUM] {
        let mut comum = [0u8; TAMANHO_COMUM];

        if let Some(vibracao) = self.vibracao {
            comum[VALIDADE_0] |= VALIDADE_0_SELECAO_DE_HAPTICA;
            match vibracao.modo {
                ModoDeVibracao::Classico => comum[VALIDADE_0] |= VALIDADE_0_VIBRACAO_CLASSICA,
                ModoDeVibracao::V2 => comum[VALIDADE_2] |= VALIDADE_2_VIBRACAO_V2,
            }
            comum[MOTOR_DIREITO] = vibracao.direito;
            comum[MOTOR_ESQUERDO] = vibracao.esquerdo;
        }

        if let Some(efeito) = self.gatilho_direito {
            comum[VALIDADE_0] |= VALIDADE_0_GATILHO_DIREITO;
            comum[MODO_GATILHO_DIREITO] = efeito.modo;
            gravar(&mut comum, PARAMETROS_GATILHO_DIREITO, &efeito.parametros);
        }

        if let Some(efeito) = self.gatilho_esquerdo {
            comum[VALIDADE_0] |= VALIDADE_0_GATILHO_ESQUERDO;
            comum[MODO_GATILHO_ESQUERDO] = efeito.modo;
            gravar(&mut comum, PARAMETROS_GATILHO_ESQUERDO, &efeito.parametros);
        }

        if let Some(aceso) = self.led_do_mudo {
            comum[VALIDADE_1] |= VALIDADE_1_LED_DO_MUDO;
            comum[LED_DO_MUDO] = u8::from(aceso);
        }

        if let Some(cor) = self.barra_de_luz {
            comum[VALIDADE_1] |= VALIDADE_1_BARRA_DE_LUZ;
            gravar(
                &mut comum,
                BARRA_DE_LUZ,
                &[cor.vermelho, cor.verde, cor.azul],
            );
        }

        if let Some(leds) = self.leds_de_jogador {
            comum[VALIDADE_1] |= VALIDADE_1_LEDS_DE_JOGADOR;
            comum[LEDS_DE_JOGADOR] = leds;
        }

        if self.liberar_barra_de_luz {
            comum[VALIDADE_2] |= VALIDADE_2_CONFIGURACAO_DA_BARRA_DE_LUZ;
            comum[CONFIGURACAO_DA_BARRA_DE_LUZ] = BARRA_DE_LUZ_ENCERRAR_ANIMACAO;
        }

        comum
    }
}

/// Copia `origem` para `destino` a partir de `inicio`, sem caminho de pânico.
///
/// Se não couber, não grava nada. Com os deslocamentos fixos deste arquivo
/// sempre cabe, e os testes conferem cada um.
pub(crate) fn gravar<const N: usize>(destino: &mut [u8], inicio: usize, origem: &[u8; N]) {
    if let Some(trecho) = destino
        .get_mut(inicio..)
        .and_then(<[u8]>::first_chunk_mut::<N>)
    {
        *trecho = *origem;
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Parte comum esperada: zero em tudo, menos nos pares
    /// (deslocamento na parte comum, valor), com os deslocamentos da tabela
    /// do formato.
    fn comum_com(pares: &[(usize, u8)]) -> [u8; 47] {
        let mut comum = [0u8; 47];
        for &(deslocamento, valor) in pares {
            comum[deslocamento] = valor;
        }
        comum
    }

    /// Atalho de [`confere_parte_comum`] para quando só alguns bytes mudam.
    fn confere_relatorios(saida: &Saida, pares: &[(usize, u8)]) {
        confere_parte_comum(saida, &comum_com(pares));
    }

    /// Confere os dois envelopes byte a byte contra a parte comum esperada.
    ///
    /// No USB a parte comum começa no byte 1; no Bluetooth, no byte 3. Todo
    /// byte fora dela, exceto o cabeçalho e o CRC, tem de ser zero. Como a
    /// comparação é do relatório inteiro, um bit de validade a mais também
    /// falha.
    fn confere_parte_comum(saida: &Saida, comum: &[u8; 47]) {
        let mut usb_esperado = [0u8; 63];
        usb_esperado[0] = 0x02;
        let mut bt_esperado = [0u8; 74];
        bt_esperado[0] = 0x31;
        bt_esperado[2] = 0x10;
        for (deslocamento, &valor) in comum.iter().enumerate() {
            usb_esperado[deslocamento + 1] = valor;
            bt_esperado[deslocamento + 3] = valor;
        }

        assert_eq!(saida.para_usb(), usb_esperado);
        assert_eq!(saida.para_bluetooth(0)[..74], bt_esperado);
    }

    #[test]
    fn nova_por_usb_so_tem_o_identificador() {
        let r = Saida::nova().para_usb();
        assert_eq!(r.len(), 63);
        assert_eq!(r[0], 0x02);
        assert!(r[1..].iter().all(|&b| b == 0));
        assert_eq!(Saida::default(), Saida::nova());
    }

    #[test]
    fn vibracao_classica_liga_selecao_e_compatibilidade_no_primeiro_byte() {
        let s = Saida::nova().com_vibracao(200, 50, ModoDeVibracao::Classico);
        // valid_flag0 = 0x02 | 0x01; motor direito em 2, esquerdo em 3.
        confere_relatorios(&s, &[(0, 0x03), (2, 50), (3, 200)]);
    }

    #[test]
    fn vibracao_v2_liga_o_bit_no_terceiro_byte_de_validade() {
        let s = Saida::nova().com_vibracao(200, 50, ModoDeVibracao::V2);
        // valid_flag0 só com a seleção de háptica; valid_flag2 com 0x04.
        confere_relatorios(&s, &[(0, 0x02), (2, 50), (3, 200), (38, 0x04)]);
    }

    #[test]
    fn os_dois_modos_de_vibracao_diferem_so_nos_bits_de_validade() {
        let classico = Saida::nova()
            .com_vibracao(10, 20, ModoDeVibracao::Classico)
            .para_usb();
        let v2 = Saida::nova()
            .com_vibracao(10, 20, ModoDeVibracao::V2)
            .para_usb();
        assert_eq!((classico[1], classico[39]), (0x03, 0x00));
        assert_eq!((v2[1], v2[39]), (0x02, 0x04));
        for i in (0..63).filter(|&i| i != 1 && i != 39) {
            assert_eq!(classico[i], v2[i], "byte {i}");
        }
    }

    #[test]
    fn vibracao_parada_ainda_envia_os_motores() {
        let s = Saida::nova().com_vibracao(0, 0, ModoDeVibracao::Classico);
        confere_relatorios(&s, &[(0, 0x03)]);
    }

    #[test]
    fn gatilho_direito_sozinho() {
        let efeito = EfeitoGatilho::bruto(0x21, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        let s = Saida::nova().com_gatilho_direito(efeito);
        confere_relatorios(
            &s,
            &[
                (0, 0x04),
                (10, 0x21),
                (11, 1),
                (12, 2),
                (13, 3),
                (14, 4),
                (15, 5),
                (16, 6),
                (17, 7),
                (18, 8),
                (19, 9),
                (20, 10),
            ],
        );
    }

    #[test]
    fn gatilho_esquerdo_sozinho() {
        let efeito = EfeitoGatilho::bruto(0x25, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        let s = Saida::nova().com_gatilho_esquerdo(efeito);
        confere_relatorios(
            &s,
            &[
                (0, 0x08),
                (21, 0x25),
                (22, 1),
                (23, 2),
                (24, 3),
                (25, 4),
                (26, 5),
                (27, 6),
                (28, 7),
                (29, 8),
                (30, 9),
                (31, 10),
            ],
        );
    }

    #[test]
    fn os_dois_gatilhos_com_efeitos_diferentes_nao_se_misturam() {
        let direito = EfeitoGatilho::resistencia(0, 8).unwrap();
        let esquerdo = EfeitoGatilho::arma(2, 5, 8).unwrap();
        let s = Saida::nova()
            .com_gatilho_direito(direito)
            .com_gatilho_esquerdo(esquerdo);

        let usb = s.para_usb();
        let bt = s.para_bluetooth(3);
        for r in [&usb[1..48], &bt[3..50]] {
            assert_eq!(r[0], 0x0C);
            assert_eq!(r[10], 0x21);
            assert_eq!(r[11..21], [0xFF, 0x03, 0xFF, 0xFF, 0xFF, 0x3F, 0, 0, 0, 0]);
            assert_eq!(r[21], 0x25);
            assert_eq!(r[22..32], [0x24, 0x00, 0x07, 0, 0, 0, 0, 0, 0, 0]);
        }
    }

    #[test]
    fn led_do_mudo_aceso_e_apagado() {
        confere_relatorios(&Saida::nova().com_led_do_mudo(true), &[(1, 0x01), (8, 1)]);
        // Apagado também é um pedido: o bit de validade liga e o byte fica 0.
        confere_relatorios(&Saida::nova().com_led_do_mudo(false), &[(1, 0x01)]);
    }

    #[test]
    fn liberacao_da_barra_de_luz_sozinha() {
        // Bit 1 da terceira validade e o valor 0x02 na configuração da barra.
        confere_relatorios(
            &Saida::nova().com_barra_de_luz_liberada(),
            &[(38, 0x02), (41, 0x02)],
        );
    }

    #[test]
    fn barra_de_luz_sozinha() {
        let cor = Cor {
            vermelho: 0x11,
            verde: 0x22,
            azul: 0x33,
        };
        let s = Saida::nova().com_barra_de_luz(cor);
        confere_relatorios(&s, &[(1, 0x04), (44, 0x11), (45, 0x22), (46, 0x33)]);
    }

    #[test]
    fn leds_de_jogador_sozinhos() {
        let s = Saida::nova().com_leds_de_jogador(0b0_0100);
        confere_relatorios(&s, &[(1, 0x10), (43, 0x04)]);
    }

    #[test]
    fn leds_de_jogador_acima_do_quinto_bit_sao_descartados() {
        let s = Saida::nova().com_leds_de_jogador(0xFF);
        confere_relatorios(&s, &[(1, 0x10), (43, 0x1F)]);
        let s = Saida::nova().com_leds_de_jogador(0xE0);
        confere_relatorios(&s, &[(1, 0x10)]);
    }

    #[test]
    fn tudo_junto_num_relatorio_so() {
        let direito = EfeitoGatilho::bruto(0x21, [0xA0; 10]);
        let esquerdo = EfeitoGatilho::bruto(0x26, [0xB0; 10]);
        let s = Saida::nova()
            .com_vibracao(0x80, 0x40, ModoDeVibracao::V2)
            .com_barra_de_luz(Cor {
                vermelho: 1,
                verde: 2,
                azul: 3,
            })
            .com_leds_de_jogador(0b1_0101)
            .com_led_do_mudo(true)
            .com_gatilho_direito(direito)
            .com_gatilho_esquerdo(esquerdo);

        let mut esperado = comum_com(&[
            // háptica + gatilho direito + gatilho esquerdo
            (0, 0x0E),
            // mudo + barra de luz + LEDs de jogador
            (1, 0x15),
            (2, 0x40),
            (3, 0x80),
            (8, 1),
            (10, 0x21),
            (21, 0x26),
            // vibração V2
            (38, 0x04),
            (43, 0x15),
            (44, 1),
            (45, 2),
            (46, 3),
        ]);
        esperado[11..=20].fill(0xA0);
        esperado[22..=31].fill(0xB0);
        confere_parte_comum(&s, &esperado);
    }

    #[test]
    fn bluetooth_tem_identificador_sequencia_marca_e_crc() {
        let s = Saida::nova().com_barra_de_luz(Cor {
            vermelho: 0,
            verde: 0x7F,
            azul: 0xFF,
        });
        let r = s.para_bluetooth(5);
        assert_eq!(r.len(), 78);
        assert_eq!(r[0], 0x31);
        assert_eq!(r[1], 0x50);
        assert_eq!(r[2], 0x10);
        assert!(r[50..74].iter().all(|&b| b == 0));

        let informado = u32::from_le_bytes([r[74], r[75], r[76], r[77]]);
        assert_eq!(informado, crc32_com_semente(SEMENTE_SAIDA, &r[..74]));
    }

    #[test]
    fn sequencia_usa_so_os_quatro_bits_baixos() {
        let s = Saida::nova();
        assert_eq!(s.para_bluetooth(0)[1], 0x00);
        assert_eq!(s.para_bluetooth(0x0F)[1], 0xF0);
        assert_eq!(s.para_bluetooth(0x1F)[1], 0xF0);
        assert_eq!(s.para_bluetooth(0x10)[1], 0x00);
    }

    #[test]
    fn crc_confere_para_cada_sequencia() {
        let s = Saida::nova().com_vibracao(1, 2, ModoDeVibracao::Classico);
        for sequencia in 0..16 {
            let r = s.para_bluetooth(sequencia);
            let informado = u32::from_le_bytes([r[74], r[75], r[76], r[77]]);
            assert_eq!(informado, crc32_com_semente(SEMENTE_SAIDA, &r[..74]));
        }
        assert_ne!(s.para_bluetooth(1)[74..], s.para_bluetooth(2)[74..]);
    }

    #[test]
    fn mesma_parte_comum_nos_dois_transportes() {
        let s = Saida::nova()
            .com_vibracao(9, 8, ModoDeVibracao::Classico)
            .com_leds_de_jogador(0b0_1010)
            .com_gatilho_esquerdo(EfeitoGatilho::desligado());
        assert_eq!(s.para_usb()[1..48], s.para_bluetooth(7)[3..50]);
        assert!(s.para_usb()[48..].iter().all(|&b| b == 0));
    }

    #[test]
    fn pedir_de_novo_substitui_o_pedido_anterior() {
        let s = Saida::nova()
            .com_barra_de_luz(Cor {
                vermelho: 1,
                verde: 1,
                azul: 1,
            })
            .com_barra_de_luz(Cor {
                vermelho: 9,
                verde: 8,
                azul: 7,
            });
        confere_relatorios(&s, &[(1, 0x04), (44, 9), (45, 8), (46, 7)]);
    }

    #[test]
    fn monta_em_contexto_constante() {
        const SAIDA: Saida = Saida::nova()
            .com_vibracao(1, 2, ModoDeVibracao::V2)
            .com_barra_de_luz(Cor {
                vermelho: 3,
                verde: 4,
                azul: 5,
            })
            .com_leds_de_jogador(0xFF)
            .com_led_do_mudo(true)
            .com_gatilho_direito(EfeitoGatilho::desligado())
            .com_gatilho_esquerdo(EfeitoGatilho::desligado());
        assert_eq!(SAIDA.para_usb()[44], 0x1F);
    }
}
