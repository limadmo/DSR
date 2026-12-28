# Histórico do quadro no Linear

O DSR foi acompanhado num quadro do Linear até 28/12/2026. Desde então o acompanhamento é pelas issues deste repositório. Este documento guarda o que os cartões encerrados registravam. É um retrato daquele dia: não se atualiza, e o que vale hoje é o código e as issues. Os números "DIE-n" são os dos cartões.

Cartões encerrados: 55. Cartões que seguiam abertos e viraram issue: 7.

## Linha do tempo até 26/12/2026

| Data | O que aconteceu |
| -- | -- |
| 08/12 | Decisão por Rust e pela arquitetura: núcleo comum do protocolo e o que é de cada sistema à parte |
| 09/12 | Núcleo e sonda conferidos num DualSense real; háptica pelo Bluetooth funciona |
| 10/12 | Primeira entrega no main: aplicativo com 3D, luz, gatilhos, touchpad como mouse, som e microfone pelo Bluetooth |
| 11/12 | Controle virtual para os jogos (Xbox 360 e DualSense de cabo); README de divulgação |
| 12/12 | Revisão geral do projeto e comparação com o DSZ |
| 20/12 | Nome novo, camada por sistema, serviço e janela em dois processos |
| 21/12 | Redesenho com navegação inteira pelo controle; ajustes em config.ini; inglês e português; testado no Mac e no PC |
| 22/12 | Licença MIT e repositório público |
| 25/12 | Regra de não assinar com ferramenta de IA |
| 26/12 | DSZ saiu do PC e ficou só o DSR, abrindo com o Windows; quadro conferido cartão por cartão |

## Decisões registradas até 26/12/2026

* O controle que os jogos veem pelo Bluetooth é virtual, criado com dois drivers de terceiros já assinados. Não há driver nosso (10/12).
* Sem máquina virtual de teste: pesa demais para um PC de jogo (10/12).
* O teclado na tela saiu de vez do projeto (21/12).
* O Windows é onde se valida; o Mac é um bônus (21/12).
* Ficar com o DSR e não com o DSZ (26/12).
* Desenvolvimento e testes são locais: o projeto não usa o CI do GitHub.
* O Linux continua no plano, sem previsão: falta o teste com o controle de verdade, no DIE-89 (26/12).
* O instalador é a última parte do projeto (26/12).
* O receptor USB para o botão PS acordar o PC não vai ser comprado: DIE-117 cancelado (26/12).
* O aviso de surto na porta USB não vai ser investigado: DIE-96 cancelado. Os testes pelo cabo continuam suspensos (26/12).

## Preparo para conferir um cartão ou uma issue

Cada cartão ou issue traz os passos dele e conta com este preparo:

1. Clone limadmo/DSR no main. Precisa do Rust estável e do `cmake`. No Linux, instale também `libudev-dev`, `libxdo-dev` e `libasound2-dev`.
2. Compile com `cargo build -p ds-app`. O programa fica em `target/debug/dsr`.
3. Para ver uma tela sem ter o controle: `dsr --demonstracao --janela --idioma=pt --pagina=Luz`, trocando o nome da tela. Um controle imaginário mexe em tudo sozinho. Em máquina sem monitor, rode por dentro do `xvfb-run`.
4. Para os testes: `cargo test --workspace`. Em 26/12/2026 passaram os 389, num Linux. A sonda (`ds-sonda`) sozinha não compila no Linux; lá, use sempre `--workspace`.
5. Para ler uma issue ou um PR: `gh api repos/limadmo/DSR/issues/10`, trocando o número. Os comentários ficam no mesmo endereço, com `/comments` no fim.
6. O que pede o controle de verdade, o PC do dono ou o ouvido dele só vale conferido lá. Se você não tem isso, escreva "não conferido" em vez de aprovar.
7. Escreva o resultado na issue, com a data.

## Cartões que seguiam abertos

O andamento deles continua na issue indicada.

