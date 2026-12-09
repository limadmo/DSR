//! Subcomando `ler`: lê a calibração e os relatórios de entrada, conta o que o
//! núcleo aceitou e confere os números com o controle parado.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use ds_nucleo::Transporte;
use ds_nucleo::calibracao::{
    self, ACELEROMETRO_UNIDADES_POR_G, Calibracao, GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO,
};
use ds_nucleo::crc::{SEMENTE_CONFIGURACAO, SEMENTE_ENTRADA, crc32_com_semente};
use ds_nucleo::entrada::{self, Botoes, Direcional, Entrada, ErroEntrada};

use crate::curso::Curso;
use crate::descritor::{self, TipoDeRelatorio};
use crate::dispositivo::{self, Controle, TAMANHO_DO_BUFFER_DE_ENTRADA};
use crate::falha::Falha;
use crate::formato;

/// Quanto esperar por relatório antes de olhar o relógio de novo.
const ESPERA_POR_LEITURA_MS: i32 = 50;
/// Tempo lido antes da calibração, para ver em que modo o controle estava.
const LEITURA_ANTES_DA_CALIBRACAO: Duration = Duration::from_millis(300);
/// Sem relatório por mais que isso, a sonda avisa.
const SILENCIO_PARA_AVISO: Duration = Duration::from_secs(1);
/// Centro dos analógicos.
const CENTRO_DO_ANALOGICO: f64 = 128.0;
/// Distância aceita do centro, em repouso.
const TOLERANCIA_DO_ANALOGICO: f64 = 20.0;
/// Tolerância do módulo da aceleração em repouso: 10% de 1 g.
const TOLERANCIA_DE_1_G: f64 = 0.10;
/// Giroscópio em repouso: até 2 °/s de média em cada eixo.
const TOLERANCIA_DO_GIROSCOPIO: f64 = 2.0;
/// Fração mínima de passos de +1 na sequência.
const FRACAO_MINIMA_DE_PASSOS_DE_UM: f64 = 0.9;
/// Diferença aceita entre o relógio dos sensores e o do computador.
const TOLERANCIA_DO_RELOGIO: f64 = 0.10;
/// Unidades do relógio dos sensores por microssegundo, segundo o núcleo.
const UNIDADES_DO_RELOGIO_POR_MICROSSEGUNDO: f64 = 3.0;
/// Bytes antes do corpo de 63 bytes: identificador no USB; identificador e
/// mais um no Bluetooth (documentação de `entrada`).
const fn inicio_do_corpo(transporte: Transporte) -> usize {
    match transporte {
        Transporte::Usb => 1,
        Transporte::Bluetooth => 2,
    }
}
/// Deslocamento do byte de bateria dentro do corpo.
const BATERIA_NO_CORPO: usize = 52;

/// Os 17 campos do relatório de calibração, nos deslocamentos 1, 3, …, 33,
/// como o núcleo os lê.
const CAMPOS_DA_CALIBRACAO: [&str; 17] = [
    "viés do giroscópio, arfagem",
    "viés do giroscópio, guinada",
    "viés do giroscópio, rolagem",
    "giroscópio arfagem, mais",
    "giroscópio arfagem, menos",
    "giroscópio guinada, mais",
    "giroscópio guinada, menos",
    "giroscópio rolagem, mais",
    "giroscópio rolagem, menos",
    "velocidade de referência, mais",
    "velocidade de referência, menos",
    "acelerômetro x, mais",
    "acelerômetro x, menos",
    "acelerômetro y, mais",
    "acelerômetro y, menos",
    "acelerômetro z, mais",
    "acelerômetro z, menos",
];

/// O que o núcleo disse de um relatório de entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Resultado {
    Lido,
    RelatorioDesconhecido,
    ModoReduzido,
    CrcInvalido,
    AudioDoMicrofone,
}

impl Resultado {
    const TODOS: [Self; 5] = [
        Self::Lido,
        Self::RelatorioDesconhecido,
        Self::ModoReduzido,
        Self::CrcInvalido,
        Self::AudioDoMicrofone,
    ];

    fn de(resultado: &Result<Entrada, ErroEntrada>) -> Self {
        match resultado {
            Ok(_) => Self::Lido,
            Err(ErroEntrada::RelatorioDesconhecido) => Self::RelatorioDesconhecido,
            Err(ErroEntrada::ModoReduzido) => Self::ModoReduzido,
            Err(ErroEntrada::CrcInvalido) => Self::CrcInvalido,
            Err(ErroEntrada::AudioDoMicrofone) => Self::AudioDoMicrofone,
        }
    }

