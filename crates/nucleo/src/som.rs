//! Som por Bluetooth: o relatório de saída 0x36.
//!
//! Por USB o alto-falante e o fone do DualSense são os canais 1 e 2 do áudio
//! comum do controle. Por Bluetooth o controle não aparece como dispositivo
//! de áudio: o som vai dentro de um relatório HID, já comprimido em Opus, ao
//! lado de um quadro de háptica. Este módulo monta esse relatório. Comprimir
//! o som não é com ele: quem chama entrega o quadro Opus pronto.
//!
//! Conferido num DualSense real em 10/12/2026, por Bluetooth, no Windows: um tom
//! de 440 Hz no [`Destino::AltoFalante`] saiu limpo, com a háptica em silêncio.
//! Antes do tom foi mandado um estado com o caminho
//! [`crate::saida::SaidaDeAudio::AltoFalante`], volume 100 e pré-ganho 2; não
//! se sabe quais dos três são necessários. Os outros destinos não foram
//! testados. O formato veio da leitura de projetos de terceiros (fatos, sem
//! código copiado); não há documentação da Sony.
//!
//! Disposição do relatório, com o byte de identificador:
//!
//! | Bytes | Conteúdo |
//! |---|---|
//! | 0 | identificador 0x36 |
//! | 1 | sequência nos 4 bits altos |
//! | 2 a 10 | sub-pacote de controle: cabeçalho 0x91, tamanho 7, sete bytes |
//! | 11 a 76 | sub-pacote de háptica: cabeçalho 0x92, tamanho 64, um quadro |
//! | 77 a 278 | sub-pacote de som: cabeçalho do [`Destino`], tamanho 200, um quadro Opus |
//! | 279 a 393 | zeros |
//! | 394 a 397 | CRC, com a semente dos relatórios de saída |
//!
//! # O quadro Opus
//!
//! Segundo as mesmas fontes, o controle espera Opus só com CELT, a 48 kHz, em
//! 2 canais, com 480 amostras por canal e taxa constante de 160 kb/s, o que dá
//! exatamente [`BYTES_DO_QUADRO`] bytes por quadro.
//!
//! # Ritmo
//!
//! Um relatório a cada [`NANOSSEGUNDOS_POR_QUADRO`], o mesmo ritmo da háptica.
//! As 480 amostras de um quadro duram 10 ms a 48 kHz, mas o controle gasta um
//! quadro a cada 10,667 ms. Quem manda som gravado precisa reamostrar 512
//! amostras em 480 a cada quadro, senão o som sai mais grave e os quadros se
//! acumulam.
//!
//! # Reserva
//!
//! O controle guarda um pouco de som antes de tocar, para atravessar as
//! pausas do Bluetooth. O tamanho dessa reserva vai em cada relatório
//! ([`RESERVA`]). Conferido de ouvido em 27/12/2026, no mesmo controle e na
//! mesma ligação, que parava 20 ms ou mais umas dez vezes por segundo: um tom
//! de 15 segundos saiu liso com a reserva em 255 e picotado com 64. No ensaio
//! com 64, os cinco bytes antes do contador foram a 64, como um jogo manda;
//! se só o último deles já basta, não foi conferido.

use crate::crc::{SEMENTE_SAIDA, crc32_com_semente};
use crate::haptica::{BYTES_POR_QUADRO, CABECALHO_DA_HAPTICA, CONTROLE_SEM_CONTADOR, Quadro};
use crate::saida::gravar;

pub use crate::haptica::NANOSSEGUNDOS_POR_QUADRO;

/// Identificador do relatório de saída que leva um quadro de háptica e um de
/// som.
pub const ID_DO_RELATORIO: u8 = 0x36;
/// Tamanho do relatório, com o byte de identificador.
pub const TAMANHO: usize = 398;
/// Tamanho de um quadro Opus.
pub const BYTES_DO_QUADRO: usize = 200;
/// Amostras por segundo que o codificador Opus recebe.
pub const AMOSTRAS_POR_SEGUNDO: u32 = 48_000;
/// Canais que o codificador Opus recebe.
pub const CANAIS: usize = 2;
/// Amostras por canal de um quadro Opus.
pub const AMOSTRAS_POR_QUADRO: usize = 480;
/// Taxa de bits do codificador Opus, constante.
pub const BITS_POR_SEGUNDO: i32 = 160_000;
/// Reserva de som pedida ao controle: a maior. A unidade não é conhecida; uma
/// reserva menor deve atrasar menos o som e atravessa menos pausas da ligação.
pub const RESERVA: u8 = 0xFF;

