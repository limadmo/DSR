# DSR

**Tudo o que o controle do PS5 sabe fazer, no seu PC.**

<p align="center">
  <img src="docs/imagens/controle.png" alt="Tela Início do DSR: o DualSense desenhado, com o resumo da luz, dos gatilhos, do mouse e da bateria" width="900">
</p>

O DualSense tem luz, gatilhos que resistem ao dedo, touchpad, giroscópio, alto-falante e microfone. No PC, quase nada disso aparece. O DSR é um aplicativo que liga esses recursos e deixa você ajustar cada um, com o controle na tela em 3D mexendo junto com o que você aperta.

Feito em Rust, para Windows, Linux e macOS.

> **Estado:** testado com um DualSense de verdade. Ainda não há instalador: por enquanto é preciso compilar.

## O que ele faz

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/imagens/luz.png" alt="Tela Luz"><br>
      <b>Luz</b><br>
      Cor, brilho e efeito da barra de luz: fixa, respirar, arco-íris ou a cor da bateria. Os LEDs de jogador também.
    </td>
    <td width="50%" valign="top">
      <img src="docs/imagens/gatilhos.png" alt="Tela Gatilhos"><br>
      <b>Gatilhos adaptáveis</b><br>
      Resistência, arma ou vibração no L2 e no R2, cada um com os seus ajustes. Você sente no dedo na hora.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/imagens/touchpad.png" alt="Tela Touchpad"><br>
      <b>Touchpad como mouse</b><br>
      Mover, clicar e rolar com dois dedos, com sensibilidade e aceleração. Vale para o sistema todo.
    </td>
    <td width="50%" valign="top">
      <img src="docs/imagens/testar.png" alt="Tela Testar"><br>
      <b>Testar</b><br>
      As teclas, a vibração, o giroscópio, o acelerômetro e a inclinação ao vivo, com gráfico e calibração, numa tela só.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/imagens/audio.png" alt="Tela Som"><br>
      <b>Som pelo Bluetooth</b><br>
      O alto-falante do controle toca o som do PC. O botão de mudo, a chave na tela e a luz laranja andam juntos, e um medidor mostra a sua voz no microfone.
    </td>
    <td width="50%" valign="top">
      <img src="docs/imagens/jogos.png" alt="Tela Jogos, com a escolha do controle que os jogos veem"><br>
      <b>Controle para os jogos (experimental)</b><br>
      Os jogos passam a ver um controle Xbox ou um DualSense de cabo, mesmo com o seu ligado pelo Bluetooth. Veja o estado mais abaixo.
    </td>
  </tr>
</table>

E mais:

- **O controle em 3D** acompanha os botões, os gatilhos, os direcionais, os analógicos e a inclinação.
- **Vibração de teste** no lado esquerdo, no direito ou nos dois.
- **Bateria**, versão do firmware e tipo de conexão sempre à vista.
- **Telas e som, no Windows:** cenas que levam a imagem, o HDR e a saída de som do PC para a TV ou de volta para a mesa, pelo controle e até dentro do jogo. Veja mais abaixo.
- **Pelo cabo:** mudo do microfone, saída de som (fone, alto-falante ou os dois) e volumes.
- **Fica na bandeja do sistema**, pode abrir junto com o sistema e guarda os seus ajustes.

### Oito temas

Seguir o sistema, claro, escuro, estilo PS5, estilo Xbox, estilo GTA 6, estilo GTA 6 claro e estilo Nintendo. Nos três últimos, o controle desenhado na tela muda junto. As cores e os desenhos são próprios, sem logotipo nem arte dos jogos.

<p align="center">
  <img src="docs/imagens/temas.png" alt="O aplicativo nos temas escuro, claro e estilo Xbox">
</p>

## Veja sem ter o controle

O modo demonstração abre o aplicativo com um controle imaginário, que aperta as teclas sozinho. Nada do sistema é tocado. Todas as imagens desta página foram tiradas assim.

```
dsr --demonstracao --janela
```

## Controle para os jogos

Muitos jogos de PC só entendem controle de Xbox, e os que entendem o DualSense costumam pedir o cabo. Na tela Jogos você escolhe o que os jogos veem:

- **Controle Xbox:** um Xbox 360 com fio, virtual.
- **DualSense de cabo:** um DualSense virtual, com a placa de som dele.

O aplicativo faz a ponte com o controle real pelo Bluetooth e devolve a ele a vibração que o jogo pede. Enquanto o virtual está ligado, o controle real fica escondido dos jogos, para não aparecer em dobro.

