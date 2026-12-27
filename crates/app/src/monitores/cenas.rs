//! As cenas: cada uma guarda onde fica a imagem, a resolução, o HDR e a saída
//! de som, e um lado do direcional leva a ela.
//!
//! O aplicativo vem com três (Mesa, Os dois e Sofá), e a pessoa cria,
//! renomeia e apaga quantas quiser. Só a primeira é fixa: é a **mesa**, com a
//! imagem no monitor da mesa e o gesto da esquerda. É ela que devolve a imagem
//! a quem foi para a TV e não enxerga nada, e por isso não se apaga nem muda
//! de lado.
//!
//! As cenas ficam no arquivo `scenes.ini`, ao lado do `config.ini` e no mesmo
//! formato: tudo em inglês, uma seção por cena, e o que não se entende fica
//! com o padrão. É um arquivo à parte porque uma versão anterior do DSR grava
//! o `config.ini` inteiro sem saber das cenas, e elas se perderiam.

use std::fmt::Write as _;
use std::str::FromStr;

use crate::idioma::{com, t};

/// Nome do arquivo na pasta de configuração.
pub const ARQUIVO: &str = "scenes.ini";
/// Quantas cenas cabem. É só para um arquivo estragado não virar milhares.
pub const MAXIMO: usize = 32;
/// Maior nome escrito pela pessoa, em letras.
pub const MAIOR_NOME: usize = 24;
/// A cena da mesa, que sempre existe.
pub const MESA: u32 = 1;

/// Uma resolução.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Modo {
    /// Pixels na largura.
    pub largura: u32,
    /// Pixels na altura.
    pub altura: u32,
    /// Quadros por segundo.
    pub hz: u32,
}

impl Modo {
    /// Como se lê na tela: "4K, 120 Hz", "1440p, 165 Hz".
    pub fn nome(self) -> String {
        let tamanho = match (self.largura, self.altura) {
            (3840, 2160) => "4K".to_owned(),
            (7680, 4320) => "8K".to_owned(),
            (largura, altura) if largura * 9 == altura * 16 => format!("{altura}p"),
            (largura, altura) => format!("{largura} × {altura}"),
        };
        format!("{tamanho}, {} Hz", self.hz)
    }

    fn para_texto(self) -> String {
        format!("{}x{}@{}", self.largura, self.altura, self.hz)
    }

    fn de_texto(texto: &str) -> Option<Self> {
        let (tamanho, hz) = texto.split_once('@')?;
        let (largura, altura) = tamanho.split_once('x')?;
        let modo = Self {
            largura: largura.trim().parse().ok()?,
            altura: altura.trim().parse().ok()?,
            hz: hz.trim().parse().ok()?,
        };
        (modo.largura > 0 && modo.altura > 0 && modo.hz > 0).then_some(modo)
    }
}

/// Um lado do direcional.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lado {
    /// Esquerda: a mesa.
    Esquerda,
    /// Cima.
    Cima,
    /// Direita.
    Direita,
    /// Baixo.
    Baixo,
}

impl Lado {
    /// Na ordem em que uma cena nova os ocupa.
    pub const TODOS: [Self; 4] = [Self::Esquerda, Self::Cima, Self::Direita, Self::Baixo];
    /// Na ordem em que aparecem na faixa do gesto: os do meio no meio.
    pub const DA_FAIXA: [Self; 4] = [Self::Esquerda, Self::Cima, Self::Baixo, Self::Direita];
}

/// Em quais monitores a cena põe imagem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Imagem {
    /// Só no monitor da mesa, ou nos da mesa, se há mais de um.
    Mesa,
    /// Só na TV.
    Tv,
    /// Em todos, lado a lado.
    LadoALado,
    /// A mesma imagem na mesa e na TV.
    Igual,
}

impl Imagem {
    /// Na ordem da tela.
    pub const TODAS: [Self; 4] = [Self::Mesa, Self::Tv, Self::LadoALado, Self::Igual];

    /// A cena acende a TV.
    pub const fn usa_a_tv(self) -> bool {
        !matches!(self, Self::Mesa)
    }