const INICIO_DO_CONTROLE: usize = 2;
const CONTADOR: usize = INICIO_DO_CONTROLE + CONTROLE_SEM_CONTADOR.len();
const INICIO_DA_HAPTICA: usize = CONTADOR + 1;
const INICIO_DO_QUADRO_DE_HAPTICA: usize = INICIO_DA_HAPTICA + 2;
const INICIO_DO_SOM: usize = INICIO_DO_QUADRO_DE_HAPTICA + BYTES_POR_QUADRO;
const INICIO_DO_QUADRO_DE_SOM: usize = INICIO_DO_SOM + 2;
const INICIO_DO_CRC: usize = TAMANHO - 4;

/// Bit do cabeçalho de um sub-pacote que diz que vem um byte de tamanho.
const COM_TAMANHO: u8 = 0x80;
/// Onde fica a reserva de som, no sub-pacote de controle.
const LUGAR_DA_RESERVA: usize = CONTADOR - 1;
/// Onde fica a máscara do sub-pacote de controle.
const MASCARA_DO_CONTROLE: usize = INICIO_DO_CONTROLE + 2;
/// Bit da máscara que liga o microfone ([`crate::microfone`]).
const MASCARA_MICROFONE: u8 = 0x01;

/// Para onde o quadro de som vai. Cada destino é um sub-pacote diferente.
///
/// As fontes divergem sobre o alto-falante: os projetos de PC usam o
/// sub-pacote 0x13, que funcionou no controle, e a captura de um PS5 mostra o
/// 0x15, ainda não testado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destino {
    /// Sub-pacote 0x13: o alto-falante. Conferido no controle.
    AltoFalante,
    /// Sub-pacote 0x15, o que o PS5 manda. Segundo uma das fontes, o canal
    /// esquerdo sai no fone e o direito, no alto-falante.
    FoneEAltoFalante,
    /// Sub-pacote 0x16: o fone, em estéreo.
    Fone,
}

impl Destino {
    /// Identificador do sub-pacote, sem o bit de tamanho.
    #[must_use]
    pub const fn sub_pacote(self) -> u8 {
        match self {
            Self::AltoFalante => 0x13,
            Self::FoneEAltoFalante => 0x15,
            Self::Fone => 0x16,
        }
    }
}

/// Monta o relatório de um quadro de háptica e um quadro de som.
///
/// Da `sequencia` só contam os 4 bits baixos. O `contador` deve avançar de
/// um em um a cada relatório. Para não cuidar dos dois à mão, use [`Fluxo`].
///
/// Com `microfone`, o relatório leva o bit que mantém o microfone ligado
/// ([`crate::microfone`]); sem ele, o microfone desliga.
///
/// A `reserva` é quanto som o controle guarda antes de tocar; use
/// [`RESERVA`].
#[must_use]
pub fn relatorio(
    sequencia: u8,
    contador: u8,
    haptica: &Quadro,
    destino: Destino,
    som: &[u8; BYTES_DO_QUADRO],
    microfone: bool,
    reserva: u8,
) -> [u8; TAMANHO] {
    let mut r = [0u8; TAMANHO];
    r[0] = ID_DO_RELATORIO;
    r[1] = (sequencia & 0x0F) << 4;
    gravar(&mut r, INICIO_DO_CONTROLE, &CONTROLE_SEM_CONTADOR);
    if microfone {
        r[MASCARA_DO_CONTROLE] |= MASCARA_MICROFONE;
    }
    r[LUGAR_DA_RESERVA] = reserva;
    r[CONTADOR] = contador;
    r[INICIO_DA_HAPTICA] = CABECALHO_DA_HAPTICA;
    r[INICIO_DA_HAPTICA + 1] = BYTES_POR_QUADRO as u8;
    gravar(&mut r, INICIO_DO_QUADRO_DE_HAPTICA, &haptica.bytes());
    r[INICIO_DO_SOM] = COM_TAMANHO | destino.sub_pacote();
    r[INICIO_DO_SOM + 1] = BYTES_DO_QUADRO as u8;
    gravar(&mut r, INICIO_DO_QUADRO_DE_SOM, som);
    if let Some(conteudo) = r.get(..INICIO_DO_CRC) {
        let crc = crc32_com_semente(SEMENTE_SAIDA, conteudo);
        gravar(&mut r, INICIO_DO_CRC, &crc.to_le_bytes());
    }
    r
}