    fn nome(self) -> &'static str {
        match self {
            Self::Lido => "lidos com sucesso",
            Self::RelatorioDesconhecido => "RelatorioDesconhecido",
            Self::ModoReduzido => "ModoReduzido",
            Self::CrcInvalido => "CrcInvalido",
            Self::AudioDoMicrofone => "AudioDoMicrofone",
        }
    }
}

/// Contagem por resultado e por identificador e tamanho.
#[derive(Default)]
struct Contagem {
    total: u64,
    por_resultado: BTreeMap<Resultado, u64>,
    primeiros: BTreeMap<Resultado, Vec<u8>>,
    por_id_e_tamanho: BTreeMap<(u8, usize), u64>,
}

impl Contagem {
    fn registrar(&mut self, dados: &[u8], resultado: Resultado) {
        self.total += 1;
        *self.por_resultado.entry(resultado).or_default() += 1;
        self.primeiros
            .entry(resultado)
            .or_insert_with(|| dados.to_vec());
        let id = dados.first().copied().unwrap_or(0);
        *self.por_id_e_tamanho.entry((id, dados.len())).or_default() += 1;
    }

    fn de(&self, resultado: Resultado) -> u64 {
        self.por_resultado.get(&resultado).copied().unwrap_or(0)
    }

    fn imprimir(&self, transporte: Transporte) {
        println!("relatórios recebidos: {}", self.total);
        for resultado in Resultado::TODOS {
            println!("  {}: {}", resultado.nome(), self.de(resultado));
        }
        if !self.por_id_e_tamanho.is_empty() {
            println!("por identificador e tamanho devolvido pelo hidapi:");
            for ((id, tamanho), quantos) in &self.por_id_e_tamanho {
                println!("  id 0x{id:02X}, {tamanho} bytes: {quantos}");
            }
        }
        let minimo = match transporte {
            Transporte::Usb => entrada::TAMANHO_USB,
            Transporte::Bluetooth => entrada::TAMANHO_BLUETOOTH,
        };
        for (resultado, dados) in &self.primeiros {
            println!(
                "primeiro relatório \"{}\" ({} bytes):",
                resultado.nome(),
                dados.len()
            );
            formato::imprimir_hex("    ", dados, minimo);
        }
    }
}

/// Soma, menor e maior de um eixo de analógico.
#[derive(Clone, Copy)]
struct Faixa {
    soma: u64,
    n: u64,
    menor: u8,
    maior: u8,
}

impl Default for Faixa {
    fn default() -> Self {
        Self {
            soma: 0,
            n: 0,
            menor: u8::MAX,
            maior: u8::MIN,
        }
    }
}

impl Faixa {
    fn somar(&mut self, valor: u8) {
        self.soma += u64::from(valor);
        self.n += 1;
        self.menor = self.menor.min(valor);
        self.maior = self.maior.max(valor);
    }

    fn media(&self) -> f64 {
        if self.n == 0 {
            0.0
        } else {
            self.soma as f64 / self.n as f64
        }
    }
}

/// Somas dos sensores, brutos e calibrados.
#[derive(Default)]
struct Sensores {
    n: u64,
    giroscopio_bruto: [i64; 3],
    acelerometro_bruto: [i64; 3],
    n_calibrados: u64,
    giroscopio: [i64; 3],
    acelerometro: [i64; 3],
    soma_dos_modulos: f64,
    menor_modulo: Option<f64>,
    maior_modulo: Option<f64>,
}

impl Sensores {
    fn somar(&mut self, e: &Entrada, calibracao: Option<&Calibracao>) {
        self.n += 1;
        somar_tres(&mut self.giroscopio_bruto, e.giroscopio.map(i64::from));
        somar_tres(&mut self.acelerometro_bruto, e.acelerometro.map(i64::from));
        let Some(c) = calibracao else {
            return;
        };
        self.n_calibrados += 1;
        somar_tres(
            &mut self.giroscopio,
            c.giroscopio(e.giroscopio).map(i64::from),
        );
        let a = c.acelerometro(e.acelerometro);
        somar_tres(&mut self.acelerometro, a.map(i64::from));
        let modulo = modulo(a.map(f64::from));
        self.soma_dos_modulos += modulo;
        self.menor_modulo = Some(self.menor_modulo.map_or(modulo, |m| m.min(modulo)));
        self.maior_modulo = Some(self.maior_modulo.map_or(modulo, |m| m.max(modulo)));
    }
}