    /// A imagem de cada monitor é uma só: dá para escolher a resolução.
    pub const fn tem_resolucao(self) -> bool {
        matches!(self, Self::Mesa | Self::Tv)
    }
}

/// Uma saída de som do sistema, escolhida para uma cena. O nome vai junto
/// porque a saída some da lista quando o aparelho dela desliga.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaidaEscolhida {
    /// Como o sistema a chama.
    pub id: String,
    /// O nome que a pessoa vê.
    pub nome: String,
}

impl SaidaEscolhida {
    /// A saída, com o nome limpo do que não cabe numa linha.
    pub fn nova(id: &str, nome: &str) -> Self {
        let nome: String = nome.chars().filter(|c| !c.is_control()).collect();
        Self {
            id: id.to_owned(),
            nome: nome.trim().to_owned(),
        }
    }
}

/// Por onde sai o som da cena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Som {
    /// Por onde já estava saindo.
    Continua,
    /// Pela TV, seja qual for o nome da saída dela. O Windows só a mostra com
    /// a TV acesa, e por isso ela tem um lugar próprio na lista.
    DaTv,
    /// Por esta saída do sistema.
    Saida(SaidaEscolhida),
}

/// Os nomes prontos, para dar nome a uma cena só com o controle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NomePronto {
    /// Mesa.
    Mesa,
    /// Sofá.
    Sofa,
    /// Os dois.
    OsDois,
    /// Filme.
    Filme,
    /// Jogo.
    Jogo,
    /// Trabalho.
    Trabalho,
    /// Visita.
    Visita,
    /// Quarto.
    Quarto,
}

impl NomePronto {
    /// Na ordem em que a tela os oferece.
    pub const TODOS: [Self; 8] = [
        Self::Mesa,
        Self::Sofa,
        Self::OsDois,
        Self::Filme,
        Self::Jogo,
        Self::Trabalho,
        Self::Visita,
        Self::Quarto,
    ];

    fn texto(self) -> &'static str {
        let t = t();
        match self {
            Self::Mesa => t.cena_mesa,
            Self::Sofa => t.cena_sofa,
            Self::OsDois => t.cena_os_dois,
            Self::Filme => t.cena_filme,
            Self::Jogo => t.cena_jogo,
            Self::Trabalho => t.cena_trabalho,
            Self::Visita => t.cena_visita,
            Self::Quarto => t.cena_quarto,
        }
    }

    const fn chave(self) -> &'static str {
        match self {
            Self::Mesa => "desk",
            Self::Sofa => "couch",
            Self::OsDois => "both",
            Self::Filme => "movie",
            Self::Jogo => "game",
            Self::Trabalho => "work",
            Self::Visita => "guests",
            Self::Quarto => "bedroom",
        }
    }
}

/// O nome de uma cena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nome {
    /// Um dos prontos: muda com o idioma.
    Pronto(NomePronto),
    /// Escrito pela pessoa.
    Livre(String),
    /// "Cena 9", quando os prontos acabaram.
    Numero(u32),
}

impl Nome {
    /// O nome no idioma em uso.
    pub fn texto(&self) -> String {
        match self {
            Self::Pronto(pronto) => pronto.texto().to_owned(),
            Self::Livre(nome) => nome.clone(),
            Self::Numero(numero) => com(t().cena_numero, &[numero]),
        }
    }

    /// O nome escrito pela pessoa, sem o que não cabe numa linha. `None` se
    /// não sobra nada.
    pub fn escrito(texto: &str) -> Option<Self> {
        let limpo: String = texto
            .chars()
            .filter(|c| !c.is_control() && *c != '"')
            .collect();
        let limpo: String = limpo.trim().chars().take(MAIOR_NOME).collect();
        let limpo = limpo.trim_end();
        (!limpo.is_empty()).then(|| Self::Livre(limpo.to_owned()))
    }

    fn para_texto(&self) -> String {
        match self {
            Self::Pronto(pronto) => pronto.chave().to_owned(),
            Self::Livre(nome) => format!("\"{nome}\""),
            Self::Numero(numero) => format!("#{numero}"),
        }
    }