**O que já foi conferido:** os dois controles virtuais foram reconhecidos por um Linux, pelo protocolo USB/IP. No DualSense virtual passaram os botões, os comandos de volta, o som, o microfone e o volume.

**O que falta:** o teste no Windows, com jogos de verdade (#33). Por isso o recurso está marcado como experimental.

**Do que ele precisa no Windows:** o [usbip-win2](https://github.com/vadimgrn/usbip-win2) e o [HidHide](https://github.com/nefarius/HidHide), dois drivers de outros projetos, já assinados. Atenção: o usbip-win2 já causou tela azul em algumas máquinas. Instale por sua conta e risco.

## Telas e som: da mesa para a TV pelo controle

Só no Windows. Uma **cena** guarda onde a imagem aparece (só na mesa, só na TV, nas duas lado a lado ou igual nas duas), a resolução, o HDR e a saída de som. O aplicativo começa com três, Mesa, Os dois e Sofá, e você cria, renomeia e apaga as que quiser.

- **Pela tela Telas e som ou pelo Menu rápido:** ✕ na cena.
- **De qualquer lugar, até dentro do jogo:** segure L1 + R1 e um lado do direcional por 2 segundos. Soltar antes cancela. Esquerda volta sempre para a mesa. Com mais de uma cena no mesmo lado, cada toque passa para a próxima.
- **Se a TV não mostrar nada:** ao ir só para a TV, o aplicativo pergunta se você está vendo a imagem. O foco começa em "Voltar agora": ✕ ou ○ voltam na hora. Para ficar, vá para a esquerda no direcional e aperte ✕. Sem resposta em 15 segundos, tudo volta como estava. No teclado, valem as setas, Enter e Esc. Os LEDs do controle contam o tempo, para quem não está vendo.
- **Se o aplicativo fechar no meio:** outro processo dele devolve a imagem.

A TV e o monitor precisam estar ligados ao computador ao mesmo tempo.

**O que falta:** o teste com uma TV de verdade.

**O que convém saber:**

- Os botões do gesto e o ✕ ou ○ da resposta também chegam ao jogo que estiver aberto.
- Um jogo em tela cheia exclusiva cobre os avisos na tela. A troca funciona do mesmo jeito, e o controle avisa pela vibração e pelos LEDs.
- O Windows não tem função oficial para trocar a saída de som padrão. O aplicativo usa a mesma função interna do painel de som. Se uma atualização a mudar, a imagem troca e o som fica onde está.

## O que ainda não funciona

- O controle para os jogos ainda não foi testado no Windows (#33).
- A voz do microfone não aparece no Windows como microfone: o Discord e os jogos não a usam.
- O controle não aparece como saída de som no Windows: é o aplicativo que copia o som para ele, com um pequeno atraso.
- O botão PS não age como o botão Xbox (#18).
- Os testes pelo cabo USB estão suspensos neste projeto (#14).
- No Linux e no macOS falta o teste com o controle, e ainda não há o som do PC no controle, o medidor de voz, o controle para os jogos nem a tela Telas e som (#7 e #8).

## Cuidados conhecidos

- **Steam aberta + microfone pelo Bluetooth:** ligar o medidor de voz com a Steam aberta derrubou o controle nos testes. Feche a Steam antes de ligar. A tela Som avisa quando a Steam está aberta.
- **Game Bar do Windows (Win+G):** com ela aberta, o touchpad e os botões não chegam a ela. É um limite do Windows.

## Como instalar

Ainda não há instalador: por enquanto é preciso compilar. Você precisa de:

- Rust estável (o projeto usa a edição 2024).
- No Windows, as Ferramentas de Build do Visual Studio 2022.
- `cmake` no PATH: o aplicativo compila o libopus (em C) junto. O `cmake` que vem com as Ferramentas de Build do Visual Studio serve:
  `C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin`

Depois, na pasta do projeto:

```
cargo build --release
```

O aplicativo fica em `target/release/dsr` (`dsr.exe` no Windows).

## Como usar

Ligue o DualSense ao PC pelo Bluetooth e abra o aplicativo:

```
dsr --janela
```

Sem opção nenhuma, ele abre direto na bandeja do sistema. Opções:

| Opção | O que faz |
|---|---|
| `--janela` | Abre com a janela à vista. |
| `--pagina=<nome>` | Abre numa tela, pelo nome que aparece na barra, em qualquer um dos idiomas: `Início`, `Luz`, `Gatilhos`, `Som`, `Touchpad`, `Testar`, `Jogos`, `Telas e som`, `Aparência`, `Sistema`, `Sobre`. Nome com espaço vai entre aspas: `"--pagina=Telas e som"`. |
| `--tema=<nome>` | Usa um tema nesta abertura, pelo nome que aparece na tela Aparência (por exemplo, `--tema=Escuro` ou `--tema=Dark`). |
| `--idioma=<código>` | Usa um idioma nesta abertura, `en` ou `pt`, por cima da escolha guardada. |
| `--demonstracao` | Usa um controle imaginário; nada do sistema é tocado. |
| `--sair` | Fecha a cópia que já está aberta. |

Os ajustes ficam em `config.ini`, na pasta de configuração do usuário (`%APPDATA%\DSR` no Windows). Quem já tinha o `ajustes.txt` de versões anteriores não perde nada: na primeira vez o aplicativo lê o arquivo antigo, grava o `config.ini`, confere que ele ficou igual e só então apaga o antigo. As cenas da tela Telas e som ficam em `scenes.ini`, na mesma pasta.

A interface sai em inglês ou em português, e a escolha fica na tela Sistema, guardada no `config.ini` (`language`, em `[app]`). Sem escolha, vale o automático: o aplicativo segue o idioma do sistema e, se não tem esse idioma, usa o inglês. Idioma novo no código aparece sozinho na lista.

## Para quem desenvolve

### Organização

| Crate | O que é |
|---|---|
| `crates/nucleo` (`ds-nucleo`) | O protocolo do DualSense, em `no_std`: lê os relatórios que o controle manda e monta os que ele recebe. Não fala com o aparelho nem com o sistema, e é testado sem controle. |
| `crates/hid` (`ds-hid`) | Acha, abre e conversa com o controle pelo HID do sistema, em modo usuário. |
| `crates/usbip` (`ds-usbip`) | O protocolo USB/IP do lado do servidor. Não sabe nada do DualSense. |
| `crates/virtual` (`ds-virtual`) | Os controles USB virtuais servidos por USB/IP: o Xbox 360 com fio e o DualSense de cabo. |
| `crates/monitores` (`ds-monitores`) | Lê e troca os monitores, o HDR e a saída de som do Windows. Não sabe nada de controle nem de cenas. |
| `crates/app` (`ds-app`) | O aplicativo (`dsr`). Roda em dois processos do mesmo executável: o residente, sempre ligado, cuida do controle e mora na bandeja; a janela, feita com `egui`, só existe enquanto está aberta. |
| `crates/sonda` (`ds-sonda`) | Programa de teste que confere o núcleo contra um controle real. |

As decisões de arquitetura estão em `CLAUDE.md` e nas issues do repositório.

### Textos e idiomas

Todo texto que a pessoa lê fica em `crates/app/src/idioma/`: a lista dos textos em `textos.rs` e um arquivo por idioma (`en.rs`, `pt.rs`). O código pede o texto com `t()`, e nenhum texto de tela vai escrito direto na página. Texto que falte num idioma não compila.

Para pôr um idioma novo: um arquivo com os textos, um valor em `Idioma` (com o código, o nome e os textos) e a entrada em `Idioma::TODOS`. A lista da tela Sistema, a detecção pelo sistema e o valor do `config.ini` saem dessa lista.

O `config.ini` é todo em inglês, seja qual for o idioma da tela.

### Sonda

`ds-sonda` fala direto com o controle e mostra os bytes. Serve para conferir o núcleo contra o aparelho real e para experimentos.

```
ds-sonda listar
ds-sonda ler 5
ds-sonda luz 255 0 80
ds-sonda tocar alto-falante 2000 440
ds-sonda escutar 8000
ds-sonda ajuda
```

### Verificação

Cada mudança é verificada à mão, antes do commit:

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p ds-nucleo --target thumbv7em-none-eabihf
```

A última linha prova que o núcleo compila sem a biblioteca padrão.

## Fontes

O formato dos relatórios veio da leitura de projetos abertos (como o driver `hid-playstation` do Linux e o `dualsensectl`) e de testes no controle real. Nenhum código deles foi copiado. Não há documentação pública da Sony.

Os controles virtuais usam bytes de descritores e de respostas do [DSZ](https://github.com/MaximumFreak/dsz), de licença MIT, com a atribuição no código.

## Licença

MIT: o texto está no arquivo [LICENSE](LICENSE). Ela não dá direito de usar o nome DSR como marca de outro produto. A fonte Geist, em `docs/layout`, segue a licença dela, que está ao lado do arquivo.

PlayStation, PS5 e DualSense são marcas da Sony Interactive Entertainment; Xbox é marca da Microsoft; Grand Theft Auto e GTA são marcas da Take-Two Interactive; Nintendo e Nintendo Switch são marcas da Nintendo. Este projeto não tem ligação com nenhuma delas.