/// Cuida da sequência e do contador de um envio contínuo de som.
///
/// Crie um ao começar a tocar e chame [`Fluxo::proximo`] a cada quadro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fluxo {
    destino: Destino,
    sequencia: u8,
    contador: u8,
    microfone: bool,
    reserva: u8,
}

impl Fluxo {
    /// Fluxo no começo: sequência e contador em zero, microfone desligado e a
    /// [`RESERVA`] de sempre.
    #[must_use]
    pub const fn novo(destino: Destino) -> Self {
        Self {
            destino,
            sequencia: 0,
            contador: 0,
            microfone: false,
            reserva: RESERVA,
        }
    }

    /// Pede outra reserva de som ao controle, no lugar de [`RESERVA`].
    #[must_use]
    pub const fn com_reserva(self, reserva: u8) -> Self {
        Self { reserva, ..self }
    }

    /// Liga ou desliga o microfone nos próximos relatórios
    /// ([`crate::microfone`]). Para desligar, o fluxo precisa seguir por
    /// alguns relatórios sem o bit.
    #[must_use]
    pub const fn com_microfone(self, ligado: bool) -> Self {
        Self {
            microfone: ligado,
            ..self
        }
    }

    /// Monta o relatório do próximo quadro e avança a sequência e o contador.
    pub fn proximo(&mut self, haptica: &Quadro, som: &[u8; BYTES_DO_QUADRO]) -> [u8; TAMANHO] {
        let r = relatorio(
            self.sequencia,
            self.contador,
            haptica,
            self.destino,
            som,
            self.microfone,
            self.reserva,
        );
        self.sequencia = self.sequencia.wrapping_add(1) & 0x0F;
        self.contador = self.contador.wrapping_add(1);
        r
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::haptica;

    /// Um quadro de som que não é Opus de verdade: basta para conferir onde
    /// cada byte vai.
    fn som_de_teste() -> [u8; BYTES_DO_QUADRO] {
        let mut som = [0u8; BYTES_DO_QUADRO];
        for (i, byte) in som.iter_mut().enumerate() {
            *byte = (i as u8).wrapping_add(1);
        }
        som
    }

    #[test]
    fn o_quadro_opus_tem_o_tamanho_da_taxa_constante() {
        // 160 kb/s durante as 480 amostras de um quadro a 48 kHz.
        let bits = i64::from(BITS_POR_SEGUNDO) * AMOSTRAS_POR_QUADRO as i64
            / i64::from(AMOSTRAS_POR_SEGUNDO);
        assert_eq!(bits / 8, BYTES_DO_QUADRO as i64);
    }

    #[test]
    fn cada_parte_vai_no_seu_lugar() {
        let r = relatorio(
            0x1B,
            200,
            &Quadro::silencio(),
            Destino::AltoFalante,
            &som_de_teste(),
            false,
            RESERVA,
        );
        assert_eq!(r.len(), 398);
        assert_eq!(r[0], 0x36);
        // Só os 4 bits baixos da sequência, nos 4 bits altos do byte 1.
        assert_eq!(r[1], 0xB0);
        assert_eq!(r[2..11], [0x91, 7, 0xFE, 0, 0, 0, 0, 0xFF, 200]);
        assert_eq!(r[11..13], [0x92, 0x40]);
        assert!(r[13..77].iter().all(|b| *b == 0));
        assert_eq!(r[77..79], [0x93, 0xC8]);
        assert_eq!(r[79..279], som_de_teste());
        assert!(r[279..394].iter().all(|b| *b == 0));
        let crc = crc32_com_semente(SEMENTE_SAIDA, &r[..394]);
        assert_eq!(r[394..], crc.to_le_bytes());
    }

    #[test]
    fn os_primeiros_bytes_sao_os_do_relatorio_de_haptica_que_funcionou() {
        let mut amostras = [haptica::Amostra::SILENCIO; haptica::AMOSTRAS_POR_QUADRO];
        for (i, amostra) in amostras.iter_mut().enumerate() {
            amostra.esquerda = i as i8;
            amostra.direita = -(i as i8);
        }
        let quadro = Quadro::novo(amostras);
        let de_haptica = haptica::relatorio(5, 9, &quadro);
        let de_som = relatorio(
            5,
            9,
            &quadro,
            Destino::Fone,
            &som_de_teste(),
            false,
            RESERVA,
        );
        // Tudo igual do byte 1 até o fim do quadro de háptica.
        assert_eq!(de_som[1..77], de_haptica[1..77]);
    }

    #[test]
    fn cada_destino_tem_o_seu_cabecalho() {
        let cabecalho = |destino| {
            relatorio(
                0,
                0,
                &Quadro::silencio(),
                destino,
                &som_de_teste(),
                false,
                RESERVA,
            )[INICIO_DO_SOM]
        };
        assert_eq!(cabecalho(Destino::AltoFalante), 0x93);
        assert_eq!(cabecalho(Destino::FoneEAltoFalante), 0x95);
        assert_eq!(cabecalho(Destino::Fone), 0x96);
    }

    #[test]
    fn o_microfone_muda_so_a_mascara_e_o_crc() {
        let som = som_de_teste();
        let sem = relatorio(
            3,
            7,
            &Quadro::silencio(),
            Destino::AltoFalante,
            &som,
            false,
            RESERVA,
        );
        let com = relatorio(
            3,
            7,
            &Quadro::silencio(),
            Destino::AltoFalante,
            &som,
            true,
            RESERVA,
        );
        // Como mandado ao controle real em 10/12/2026.
        assert_eq!(com[2..5], [0x91, 0x07, 0xFF]);
        assert_eq!(sem[2..5], [0x91, 0x07, 0xFE]);
        assert_eq!(com[..4], sem[..4]);
        assert_eq!(com[5..394], sem[5..394]);
        let crc = crc32_com_semente(SEMENTE_SAIDA, &com[..394]);
        assert_eq!(com[394..], crc.to_le_bytes());
        // O fluxo leva o bit quando pedido, e para de levar quando desligado.
        let mut fluxo = Fluxo::novo(Destino::AltoFalante).com_microfone(true);
        assert_eq!(fluxo.proximo(&Quadro::silencio(), &som)[4], 0xFF);
        fluxo = fluxo.com_microfone(false);
        let seguinte = fluxo.proximo(&Quadro::silencio(), &som);
        assert_eq!(seguinte[4], 0xFE);
        // Trocar o microfone não mexe na sequência nem no contador.
        assert_eq!(seguinte[1], 0x10);
        assert_eq!(seguinte[CONTADOR], 1);
    }

    #[test]
    fn o_fluxo_avanca_a_sequencia_e_o_contador() {
        let mut fluxo = Fluxo::novo(Destino::AltoFalante);
        let som = som_de_teste();
        for n in 0..300u32 {
            let r = fluxo.proximo(&Quadro::silencio(), &som);
            assert_eq!(r[1], ((n % 16) as u8) << 4);
            assert_eq!(r[CONTADOR], (n % 256) as u8);
        }
    }

    #[test]
    fn a_reserva_muda_um_byte_so_e_o_crc() {
        let monta = |reserva| {
            Fluxo::novo(Destino::AltoFalante)
                .com_reserva(reserva)
                .proximo(&Quadro::silencio(), &som_de_teste())
        };
        let (grande, pequena) = (monta(RESERVA), monta(64));
        assert_eq!(pequena[2..11], [0x91, 7, 0xFE, 0, 0, 0, 0, 64, 0]);
        let diferentes = (0..INICIO_DO_CRC).filter(|i| grande[*i] != pequena[*i]);
        assert!(diferentes.eq([LUGAR_DA_RESERVA]));
        let crc = crc32_com_semente(SEMENTE_SAIDA, &pequena[..INICIO_DO_CRC]);
        assert_eq!(pequena[INICIO_DO_CRC..], crc.to_le_bytes());
    }
}