    fn de_texto(texto: &str) -> Option<Self> {
        if let Some(nome) = texto.strip_prefix('"') {
            return Self::escrito(nome.trim_end_matches('"'));
        }
        if let Some(numero) = texto.strip_prefix('#') {
            return numero.parse().ok().map(Self::Numero);
        }
        NomePronto::TODOS
            .into_iter()
            .find(|pronto| pronto.chave().eq_ignore_ascii_case(texto))
            .map(Self::Pronto)
    }
}

/// Uma cena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cena {
    /// O que a identifica enquanto ela muda de nome e de ajustes.
    pub id: u32,
    /// O nome.
    pub nome: Nome,
    /// O lado do direcional que leva a ela.
    pub lado: Lado,
    /// Onde fica a imagem.
    pub imagem: Imagem,
    /// A resolução. `None`: a que o sistema lembra para esse arranjo, que na
    /// primeira vez é a melhor do monitor.
    pub modo: Option<Modo>,
    /// HDR nos monitores acesos que o têm.
    pub hdr: bool,
    /// Por onde sai o som.
    pub som: Som,
    /// Perguntar se a imagem chegou: sem resposta, ela volta.
    pub confirmar: bool,
}

impl Cena {
    /// É a mesa, que não se apaga, não muda de lado e não sai da mesa.
    pub const fn e_a_mesa(&self) -> bool {
        self.id == MESA
    }
}

/// Todas as cenas. Nunca está vazia, e a primeira é a mesa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cenas(Vec<Cena>);

/// O que se sabe do computador antes de a pessoa escolher qualquer coisa: a
/// cena da mesa começa igual a como a mesa está.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MesaDeAgora {
    /// A saída de som em uso, se não é a da TV.
    pub som: Option<SaidaEscolhida>,
    /// O HDR do monitor da mesa.
    pub hdr: bool,
}

impl MesaDeAgora {
    /// A cena da mesa, igual a como a mesa está.
    fn cena(&self) -> Cena {
        Cena {
            id: MESA,
            nome: Nome::Pronto(NomePronto::Mesa),
            lado: Lado::Esquerda,
            imagem: Imagem::Mesa,
            modo: None,
            hdr: self.hdr,
            som: self.som.clone().map_or(Som::Continua, Som::Saida),
            confirmar: false,
        }
    }
}

impl Cenas {
    /// As três com que o aplicativo vem.
    pub fn padrao(mesa: &MesaDeAgora) -> Self {
        Self(vec![
            mesa.cena(),
            Cena {
                id: 2,
                nome: Nome::Pronto(NomePronto::OsDois),
                lado: Lado::Cima,
                imagem: Imagem::LadoALado,
                modo: None,
                hdr: mesa.hdr,
                som: Som::Continua,
                confirmar: false,
            },
            Cena {
                id: 3,
                nome: Nome::Pronto(NomePronto::Sofa),
                lado: Lado::Direita,
                imagem: Imagem::Tv,
                modo: None,
                hdr: true,
                som: Som::DaTv,
                confirmar: true,
            },
        ])
    }

    /// As cenas, na ordem da tela.
    pub fn lista(&self) -> &[Cena] {
        &self.0
    }

    /// A cena deste número.
    pub fn cena(&self, id: u32) -> Option<&Cena> {
        self.0.iter().find(|cena| cena.id == id)
    }

    /// As cenas de um lado do direcional, na ordem em que o gesto passa por
    /// elas.
    pub fn do_lado(&self, lado: Lado) -> impl Iterator<Item = &Cena> {
        self.0.iter().filter(move |cena| cena.lado == lado)
    }

    /// Muda uma cena. O que é fixo na mesa fica como era.
    pub fn mudar(&mut self, id: u32, mudanca: impl FnOnce(&mut Cena)) {
        if let Some(cena) = self.0.iter_mut().find(|cena| cena.id == id) {
            mudanca(cena);
            cena.id = id;
        }
        self.corrigir();
    }