| Cartão | Issue | Assunto |
| -- | -- | -- |
| DIE-85 | 3 | Instalador para outras pessoas usarem o DSR |
| DIE-89 | 7 | Linux: testar o DSR com o controle de verdade |
| DIE-109 | 28 | Antes de distribuir: avisos de terceiros e consulta das marcas |
| DIE-111 | 30 | Som, háptica e microfone dos jogos no controle, pelo Bluetooth |
| DIE-196 | 80 | Menu rápido por cima do jogo e botão PS para chamar o DSR |
| DIE-231 | 81 | Controle real pelo Bluetooth: a tela Testar responde, mas os jogos comuns não recebem nada, e o DSR não avisa |
| DIE-232 | 33 | Controle virtual: saída de som, versão do driver e testes que faltaram depois do primeiro jogo |

## Cartões encerrados

### DIE-81: Decisão: fazer o DSR em Rust, para o DualSense

concluído em 26/12/2026; PR: nenhum citado; issue: 1.

Fazer em Rust, o mais puro possível, um programa que use os recursos do DualSense: luz, vibração, gatilhos adaptáveis e sensores.

### DIE-82: Pesquisa: vale escrever um driver de kernel próprio em Rust?

concluído em 26/12/2026; PR: 34; issue: 2.

* A pesquisa foi feita e respondeu à pergunta.
* Em 10/12/2026 o dono escolheu o cabo virtual, com drivers de terceiros já assinados. O driver próprio deixou de ser necessário.
* O controle de Xbox virtual, que também estava em estudo aqui, saiu pelo mesmo caminho em 11/12/2026 (PR #34).
Só volta se um dia ele decidir escrever driver próprio, por exemplo para vender.

### DIE-83: Temas GTA 6 e Nintendo

concluído em 28/12/2026; PR: 79; issue: 27.

Dois temas na tela Aparência, repensados e refeitos (o dono, 26/12/2026):
* **GTA 6:** foco na paleta de cores do jogo, e o controle desenhado na tela parecido com o DualSense oficial da edição GTA 6.
* **Nintendo:** foco no vermelho Nintendo.
Ajustes que ele pediu no mesmo dia, depois de ver a primeira versão:
* **Nintendo:** o tom de vermelho da foto dele do controle do Switch. O anterior estava forte demais e difícil de ler.
(…)

### DIE-84: Modelo 3D: o gatilho furava com o curso alto

concluído em 26/12/2026; PR: 39, 57; issue: 36.

* Buracos corrigidos em 11/12/2026, com teste automático (PR #39). O dono confirmou que o defeito era esse.
* Em 21/12/2026 a pintura e o corte do modelo inclinado também foram acertados (PR #57).
Ficou como estava o encaixe da lâmina com o ombro do controle, um detalhe de aparência que o dono não apontou.

### DIE-86: Montar o ambiente de desenvolvimento no Windows

concluído em 26/12/2026; PR: nenhum citado; issue: 4.

* Rust, LLVM, ferramentas do Visual Studio e depurador do Windows instalados em 08/12/2026.
* A máquina virtual saiu do plano em 10/12/2026, por decisão do dono: "fica muito pesado para um pc gamer".

### DIE-87: Decisão: um núcleo comum e uma camada para cada sistema

concluído em 26/12/2026; PR: 32, 52; issue: 5.

O programa tem de funcionar no Windows, no Linux e no macOS.

### DIE-88: Núcleo: protocolo do DualSense em Rust

concluído em 26/12/2026; PR: 32; issue: 6.

* Lê botões, analógicos, gatilhos, touchpad, bateria e sensores, com calibração.
* Comanda luz, LEDs, vibração, gatilhos adaptáveis, som e microfone.
* Conferido no controle real em 08 e 09/12/2026 (DIE-91).
A única pendência da issue era a licença, resolvida com a MIT em 22/12/2026 (PR #69).

### DIE-90: macOS: o DSR funcionando com o DualSense no Mac

concluído em 26/12/2026; PR: 55; issue: 8, 54.

* O aplicativo compila e roda no MacBook, com 362 testes passando e o ícone na barra de menus.
* O controle é aberto sem ser tomado dos jogos.
* O dono testou com o DualSense em 21/12/2026.

### DIE-91: Sonda: núcleo conferido num DualSense de verdade

concluído em 26/12/2026; PR: 32; issue: 9.

Testado com o DualSense do dono em 08 e 09/12/2026, pelo Bluetooth e pelo cabo. Todos os botões foram apertados um a um, e ele confirmou na mão a luz, os LEDs, a vibração e os gatilhos adaptáveis. Analógicos, touchpad e sensores foram conferidos no curso inteiro.
(…)

### DIE-92: Pesquisa: áudio e háptica do DualSense pelo cabo e pelo Bluetooth

concluído em 26/12/2026; PR: 32; issue: 10.

* Pelo Bluetooth o controle não aparece como aparelho de áudio, mas aceita háptica e som por relatórios próprios.
* Um experimento no controle real provou que a háptica pelo Bluetooth funciona.
* O dono decidiu que ela entra no alcance do projeto.

### DIE-93: Núcleo: háptica pelo Bluetooth

concluído em 26/12/2026; PR: 32; issue: 11.

Os tipos do quadro, a montagem do relatório e o controle de sequência e ritmo, conferidos no controle real. Entrou no main em 10/12/2026, pelo PR #32.

### DIE-94: Háptica pelo Bluetooth em uso real

concluído em 26/12/2026; PR: 32; issue: 12.

Rodada 2 de testes feita com o dono, um teste por vez. Em todos os envios o computador manteve perto de 94 relatórios por segundo, sem falha de escrita.

### DIE-95: Áudio pelo cabo: mudo do microfone, alto-falante e háptica pelos canais de som

concluído em 26/12/2026; PR: 32; issue: 13.

Rodada 4 de testes feita. Com o cabo, o Windows mostra o controle com quatro canais de saída e um microfone. Durante a rodada apareceu o aviso de surto de tensão na porta USB, que virou cartão próprio (DIE-96).

### DIE-96: Aviso de surto de tensão na porta USB com o DualSense no cabo

cancelado; PR: nenhum citado; issue: 14.

Em 26/12/2026 o dono autorizou cancelar este cartão. A investigação não vai ser feita: o aviso não voltou a ser registrado desde 09/12/2026, e o controle é usado pelo Bluetooth.

### DIE-97: Pesquisa: Bluetooth como se fosse cabo, para os jogos

concluído em 26/12/2026; PR: 34; issue: 15.

Em 10/12/2026 o dono escolheu o cabo virtual: o DSR cria um DualSense de cabo dentro do próprio computador, com dois drivers de terceiros já assinados (usbip-win2 e HidHide), e faz a ponte para o controle real. Não há driver nosso.
A construção está no PR #34, e o que falta está em DIE-113.

### DIE-98: Touchpad do controle como mouse

concluído em 26/12/2026; PR: 32; issue: 16.

O touchpad move o ponteiro, clica e rola, com sensibilidade e aceleração ajustáveis e sem driver. Entrou no main pelo PR #32.

### DIE-99: Aplicativo: primeira versão, com o controle em 3D e temas

concluído em 26/12/2026; PR: 32; issue: 17.

* Janela com abas de controle, luz, gatilhos, touchpad, sensores, áudio, temas e configurações.
* Modelo do controle em 3D, que mostra na hora o que é apertado.
* Primeiro uso com o controle de verdade em 10/12/2026.
* Entrou no main pelo PR #32, a primeira entrega do projeto.

### DIE-100: Botão PS como o botão central do Xbox

concluído em 26/12/2026; PR: 34; issue: 18.

Com a opção "Controle Xbox" ligada na tela Jogos, o botão PS chega ao Windows como o botão central do Xbox. Não existe mais chave separada: a escolha do controle já faz isso. No main desde 11/12/2026.
Falta ver funcionando num jogo. Esse teste é do controle virtual inteiro e está em DIE-113.

### DIE-101: Iniciar na bandeja do sistema e voltar para ela ao fechar

concluído em 26/12/2026; PR: 32; issue: 19.

O comportamento pedido e a chave "Manter na bandeja ao fechar", ligada por padrão. Com ela desligada, fechar encerra o aplicativo. Entrou no main pelo PR #32.

### DIE-102: Elementos sobrepostos ao diminuir a janela

concluído em 26/12/2026; PR: 32; issue: 20.

Barra de rolagem fina, que só aparece ao rolar, e cartões de Luz e Touchpad que respeitam a largura. Entrou no main pelo PR #32.

### DIE-103: 3D: o botão PS ganha a cara do botão Xbox com a chave ligada

concluído em 26/12/2026; PR: 32; issue: 21.

Um anel com um X, aceso em verde, em 10/12/2026.

### DIE-104: Aba Controle mais limpa e aba Sensores completa

concluído em 26/12/2026; PR: 32; issue: 22.

As chaves foram para as abas delas, e a aba Sensores passou a mostrar giroscópio, acelerômetro e a inclinação em 3D. O dono conferiu na mão que o desenho acompanha o controle no sentido certo.

### DIE-105: Luz: botão para restaurar as cores originais

concluído em 26/12/2026; PR: 32, 59; issue: 23.

O botão "Restaurar o padrão" na aba Luz, que volta cor, efeito, brilho, velocidade e LEDs. Fica apagado quando já está tudo no padrão. Entrou no main pelo PR #32.

### DIE-106: Tela inicial: 3D maior e resumo clicável

concluído em 26/12/2026; PR: 32; issue: 24.

O 3D cresceu e ganhou embaixo uma faixa de quatro cartões, um por assunto, que levam à aba no clique. Saiu o nome da última tecla, porque o próprio desenho já mostra o botão apertado. Entrou no main pelo PR #32.

### DIE-107: Vibração de teste: esquerdo e direito com a mesma força percebida

concluído em 26/12/2026; PR: 32; issue: 25.

O teste passou a mandar forças diferentes, 80 à esquerda e 255 à direita. O dono conferiu na mão que ficou parecido. Entrou no main pelo PR #32.

### DIE-108: Guardar os ajustes entre aberturas e reaplicar ao conectar

concluído em 26/12/2026; PR: 32; issue: 26.

Tema, luz, LEDs, gatilhos, áudio e touchpad ficam guardados e voltam para o controle quando ele conecta. O controle não guarda nada sozinho. Entrou no main pelo PR #32.

### DIE-110: Alto-falante do controle pelo Bluetooth: tom de teste

concluído em 26/12/2026; PR: 32; issue: 29.

Um tom e um som ambiente tocaram no controle real pelo Bluetooth, com compressão Opus. Entrou no main pelo PR #32.

### DIE-112: Microfone do controle pelo Bluetooth e medidor de voz

concluído em 26/12/2026; PR: 32; issue: 31.

A captação funcionou no controle real, e o aplicativo ganhou um medidor de voz na tela Som, desligado por padrão.

### DIE-113: Controle virtual: provar num jogo de verdade no PC e corrigir as falhas conhecidas

concluído em 27/12/2026; PR: 34, 59; issue: 33.

É o objetivo do projeto, nas palavras do dono em 12/12/2026: "so quero meu controle de ps5 funcionando igual nativo no windows".

### DIE-114: Tema claro: o fim do texto some nas barras do L2 e do R2 no meio do curso

concluído em 26/12/2026; PR: 75; issue: 35.

No tema claro, com o gatilho entre a metade e uns 70% do curso, o fim do texto "L2 62%" ficava branco sobre cinza-claro e quase não se lia. A cor do texto trocava inteira na metade do curso, mesmo com parte dele ainda fora do azul.

### DIE-115: README como página de divulgação, com imagens do aplicativo

concluído em 26/12/2026; PR: 39; issue: 37.

Texto para quem vai usar e oito imagens das telas principais, no main pelo PR #39.

### DIE-116: Tela Sobre prometia para "Em breve" um recurso que já existia

concluído em 26/12/2026; PR: 57; issue: 38.

Corrigido no redesenho de 21/12/2026. O controle virtual aparece em "Experimental", e "Em breve" lista só o que de fato não existe: som, háptica e microfone nos jogos (DIE-111), menu por cima do jogo, perfis e botão PS para chamar o DSR (DIE-196).

### DIE-117: Decidir: comprar o receptor USB para o botão PS acordar o PC?

cancelado; PR: nenhum citado; issue: 40.

Em 26/12/2026 o dono decidiu não comprar o receptor. Sem ele, o botão PS não acorda o Windows neste PC, e o assunto acaba aqui.

### DIE-118: DSR abrindo sozinho com o Windows no PC do dono

concluído em 26/12/2026; PR: nenhum citado; issue: 41.

Em 11/12/2026 ele foi instalado na pasta de programas do usuário, ainda com o nome antigo, e abriu sozinho na bandeja depois de reiniciar o PC.

### DIE-119: Pesquisa: os drivers de terceiros são mantidos, e daria para mantermos nós?

concluído em 26/12/2026; PR: nenhum citado; issue: 42.

* Os dois têm licença permissiva e código ativo.
* O usbip-win2 ainda tem telas azuis relatadas na versão publicada.
* O HidHide não publica versão assinada desde maio de 2024.
* O plano segue sendo usar só o que já vem assinado.

### DIE-120: Revisão geral: repensar o projeto e auditar as pesquisas

concluído em 26/12/2026; PR: nenhum citado; issue: 43.

* O desenho está certo e não precisa de driver nosso.
* O erro foi de ordem: pesquisou-se produto antes de provar o principal, o controle funcionando num jogo no Windows.
Essa prova continua sendo o próximo passo, em DIE-113.

### DIE-121: Pesquisa: o que o DSZ tem que o nosso não tem, e o contrário

concluído em 26/12/2026; PR: 59; issue: 44.

Comparação por área, com 18 pontos que faltariam ou quebrariam no nosso primeiro teste no Windows. Os que mais pesam e seguem no código estão em DIE-113, e o som do jogo está em DIE-111. O limite de tempo ao ligar e desligar o controle virtual já foi corrigido (PR #59).

### DIE-122: Experimento com o DSZ no PC: encerrado, ficou o DSR

concluído em 26/12/2026; PR: 65; issue: 45.

* O DSZ e os dois drivers de terceiros foram instalados em 12/12/2026, e o controle virtual dele entrou no ar.
* Em 26/12/2026 o dono encerrou o experimento: "desinstale o dsz e vamos ficar com o dsr". O DSZ saiu do PC no mesmo dia.
* O usbip-win2 e o HidHide ficaram instalados, porque o DSR usa os dois.

### DIE-123: Decisão: o projeto passa a se chamar DSR

concluído em 26/12/2026; PR: 49; issue: 46.

Depois de uma lista de candidatos conferidos contra programas, jogos e marcas existentes, o dono escolheu DSR.

### DIE-124: Desempenho: o aplicativo parado gastava processador à toa

concluído em 26/12/2026; PR: 52, 53; issue: 47.

Na bandeja, o DSR passou a gastar 0,005% do processador e 14 MB de memória. O serviço ficou separado da janela, então nada de vídeo fica carregado com ela fechada.
O pico de 1,4% nunca foi reproduzido, e a medição final não teve o controle ligado. Se ele voltar a ver consumo, abre-se um cartão novo.

### DIE-125: Trocar o nome para DSR no programa, nos ajustes e nos documentos

concluído em 26/12/2026; PR: 49, 58; issue: 48.

* Executável, pasta de ajustes, bandeja, janela, controle virtual e documentos com o nome DSR, sem perder os ajustes que já existiam. No main pelo PR #49.
* Em 21/12/2026 o quadro do GitHub também mudou de nome, pelo PR #58.

### DIE-126: Um código só para Windows, Linux e macOS, com uma camada por sistema

concluído em 26/12/2026; PR: 52; issue: 7, 50.

O que cada sistema faz do seu jeito saiu do meio do código comum e foi para uma camada própria: começo com o sistema, som do computador, controle virtual e vídeo. No main pelo PR #52.

### DIE-127: Serviço sempre ligado e janela à parte

concluído em 26/12/2026; PR: 53; issue: 51.

Dois processos: um serviço leve, que cuida do controle e da bandeja, e a janela, que só existe quando está aberta. No main pelo PR #53.

### DIE-129: Redesenho: o DSR inteiro usado só com o DualSense

concluído em 26/12/2026; PR: 57, 59; issue: 56.

* Barra de telas à esquerda, no desenho que o dono escolheu, e navegação inteira pelo controle.
* Menu rápido no □, tela única para testar teclas, vibração e movimento, temas e o comando de encerrar.
* O teclado na tela chegou a ser feito e saiu de vez no mesmo dia, por decisão dele.
* O dono testou no Mac e no PC, com o DualSense pelo Bluetooth, em 21/12/2026: "Tá tudo funcionando".
O que ficou de fora virou o cartão "Menu rápido por cima do jogo e botão PS para chamar o DSR".

### DIE-130: Windows: o ícone da bandeja não respondia ao clique

concluído em 26/12/2026; PR: 59; issue: 60.

O ícone aparecia na bandeja, mas o clique não abria a janela e o botão direito não mostrava o menu.

### DIE-131: Windows: o comando de sair não encerrava o serviço

concluído em 26/12/2026; PR: 59; issue: 61.

Com o controle virtual ligado, o passo de desligar esse controle podia travar e segurar a saída. Agora esse passo tem limite de tempo, e o serviço sempre encerra. O motivo de o usbip-win2 travar não foi descoberto.

### DIE-132: Ajustes em config.ini e interface em inglês e português

concluído em 26/12/2026; PR: 63; issue: 62.

* Os ajustes passaram para o config.ini, lendo o arquivo antigo no primeiro uso para ninguém perder nada.
* A interface fica em português quando o sistema está em português e, nos outros casos, em inglês. Também dá para escolher o idioma na tela Sistema.
* No main pelo PR #63.

### DIE-133: Regras do repositório: drivers de terceiros na máquina principal

concluído em 26/12/2026; PR: 65; issue: 64.

As regras de trabalho do projeto passaram a dizer que os dois drivers de terceiros podem ser instalados na máquina principal para o experimento com o DSZ. O texto estava só na cópia do PC desde 12/12/2026. No main pelo PR #65.

### DIE-134: README atualizado: testado em controle real

concluído em 26/12/2026; PR: 67; issue: 66.

O README e a descrição do repositório passaram a dizer que o programa foi testado com um DualSense real, que ainda não há instalador e o que não foi conferido no Linux e no macOS. No main pelo PR #67.

### DIE-135: Licença MIT no repositório

concluído em 26/12/2026; PR: 69; issue: 68.

O repositório é público e não tinha licença, então ninguém podia reaproveitar o código. O dono escolheu a MIT. No main pelo PR #69.

### DIE-136: Regras do repositório: passou a constar como público

concluído em 26/12/2026; PR: 71; issue: 70.

O arquivo de regras ainda dizia que o repositório era privado. Foi corrigido, e saíram dele as regras que só interessam ao dono. No main pelo PR #71.

### DIE-137: Regras do repositório: sem assinatura de ferramenta de IA

concluído em 26/12/2026; PR: 73; issue: 72.

Ferramenta de IA não é coautora. Commits, PRs e issues não levam assinatura dela. O histórico antigo não foi reescrito. No main pelo PR #73.

### DIE-227: Trocar de monitor pelo DSR: projeto da interface

concluído em 26/12/2026; PR: nenhum citado; issue: nenhuma citada.

Do dono, em 26/12/2026:
* "veja o git controller display... esse projeto nasceu para alternar os monitores. como colocar essa funcionalidade aqui? proponha"
* Depois de ler a primeira proposta: "mas nao queria aquela funcionalidade de forma tosca como foi feita ali. isso eh importante no linux e no windows.... mas agora vamos cuidar so do windows... proponha a tela. primeiro do me aprensente o projeto da interface"

### DIE-229: Telas e som: trocar imagem, som e HDR pelo controle (Windows)

concluído em 27/12/2026; PR: 76; issue: nenhuma citada.

Programar no DSR, para Windows, o desenho **Cenas**, aprovado pelo dono em 26/12/2026 no DIE-227. As decisões dele estão lá e valem aqui.
No mesmo dia ele ampliou o pedido:
* **Som:** "a parte de switch de audio pode listar o do windows e como configurar ali fica salvo. cada perfil salva um padrao".
(…)

### DIE-230: Desligar e religar o DualSense: o DSR se conectava ao próprio controle virtual

concluído em 26/12/2026; PR: 74; issue: nenhuma citada.

No main em 26/12/2026, pelo PR #74 (commit d73c1d6).
* Ligar e desligar: confirmado pelo dono no PC ("o fix de antes funcionou").
* Formatação, clippy, testes e compilação do núcleo: passaram no PC. O DSR não usa CI no GitHub.
* No Windows, com só o virtual visível, a procura não devolveu nenhum controle.
**Não confirmado:** com um jogo aberto, volta da suspensão, modos "Controle de Xbox" e "Controle real", e compilação no Linux e no macOS.