fn somar_tres(soma: &mut [i64; 3], valores: [i64; 3]) {
    for (s, v) in soma.iter_mut().zip(valores) {
        *s += v;
    }
}

fn media_de_tres(soma: [i64; 3], n: u64) -> [f64; 3] {
    if n == 0 {
        return [0.0; 3];
    }
    soma.map(|s| s as f64 / n as f64)
}

fn modulo(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// Passos da sequência de um relatório lido para o seguinte.
#[derive(Default)]
struct Passos {
    pares: u64,
    de_um: u64,
    repetidos: u64,
    saltos: u64,
    maior_salto: u8,
}

/// Passos do relógio dos sensores.
#[derive(Default)]
struct Relogio {
    pares: u64,
    crescentes: u64,
    soma: u64,
    menor: Option<u32>,
    maior: Option<u32>,
}

/// O que vira linha no terminal quando muda.
#[derive(Clone, Copy, PartialEq, Eq)]
struct EstadoVisivel {
    botoes: Botoes,
    direcional: Direcional,
    toques: [(bool, u8); 2],
}

impl EstadoVisivel {
    fn de(e: &Entrada) -> Self {
        Self {
            botoes: e.botoes,
            direcional: e.direcional,
            toques: e.toques.map(|t| (t.ativo, t.id)),
        }
    }
}

/// Tudo o que a leitura principal junta.
#[derive(Default)]
struct Acompanhamento {
    contagem: Contagem,
    /// Número de ordem do primeiro relatório lido com sucesso.
    primeiro_lido: Option<u64>,
    total_desde_o_primeiro: u64,
    lidos_desde_o_primeiro: u64,
    sequencia: Passos,
    /// Passos do contador do Bluetooth, que vai de 0 a 15.
    contador: Passos,
    relogio: Relogio,
    /// Instante e marca de tempo do primeiro e do último relatório lido.
    primeiro_instante: Option<(Duration, u32)>,
    ultimo_instante: Option<(Duration, u32)>,
    soma_do_relogio: u64,
    analogicos: [Faixa; 4],
    sensores: Sensores,
    /// Menor e maior valor de cada coisa que se move.
    curso: Curso,
    anterior: Option<Entrada>,
    ultimo_bruto: Vec<u8>,
    visivel: Option<EstadoVisivel>,
    esperas_vazias: u64,
    erro_de_leitura: Option<String>,
    duracao: Duration,
}

impl Acompanhamento {
    fn registrar(
        &mut self,
        dados: &[u8],
        resultado: &Result<Entrada, ErroEntrada>,
        calibracao: Option<&Calibracao>,
        instante: Duration,
    ) {
        let tipo = Resultado::de(resultado);
        self.contagem.registrar(dados, tipo);
        if self.primeiro_lido.is_some() || tipo == Resultado::Lido {
            self.total_desde_o_primeiro += 1;
        }
        let Ok(e) = resultado else {
            return;
        };
        if self.primeiro_lido.is_none() {
            self.primeiro_lido = Some(self.contagem.total);
            self.primeiro_instante = Some((instante, e.marca_de_tempo_dos_sensores));
        }
        self.lidos_desde_o_primeiro += 1;

        if let Some(anterior) = self.anterior {
            let passo = e.sequencia.wrapping_sub(anterior.sequencia);
            let s = &mut self.sequencia;
            s.pares += 1;
            match passo {
                1 => s.de_um += 1,
                0 => s.repetidos += 1,
                outro => {
                    s.saltos += 1;
                    s.maior_salto = s.maior_salto.max(outro);
                }
            }

            if let (Some(antes), Some(agora)) =
                (anterior.contador_do_bluetooth, e.contador_do_bluetooth)
            {
                let c = &mut self.contador;
                c.pares += 1;
                match agora.wrapping_sub(antes) & 0x0F {
                    1 => c.de_um += 1,
                    0 => c.repetidos += 1,
                    outro => {
                        c.saltos += 1;
                        c.maior_salto = c.maior_salto.max(outro);
                    }
                }
            }

            let avanco = e
                .marca_de_tempo_dos_sensores
                .wrapping_sub(anterior.marca_de_tempo_dos_sensores);
            let r = &mut self.relogio;
            r.pares += 1;
            if avanco > 0 && avanco < (1 << 31) {
                r.crescentes += 1;
                r.soma += u64::from(avanco);
                r.menor = Some(r.menor.map_or(avanco, |m| m.min(avanco)));
                r.maior = Some(r.maior.map_or(avanco, |m| m.max(avanco)));
            }
            self.soma_do_relogio += u64::from(avanco);
        }
        self.ultimo_instante = Some((instante, e.marca_de_tempo_dos_sensores));

        for (faixa, valor) in self.analogicos.iter_mut().zip([
            e.analogico_esquerdo.x,
            e.analogico_esquerdo.y,
            e.analogico_direito.x,
            e.analogico_direito.y,
        ]) {
            faixa.somar(valor);
        }
        self.sensores.somar(e, calibracao);
        self.curso.somar(e, self.anterior.as_ref(), calibracao);

        let visivel = EstadoVisivel::de(e);
        if self.visivel != Some(visivel) {
            println!(
                "[{:7.3} s] botões: {} | direcional: {:?} | toques: {}",
                instante.as_secs_f64(),
                formato::botoes_pressionados(e.botoes),
                e.direcional,
                formato::toques_ativos(&e.toques)
            );
            self.visivel = Some(visivel);
        }

        self.anterior = Some(*e);
        self.ultimo_bruto.clear();
        self.ultimo_bruto.extend_from_slice(dados);
    }
}

/// Resultado de uma conferência automática.
struct Conferencia {
    nome: &'static str,
    ok: bool,
    /// Só informa: não conta para o código de saída.
    informativa: bool,
    detalhe: String,
}

impl Conferencia {
    fn nova(nome: &'static str, ok: bool, detalhe: String) -> Self {
        Self {
            nome,
            ok,
            informativa: false,
            detalhe,
        }
    }
}

/// Subcomando `ler`.
pub(crate) fn executar(indice: Option<usize>, segundos: u64) -> Result<(), Falha> {
    let controle = dispositivo::abrir(indice)?;
    println!("Transporte: {:?}", controle.transporte);
    if controle.declarados.is_empty() {
        println!("Tamanhos declarados: desconhecidos (descritor não lido).");
    } else {
        println!("Tamanhos declarados no descritor (com o byte de identificador):");
        descritor::imprimir("  ", &controle.declarados);
    }

    println!();
    println!(
        "== Entrada antes da calibração ({} ms) ==",
        LEITURA_ANTES_DA_CALIBRACAO.as_millis()
    );
    let antes = ler_antes_da_calibracao(&controle)?;
    antes.imprimir(controle.transporte);

    println!();
    println!(
        "== Calibração (relatório de configuração 0x{:02X}) ==",
        calibracao::ID_DO_RELATORIO
    );
    let (calibracao, conferencia_da_calibracao) = ler_calibracao(&controle);

    println!();
    println!("== Relatórios de entrada por {segundos} s ==");
    let acompanhamento = acompanhar(
        &controle,
        Duration::from_secs(segundos),
        calibracao.as_ref(),
    );

    println!();
    println!("== Resumo ==");
    let a = &acompanhamento;
    let por_segundo = a.contagem.total as f64 / a.duracao.as_secs_f64().max(f64::EPSILON);
    println!(
        "duração: {:.2} s; {por_segundo:.1} relatórios por segundo; esperas de {ESPERA_POR_LEITURA_MS} ms sem dados: {}",
        a.duracao.as_secs_f64(),
        a.esperas_vazias
    );
    a.contagem.imprimir(controle.transporte);
    if let Some(bruto) = a.contagem.primeiros.get(&Resultado::CrcInvalido) {
        println!("diagnóstico do primeiro relatório com CRC inválido:");
        diagnosticar_crc(
            bruto,
            SEMENTE_ENTRADA,
            entrada::TAMANHO_BLUETOOTH,
            "entrada",
        );
    }

    let mut conferencias = vec![conferencia_da_calibracao];
    conferencias.extend(conferir(a, controle.transporte));

    println!();
    println!("== Conferências ==");
    for c in &conferencias {
        let marca = if c.ok { "OK" } else { "FALHOU" };
        let nota = if c.informativa { " (informativa)" } else { "" };
        println!("[{marca:^6}] {}{nota}: {}", c.nome, c.detalhe);
    }

    println!();
    println!("== Curso durante a leitura ==");
    a.curso.imprimir();

    println!();
    match &a.anterior {
        Some(e) => {
            println!("== Último estado lido ==");
            formato::imprimir_entrada(e, calibracao.as_ref());
            println!("bruto ({} bytes):", a.ultimo_bruto.len());
            let minimo = match controle.transporte {
                Transporte::Usb => entrada::TAMANHO_USB,
                Transporte::Bluetooth => entrada::TAMANHO_BLUETOOTH,
            };
            formato::imprimir_hex("    ", &a.ultimo_bruto, minimo);
        }
        None => println!("Nenhum estado lido com sucesso."),
    }

    let falhas = conferencias
        .iter()
        .filter(|c| !c.ok && !c.informativa)
        .count();
    if falhas > 0 {
        return Err(Falha::conferencia(format!(
            "{falhas} conferência(s) falharam"
        )));
    }
    Ok(())
}

fn ler_antes_da_calibracao(controle: &Controle) -> Result<Contagem, Falha> {
    let mut contagem = Contagem::default();
    let mut buffer = vec![0u8; TAMANHO_DO_BUFFER_DE_ENTRADA];
    let fim = Instant::now() + LEITURA_ANTES_DA_CALIBRACAO;
    while Instant::now() < fim {
        let n = controle
            .ler_entrada(&mut buffer, ESPERA_POR_LEITURA_MS)
            .map_err(|e| Falha::comunicacao(format!("a leitura de entrada falhou: {e}")))?;
        if let Some(dados) = buffer.get(..n).filter(|d| !d.is_empty()) {
            contagem.registrar(dados, Resultado::de(&entrada::interpretar(dados)));
        }
    }
    Ok(contagem)
}

/// Tenta alguns tamanhos de buffer, mostra o que voltou e passa pelo núcleo.
fn ler_calibracao(controle: &Controle) -> (Option<Calibracao>, Conferencia) {
    let id = calibracao::ID_DO_RELATORIO;
    let declarado = controle.declarado(TipoDeRelatorio::Configuracao, id);
    let maior = controle.maior_declarado(TipoDeRelatorio::Configuracao);
    let texto =
        |t: Option<usize>| t.map_or_else(|| "desconhecido".to_owned(), |t| format!("{t} bytes"));
    println!(
        "descritor: relatório 0x{id:02X} declarado com {}; maior relatório de configuração: {}",
        texto(declarado),
        texto(maior)
    );

    let mut tamanhos = vec![calibracao::TAMANHO, 64];
    tamanhos.extend(declarado);
    tamanhos.extend(maior);
    let mut vistos = Vec::new();
    tamanhos.retain(|t| {
        let novo = !vistos.contains(t);
        vistos.push(*t);
        novo
    });

    let mut escolhida: Option<(usize, Vec<u8>)> = None;
    for tamanho in tamanhos {
        match controle.ler_configuracao(id, tamanho) {
            Ok((n, buffer)) => {
                let alem = buffer.get(n..).is_some_and(|r| r.iter().any(|&b| b != 0));
                println!(
                    "  buffer de {tamanho} bytes: ok, hidapi devolveu {n} bytes{}",
                    if alem {
                        " (há bytes não zero depois do que foi devolvido)"
                    } else {
                        ""
                    }
                );
                let dados = buffer.get(..n).unwrap_or(&buffer).to_vec();
                match &escolhida {
                    None => escolhida = Some((tamanho, dados)),
                    Some((primeiro, anteriores)) => {
                        let iguais = anteriores.get(..calibracao::TAMANHO)
                            == dados.get(..calibracao::TAMANHO);
                        println!(
                            "    primeiros {} bytes {} os da leitura com buffer de {primeiro}",
                            calibracao::TAMANHO,
                            if iguais { "iguais a" } else { "DIFERENTES de" }
                        );
                    }
                }
            }
            Err(e) => println!("  buffer de {tamanho} bytes: falhou: {e}"),
        }
    }

    let Some((tamanho, dados)) = escolhida else {
        return (
            None,
            Conferencia::nova(
                "calibração",
                false,
                "nenhum tamanho de buffer funcionou".to_owned(),
            ),
        );
    };
    println!(
        "relatório usado (buffer de {tamanho} bytes, {} bytes devolvidos):",
        dados.len()
    );
    formato::imprimir_hex("    ", &dados, calibracao::TAMANHO);

    println!("campos como o núcleo os lê (i16 little-endian):");
    for (i, nome) in CAMPOS_DA_CALIBRACAO.iter().enumerate() {
        let d = 1 + 2 * i;
        if let Some(&[a, b]) = dados.get(d..d + 2).and_then(|r| r.first_chunk::<2>()) {
            println!("  byte {d:2}: {nome} = {}", i16::from_le_bytes([a, b]));
        }
    }

    if controle.transporte == Transporte::Bluetooth {
        diagnosticar_crc(
            &dados,
            SEMENTE_CONFIGURACAO,
            calibracao::TAMANHO,
            "calibração",
        );
    }

    match Calibracao::interpretar(&dados, controle.transporte) {
        Ok(c) => {
            println!("Calibracao::interpretar: ok");
            (
                Some(c),
                Conferencia::nova(
                    "calibração",
                    true,
                    format!(
                        "{} bytes devolvidos com buffer de {tamanho}; o núcleo aceitou",
                        dados.len()
                    ),
                ),
            )
        }
        Err(e) => {
            println!("Calibracao::interpretar: erro {e:?}");
            (
                None,
                Conferencia::nova(
                    "calibração",
                    false,
                    format!(
                        "o núcleo recusou: {e:?} ({} bytes devolvidos com buffer de {tamanho})",
                        dados.len()
                    ),
                ),
            )
        }
    }
}

/// Mostra o CRC onde o núcleo espera (nos quatro últimos bytes de um
/// relatório de `tamanho` bytes) e, se não bater, procura outras posições.
fn diagnosticar_crc(dados: &[u8], semente: u8, tamanho: usize, nome: &str) {
    let Some(quadro) = dados.get(..tamanho) else {
        println!(
            "CRC da {nome}: só {} bytes, menos que os {tamanho} esperados",
            dados.len()
        );
        return;
    };
    let (conteudo, crc) = quadro.split_at(tamanho - 4);
    let informado = crc.first_chunk::<4>().map_or(0, |b| u32::from_le_bytes(*b));
    let calculado = crc32_com_semente(semente, conteudo);
    println!(
        "CRC da {nome}: bytes {} a {} informam 0x{informado:08X}; calculado sobre os bytes 0 a {} com semente 0x{semente:02X}: 0x{calculado:08X} ({})",
        tamanho - 4,
        tamanho - 1,
        tamanho - 5,
        if informado == calculado {
            "confere"
        } else {
            "NÃO confere"
        }
    );
    if informado == calculado {
        return;
    }
    // Diagnóstico: alguma outra posição ou semente bate?
    let limite = dados.len().min(1024);
    let mut achou = false;
    for fim in 1..limite.saturating_sub(3) {
        let Some(informado) = dados
            .get(fim..)
            .and_then(|r| r.first_chunk::<4>())
            .map(|b| u32::from_le_bytes(*b))
        else {
            continue;
        };
        for s in [semente, 0xA1, 0xA2, 0xA3] {
            if dados
                .get(..fim)
                .is_some_and(|c| crc32_com_semente(s, c) == informado)
            {
                println!(
                    "  achado: CRC com semente 0x{s:02X} sobre os bytes 0 a {} bate com os bytes {fim} a {}",
                    fim - 1,
                    fim + 3
                );
                achou = true;
            }
        }
    }
    if !achou {
        println!("  nenhuma outra posição (até o byte {limite}) com as sementes A1, A2 e A3 bate");
    }
}

fn acompanhar(
    controle: &Controle,
    duracao: Duration,
    calibracao: Option<&Calibracao>,
) -> Acompanhamento {
    let mut a = Acompanhamento::default();
    let mut buffer = vec![0u8; TAMANHO_DO_BUFFER_DE_ENTRADA];
    let inicio = Instant::now();
    let fim = inicio + duracao;
    let mut ultimo_dado = inicio;
    let mut avisou = false;
    while Instant::now() < fim {
        let n = match controle.ler_entrada(&mut buffer, ESPERA_POR_LEITURA_MS) {
            Ok(n) => n,
            Err(e) => {
                println!("erro de leitura: {e}");
                a.erro_de_leitura = Some(e);
                break;
            }
        };
        let Some(dados) = buffer.get(..n).filter(|d| !d.is_empty()) else {
            a.esperas_vazias += 1;
            if !avisou && ultimo_dado.elapsed() > SILENCIO_PARA_AVISO {
                println!(
                    "aviso: nenhum relatório há mais de {} s; o controle pode ter desligado",
                    SILENCIO_PARA_AVISO.as_secs()
                );
                avisou = true;
            }
            continue;
        };
        ultimo_dado = Instant::now();
        avisou = false;
        let resultado = entrada::interpretar(dados);
        a.registrar(dados, &resultado, calibracao, inicio.elapsed());
    }
    a.duracao = inicio.elapsed();
    a
}

fn conferir(a: &Acompanhamento, transporte: Transporte) -> Vec<Conferencia> {
    let mut lista = Vec::new();

    lista.push(match a.primeiro_lido {
        None => Conferencia::nova(
            "taxa de sucesso",
            false,
            format!(
                "nenhum relatório completo lido em {} recebidos",
                a.contagem.total
            ),
        ),
        Some(primeiro) => {
            let taxa =
                100.0 * a.lidos_desde_o_primeiro as f64 / a.total_desde_o_primeiro.max(1) as f64;
            Conferencia::nova(
                "taxa de sucesso",
                a.lidos_desde_o_primeiro == a.total_desde_o_primeiro,
                format!(
                    "{} de {} relatórios desde o primeiro completo ({taxa:.1}%); {} antes dele",
                    a.lidos_desde_o_primeiro,
                    a.total_desde_o_primeiro,
                    primeiro - 1
                ),
            )
        }
    });

    let s = &a.sequencia;
    lista.push(if s.pares == 0 {
        Conferencia::nova(
            "sequência avança",
            false,
            "menos de dois relatórios lidos".to_owned(),
        )
    } else {
        // Num controle real o campo só avança por USB; por Bluetooth fica parado.
        // Por isso, no Bluetooth a conferência só informa e não reprova a leitura.
        let por_bluetooth = transporte == Transporte::Bluetooth;
        Conferencia {
            informativa: por_bluetooth,
            ..Conferencia::nova(
                "sequência avança",
                s.repetidos == 0
                    && s.de_um as f64 >= FRACAO_MINIMA_DE_PASSOS_DE_UM * s.pares as f64,
                format!(
                    "{} de {} passos foram +1; {} repetidos; {} saltos (maior: +{}){}",
                    s.de_um,
                    s.pares,
                    s.repetidos,
                    s.saltos,
                    s.maior_salto,
                    if por_bluetooth {
                        "; por Bluetooth o campo não avança"
                    } else {
                        ""
                    }
                ),
            )
        }
    });

    let c = &a.contador;
    if c.pares > 0 {
        lista.push(Conferencia::nova(
                "contador do Bluetooth avança",
                c.repetidos == 0
                    && c.de_um as f64 >= FRACAO_MINIMA_DE_PASSOS_DE_UM * c.pares as f64,
                format!(
                    "{} de {} passos foram +1 (de 0 a 15, dando a volta); {} repetidos; {} saltos (maior: +{})",
                    c.de_um, c.pares, c.repetidos, c.saltos, c.maior_salto
                ),
        ));
    }

    let r = &a.relogio;
    lista.push(if r.pares == 0 {
        Conferencia::nova(
            "marca de tempo cresce",
            false,
            "menos de dois relatórios lidos".to_owned(),
        )
    } else {
        let media = r.soma as f64 / r.crescentes.max(1) as f64;
        Conferencia::nova(
            "marca de tempo cresce",
            r.crescentes == r.pares,
            format!(
                "{} de {} passos crescentes; passo médio {media:.0} unidades ({:.1} µs), menor {}, maior {}",
                r.crescentes,
                r.pares,
                media / UNIDADES_DO_RELOGIO_POR_MICROSSEGUNDO,
                r.menor.unwrap_or(0),
                r.maior.unwrap_or(0)
            ),
        )
    });

    lista.push(match (a.primeiro_instante, a.ultimo_instante) {
        (Some((t0, _)), Some((t1, _))) if t1 > t0 && a.soma_do_relogio > 0 => {
            let computador = (t1 - t0).as_secs_f64() * 1e6;
            let sensores = a.soma_do_relogio as f64 / UNIDADES_DO_RELOGIO_POR_MICROSSEGUNDO;
            let razao = sensores / computador;
            Conferencia::nova(
                "relógio dos sensores em 1/3 µs",
                (razao - 1.0).abs() <= TOLERANCIA_DO_RELOGIO,
                format!(
                    "entre o primeiro e o último relatório lido: {:.0} µs pelo relógio dos sensores, {:.0} µs pelo computador (razão {razao:.3}; tolerância {:.0}%)",
                    sensores,
                    computador,
                    TOLERANCIA_DO_RELOGIO * 100.0
                ),
            )
        }
        _ => Conferencia::nova(
            "relógio dos sensores em 1/3 µs",
            false,
            "relatórios insuficientes para comparar".to_owned(),
        ),
    });

    let [ex, ey, dx, dy] = a.analogicos.map(|f| f.media());
    let perto = |v: f64| (v - CENTRO_DO_ANALOGICO).abs() <= TOLERANCIA_DO_ANALOGICO;
    let [fex, fey, fdx, fdy] = a.analogicos;
    lista.push(Conferencia {
        nome: "analógicos perto do centro",
        ok: a.analogicos[0].n > 0 && [ex, ey, dx, dy].into_iter().all(perto),
        informativa: true,
        detalhe: format!(
            "esquerdo médio ({ex:.1}, {ey:.1}) faixa x {}..{} y {}..{}; direito médio ({dx:.1}, {dy:.1}) faixa x {}..{} y {}..{}; aceito 128 ± 20",
            fex.menor, fex.maior, fey.menor, fey.maior, fdx.menor, fdx.maior, fdy.menor, fdy.maior
        ),
    });

    let sensores = &a.sensores;
    let bruto_acel = media_de_tres(sensores.acelerometro_bruto, sensores.n);
    let bruto_giro = media_de_tres(sensores.giroscopio_bruto, sensores.n);
    if sensores.n_calibrados == 0 {
        let motivo = format!(
            "sem calibração não dá para conferir; média bruta do acelerômetro ({:.1}, {:.1}, {:.1}), do giroscópio ({:.1}, {:.1}, {:.1})",
            bruto_acel[0],
            bruto_acel[1],
            bruto_acel[2],
            bruto_giro[0],
            bruto_giro[1],
            bruto_giro[2]
        );
        lista.push(Conferencia::nova(
            "aceleração em repouso perto de 1 g",
            false,
            motivo.clone(),
        ));
        lista.push(Conferencia::nova(
            "giroscópio em repouso perto de zero",
            false,
            motivo,
        ));
    } else {
        let um_g = f64::from(ACELEROMETRO_UNIDADES_POR_G);
        let acel = media_de_tres(sensores.acelerometro, sensores.n_calibrados);
        let modulo_da_media = modulo(acel);
        let media_dos_modulos = sensores.soma_dos_modulos / sensores.n_calibrados as f64;
        lista.push(Conferencia::nova(
            "aceleração em repouso perto de 1 g",
            (modulo_da_media - um_g).abs() <= TOLERANCIA_DE_1_G * um_g,
            format!(
                "média calibrada (x, y, z) = ({:.1}, {:.1}, {:.1}) = ({:.4}, {:.4}, {:.4}) g; módulo {modulo_da_media:.1} ({:.4} g; aceito {um_g:.0} ± 10%); média dos módulos {media_dos_modulos:.1}, de {:.1} a {:.1}; média bruta ({:.1}, {:.1}, {:.1})",
                acel[0],
                acel[1],
                acel[2],
                acel[0] / um_g,
                acel[1] / um_g,
                acel[2] / um_g,
                modulo_da_media / um_g,
                sensores.menor_modulo.unwrap_or(0.0),
                sensores.maior_modulo.unwrap_or(0.0),
                bruto_acel[0],
                bruto_acel[1],
                bruto_acel[2]
            ),
        ));

        let por_grau = f64::from(GIROSCOPIO_UNIDADES_POR_GRAU_POR_SEGUNDO);
        let giro = media_de_tres(sensores.giroscopio, sensores.n_calibrados).map(|v| v / por_grau);
        lista.push(Conferencia::nova(
            "giroscópio em repouso perto de zero",
            giro.iter().all(|v| v.abs() <= TOLERANCIA_DO_GIROSCOPIO),
            format!(
                "média calibrada (arfagem, guinada, rolagem) = ({:.3}, {:.3}, {:.3}) °/s (aceito ± {TOLERANCIA_DO_GIROSCOPIO} °/s); média bruta ({:.2}, {:.2}, {:.2})",
                giro[0], giro[1], giro[2], bruto_giro[0], bruto_giro[1], bruto_giro[2]
            ),
        ));
    }

    lista.push(match &a.anterior {
        None => Conferencia::nova("bateria", false, "nenhum estado lido".to_owned()),
        Some(e) => {
            let bruto = a
                .ultimo_bruto
                .get(inicio_do_corpo(transporte) + BATERIA_NO_CORPO)
                .map_or_else(|| "?".to_owned(), |b| format!("0x{b:02X}"));
            Conferencia::nova(
                "bateria",
                e.bateria.estado != entrada::EstadoDaBateria::Desconhecido,
                format!(
                    "{}%, {:?} (byte de estado bruto {bruto})",
                    e.bateria.percentual, e.bateria.estado
                ),
            )
        }
    });

    lista.push(match &a.erro_de_leitura {
        None => Conferencia::nova("leitura sem erro", true, "nenhum erro do hidapi".to_owned()),
        Some(e) => Conferencia::nova("leitura sem erro", false, e.clone()),
    });

    lista
}