    /// Cria uma cena igual a `modelo`, com o primeiro nome pronto livre e no
    /// lado do direcional com menos cenas. Devolve o número dela, ou `None` se
    /// não cabe mais.
    pub fn nova(&mut self, modelo: u32) -> Option<u32> {
        if self.0.len() >= MAXIMO {
            return None;
        }
        let modelo = self.cena(modelo).or_else(|| self.0.first())?.clone();
        let id = self.0.iter().map(|cena| cena.id).max()?.checked_add(1)?;
        let nome = self
            .proximo_nome_pronto(None)
            .map_or(Nome::Numero(id), Nome::Pronto);
        // O primeiro lado vazio na ordem de sempre; com todos ocupados, o que
        // tem menos. A esquerda fica por último: lá a primeira é a mesa.
        let lado = Lado::TODOS
            .into_iter()
            .min_by_key(|lado| (self.do_lado(*lado).count(), *lado == Lado::Esquerda))?;
        self.0.push(Cena {
            id,
            nome,
            lado,
            ..modelo
        });
        self.corrigir();
        Some(id)
    }

    /// Apaga uma cena. A mesa não se apaga.
    pub fn apagar(&mut self, id: u32) {
        if id != MESA {
            self.0.retain(|cena| cena.id != id);
        }
    }

    /// O nome pronto que vem depois do da cena, pulando os que outra usa.
    /// `None` se não há nenhum livre.
    pub fn proximo_nome_pronto(&self, id: Option<u32>) -> Option<NomePronto> {
        let atual = id.and_then(|id| self.cena(id)).map(|cena| &cena.nome);
        let depois_de = NomePronto::TODOS
            .iter()
            .position(|pronto| atual == Some(&Nome::Pronto(*pronto)))
            .map_or(0, |posicao| posicao + 1);
        (0..NomePronto::TODOS.len())
            .filter_map(|passo| {
                NomePronto::TODOS
                    .get((depois_de + passo) % NomePronto::TODOS.len())
                    .copied()
            })
            .find(|pronto| {
                self.0
                    .iter()
                    .all(|cena| cena.nome != Nome::Pronto(*pronto) || Some(cena.id) == id)
            })
            .filter(|pronto| atual != Some(&Nome::Pronto(*pronto)))
    }

    /// Garante o que o resto do aplicativo supõe: a mesa existe, é a primeira
    /// e é a mesa; nenhum número se repete.
    fn corrigir(&mut self) {
        let mut vistos = Vec::new();
        self.0.retain(|cena| {
            let nova = !vistos.contains(&cena.id);
            vistos.push(cena.id);
            nova
        });
        match self.0.iter().position(|cena| cena.id == MESA) {
            Some(0) => {}
            Some(posicao) => {
                let mesa = self.0.remove(posicao);
                self.0.insert(0, mesa);
            }
            None => self.0.insert(0, MesaDeAgora::default().cena()),
        }
        if let Some(mesa) = self.0.first_mut() {
            mesa.lado = Lado::Esquerda;
            mesa.imagem = Imagem::Mesa;
        }
        self.0.truncate(MAXIMO);
        for cena in &mut self.0 {
            if !cena.imagem.tem_resolucao() {
                cena.modo = None;
            }
        }
    }

    /// O arquivo em texto.
    pub fn para_texto(&self) -> String {
        let mut texto = String::from(
            "; DSR scenes. The app rewrites this file; edit it only with DSR closed.\n",
        );
        for cena in &self.0 {
            let modo = cena
                .modo
                .map_or_else(|| "auto".to_owned(), Modo::para_texto);
            let som = match &cena.som {
                Som::Continua => "keep".to_owned(),
                Som::DaTv => "tv".to_owned(),
                Som::Saida(saida) => format!("{}\nsound_name = {}", saida.id, saida.nome),
            };
            let _ = write!(
                texto,
                "\n[scene.{}]\nname = {}\nside = {}\nimage = {}\nresolution = {modo}\n\
                 hdr = {}\nsound = {som}\nconfirm = {}\n",
                cena.id,
                cena.nome.para_texto(),
                nome_de(&LADOS, cena.lado),
                nome_de(&IMAGENS, cena.imagem),
                cena.hdr,
                cena.confirmar,
            );
        }
        texto
    }

    /// As cenas de um texto. `None` se não há nenhuma nele.
    pub fn de_texto(texto: &str) -> Option<Self> {
        let mut cenas: Vec<Cena> = Vec::new();
        let mut dentro = false;
        for linha in texto.lines().map(str::trim) {
            if linha.is_empty() || linha.starts_with(';') || linha.starts_with('#') {
                continue;
            }
            if let Some(secao) = linha.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let id = secao.trim().strip_prefix("scene.").map(u32::from_str);
                dentro = false;
                if let Some(Ok(id)) = id
                    && id >= MESA
                    && cenas.len() < MAXIMO
                {
                    dentro = true;
                    cenas.push(Cena {
                        id,
                        nome: Nome::Numero(id),
                        lado: Lado::Baixo,
                        imagem: Imagem::Mesa,
                        modo: None,
                        hdr: false,
                        som: Som::Continua,
                        confirmar: true,
                    });
                }
                continue;
            }
            if dentro
                && let Some(cena) = cenas.last_mut()
                && let Some((chave, valor)) = linha.split_once('=')
            {
                aplicar(cena, &chave.trim().to_ascii_lowercase(), valor.trim());
            }
        }
        if cenas.is_empty() {
            return None;
        }
        let mut cenas = Self(cenas);
        cenas.corrigir();
        Some(cenas)
    }
}

const LADOS: [(Lado, &str); 4] = [
    (Lado::Esquerda, "left"),
    (Lado::Cima, "up"),
    (Lado::Direita, "right"),
    (Lado::Baixo, "down"),
];
const IMAGENS: [(Imagem, &str); 4] = [
    (Imagem::Mesa, "desk"),
    (Imagem::Tv, "tv"),
    (Imagem::LadoALado, "side_by_side"),
    (Imagem::Igual, "same"),
];

fn nome_de<T: PartialEq>(tabela: &[(T, &'static str)], valor: T) -> &'static str {
    tabela
        .iter()
        .find(|(este, _)| *este == valor)
        .map_or("", |(_, nome)| nome)
}

fn valor_de<T: Copy>(tabela: &[(T, &str)], nome: &str) -> Option<T> {
    tabela
        .iter()
        .find(|(_, este)| este.eq_ignore_ascii_case(nome))
        .map(|(valor, _)| *valor)
}

fn aplicar(cena: &mut Cena, chave: &str, valor: &str) {
    fn trocar<T>(lugar: &mut T, valor: Option<T>) {
        if let Some(valor) = valor {
            *lugar = valor;
        }
    }
    let booleano = || valor.to_ascii_lowercase().parse::<bool>().ok();
    match chave {
        "name" => trocar(&mut cena.nome, Nome::de_texto(valor)),
        "side" => trocar(&mut cena.lado, valor_de(&LADOS, valor)),
        "image" => trocar(&mut cena.imagem, valor_de(&IMAGENS, valor)),
        "resolution" => cena.modo = Modo::de_texto(valor),
        "hdr" => trocar(&mut cena.hdr, booleano()),
        "confirm" => trocar(&mut cena.confirmar, booleano()),
        "sound" => {
            cena.som = match valor {
                "keep" | "" => Som::Continua,
                "tv" => Som::DaTv,
                id => Som::Saida(SaidaEscolhida::nova(id, "")),
            }
        }
        "sound_name" => {
            if let Som::Saida(saida) = &mut cena.som {
                *saida = SaidaEscolhida::nova(&saida.id, valor);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn padrao() -> Cenas {
        Cenas::padrao(&MesaDeAgora::default())
    }

    fn mexidas() -> Cenas {
        let mut cenas = Cenas::padrao(&MesaDeAgora {
            som: Some(SaidaEscolhida::nova(
                "{0.0.0.00000000}.{fone}",
                "Fone = 'bom'",
            )),
            hdr: true,
        });
        let filme = cenas.nova(3).expect("cabe");
        cenas.mudar(filme, |c| {
            c.nome = Nome::escrito("Cinema da família").expect("nome");
            c.modo = Some(Modo {
                largura: 3840,
                altura: 2160,
                hz: 120,
            });
            c.som = Som::Saida(SaidaEscolhida::nova("saída = com ; tudo", ""));
            c.lado = Lado::Direita;
        });
        let igual = cenas.nova(MESA).expect("cabe");
        cenas.mudar(igual, |c| {
            c.imagem = Imagem::Igual;
            c.nome = Nome::Numero(5);
        });
        cenas
    }

    #[test]
    fn o_aplicativo_vem_com_mesa_os_dois_e_sofa() {
        let cenas = padrao();
        let nomes: Vec<String> = cenas.lista().iter().map(|c| c.nome.texto()).collect();
        assert_eq!(nomes, ["Mesa", "Os dois", "Sofá"]);
        assert!(cenas.lista().iter().all(|c| c.confirmar == (c.id == 3)));
    }

    #[test]
    fn a_mesa_comeca_como_a_mesa_esta() {
        let cenas = Cenas::padrao(&MesaDeAgora {
            som: Some(SaidaEscolhida::nova("fone", "Fone")),
            hdr: true,
        });
        let mesa = cenas.cena(MESA).expect("a mesa");
        assert_eq!(mesa.som, Som::Saida(SaidaEscolhida::nova("fone", "Fone")));
        assert!(mesa.hdr);
        // Sem saída conhecida, o som não muda.
        assert_eq!(padrao().cena(MESA).expect("a mesa").som, Som::Continua);
    }

    #[test]
    fn o_texto_volta_igual() {
        for cenas in [padrao(), mexidas()] {
            assert_eq!(Cenas::de_texto(&cenas.para_texto()), Some(cenas));
        }
    }

    #[test]
    fn o_arquivo_e_em_ingles_e_cada_cena_tem_a_sua_secao() {
        let texto = padrao().para_texto();
        assert!(texto.is_ascii());
        for linha in ["[scene.1]", "[scene.3]", "name = couch", "sound = tv"] {
            assert!(texto.lines().any(|l| l == linha), "{linha}\n{texto}");
        }
    }

    #[test]
    fn texto_estragado_nao_impede_nada() {
        assert_eq!(Cenas::de_texto(""), None);
        assert_eq!(Cenas::de_texto("[app]\ntheme = dark\n"), None);
        // Valor sem sentido: vale o padrão, e a mesa aparece mesmo que falte.
        let cenas = Cenas::de_texto(
            "[scene.7]\nname = nada disso\nside = longe\nimage = teto\nresolution = 1x\n\
             hdr = talvez\nquero = mais\nsem igual\n[scene.x]\nname = couch\n[scene.7]\nhdr = true\n",
        )
        .expect("há uma cena");
        let ids: Vec<u32> = cenas.lista().iter().map(|c| c.id).collect();
        assert_eq!(ids, [MESA, 7]);
        let sete = cenas.cena(7).expect("a sete");
        assert_eq!(sete.nome, Nome::Numero(7));
        assert_eq!((sete.modo, sete.hdr), (None, false));
    }

    #[test]
    fn a_mesa_nao_se_apaga_nem_sai_da_mesa() {
        let mut cenas = padrao();
        cenas.apagar(MESA);
        cenas.mudar(MESA, |c| {
            c.lado = Lado::Baixo;
            c.imagem = Imagem::Tv;
            c.id = 9;
            c.hdr = true;
        });
        let mesa = cenas.cena(MESA).expect("a mesa");
        assert_eq!((mesa.lado, mesa.imagem), (Lado::Esquerda, Imagem::Mesa));
        assert!(mesa.hdr);
        // Nem escrevendo no arquivo.
        let texto = cenas.para_texto().replace("image = desk", "image = tv");
        let lidas = Cenas::de_texto(&texto).expect("cenas");
        assert_eq!(lidas.cena(MESA).expect("a mesa").imagem, Imagem::Mesa);
        assert_eq!(
            lidas.do_lado(Lado::Esquerda).next().map(|c| c.id),
            Some(MESA)
        );
    }

    #[test]
    fn a_nova_nasce_igual_ao_modelo_num_lado_livre() {
        let mut cenas = padrao();
        let id = cenas.nova(3).expect("cabe");
        let (nova, sofa) = (
            cenas.cena(id).expect("nova"),
            cenas.cena(3).expect("o sofá"),
        );
        assert_eq!(nova.lado, Lado::Baixo);
        assert_eq!(nova.nome, Nome::Pronto(NomePronto::Filme));
        assert_eq!(
            (&nova.som, nova.imagem, nova.hdr, nova.confirmar),
            (&sofa.som, sofa.imagem, sofa.hdr, sofa.confirmar)
        );
    }

    #[test]
    fn cabem_quantas_a_pessoa_quiser_e_todas_tem_nome_e_lado() {
        let mut cenas = padrao();
        while cenas.nova(MESA).is_some() {}
        assert_eq!(cenas.lista().len(), MAXIMO);
        let mut nomes: Vec<String> = cenas.lista().iter().map(|c| c.nome.texto()).collect();
        nomes.sort();
        nomes.dedup();
        assert_eq!(nomes.len(), MAXIMO, "nome repetido");
        for lado in Lado::TODOS {
            assert_eq!(cenas.do_lado(lado).count(), MAXIMO / 4, "{lado:?}");
        }
        assert_eq!(Cenas::de_texto(&cenas.para_texto()), Some(cenas));
    }

    #[test]
    fn apagar_libera_o_nome_e_o_lado() {
        let mut cenas = padrao();
        cenas.apagar(3);
        assert_eq!(cenas.lista().len(), 2);
        let id = cenas.nova(MESA).expect("cabe");
        let nova = cenas.cena(id).expect("nova");
        assert_eq!(nova.nome, Nome::Pronto(NomePronto::Sofa));
        assert_eq!(nova.lado, Lado::Direita);
    }

    #[test]
    fn os_nomes_prontos_dao_a_volta_pulando_os_usados() {
        let mut cenas = padrao();
        let mut vistos = Vec::new();
        for _ in 0..6 {
            let nome = cenas.proximo_nome_pronto(Some(3)).expect("há livre");
            cenas.mudar(3, |c| c.nome = Nome::Pronto(nome));
            vistos.push(nome.chave());
        }
        assert_eq!(
            vistos,
            ["movie", "game", "work", "guests", "bedroom", "couch"]
        );
    }

    #[test]
    fn nome_escrito_fica_limpo_e_curto() {
        assert_eq!(Nome::escrito("  \n "), None);
        assert_eq!(
            Nome::escrito(" a\"b\nc "),
            Some(Nome::Livre("abc".to_owned()))
        );
        let Some(Nome::Livre(nome)) = Nome::escrito(&"é".repeat(99)) else {
            panic!("devia caber");
        };
        assert_eq!(nome.chars().count(), MAIOR_NOME);
    }

    #[test]
    fn a_resolucao_se_le_como_a_pessoa_fala() {
        let nome = |largura, altura, hz| {
            Modo {
                largura,
                altura,
                hz,
            }
            .nome()
        };
        assert_eq!(nome(3840, 2160, 120), "4K, 120 Hz");
        assert_eq!(nome(2560, 1440, 165), "1440p, 165 Hz");
        assert_eq!(nome(3440, 1440, 100), "3440 × 1440, 100 Hz");
        assert_eq!(Modo::de_texto("0x0@0"), None);
        assert_eq!(Modo::de_texto("1920x1080"), None);
    }

    #[test]
    fn so_uma_imagem_por_monitor_tem_resolucao() {
        let mut cenas = padrao();
        let modo = Some(Modo {
            largura: 1920,
            altura: 1080,
            hz: 60,
        });
        for imagem in Imagem::TODAS {
            cenas.mudar(3, |c| {
                c.imagem = imagem;
                c.modo = modo;
            });
            let ficou = cenas.cena(3).expect("o sofá").modo.is_some();
            assert_eq!(ficou, imagem.tem_resolucao(), "{imagem:?}");
        }
    }
}
