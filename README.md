# PS5-REVENGE

Programa para usar os recursos do controle de PS5 (DualSense) no PC: luz, vibração, gatilhos adaptáveis, sensores, touchpad, háptica, alto-falante e microfone. Feito em Rust, para Windows, Linux e macOS, e pensado para ser distribuído a outras pessoas.

> **Estado:** em desenvolvimento. Só o Windows foi testado, com um DualSense pelo Bluetooth. Linux e macOS ainda não têm casca própria (issues #7 e #8). Os testes pelo cabo USB estão suspensos neste projeto (#14).

## O que já funciona

Tudo abaixo foi conferido num DualSense real, no Windows, salvo onde a lista diz outra coisa.

**Aplicativo (`ps5-revenge`)**

- Controle em 3D que acompanha os botões, os gatilhos, os direcionais e a inclinação.
- **Luz:** cor, efeito (fixa, respirar, arco-íris ou cor da bateria), velocidade, brilho e LEDs de jogador.
- **Gatilhos:** resistência, arma ou vibração em L2 e R2, com os ajustes de cada efeito.
- **Touchpad como mouse:** mover, clicar, rolar com dois dedos, com sensibilidade e aceleração.
- **Sensores:** giroscópio, acelerômetro e inclinação, com gráfico e calibração.
- **Vibração de teste** no lado esquerdo, no direito ou nos dois.
- **Áudio pelo Bluetooth:**
  - *Microfone ligado:* o botão de mudo do controle, a chave na tela e a luz laranja andam juntos.
  - *Medidor de voz:* barra com o nível da voz captada pelo microfone do controle.
  - *Som do PC no controle:* o alto-falante do controle toca o que sai na saída de som padrão do Windows.
- **Áudio pelo cabo:** mudo do microfone, saída (fone, alto-falante, os dois) e volumes.
- Bateria, versão do firmware e tipo de conexão.
- Temas: seguir o sistema, claro, escuro, estilo PS5 e estilo Xbox.
- Fica na bandeja do sistema, pode abrir com o Windows e guarda os ajustes entre aberturas.
- Modo demonstração, com um controle imaginário, para ver a interface sem o aparelho.

**Ainda não**

- Os jogos não veem o controle pelo Bluetooth como um DualSense de cabo, e a vibração dos jogos não chega a ele (#15, #2).
- A voz do microfone não aparece no Windows como microfone: Discord e jogos não a usam. Para isso é preciso um dispositivo de som virtual, que é driver.
- O controle não aparece como saída de som no Windows: é o aplicativo que copia o som para ele, com um pequeno atraso.
- O botão PS não age como o botão Xbox (#18).

## Cuidados conhecidos

- **Steam aberta + microfone pelo Bluetooth:** ligar o medidor de voz com a Steam aberta derrubou o controle nos testes. Feche a Steam antes de ligar. A aba Áudio avisa quando a Steam está aberta.
- **Game Bar do Windows (Win+G):** com ela aberta, o touchpad e os botões não chegam a ela. É um limite do Windows.

## Como compilar

Precisa de:

- Rust estável (o projeto usa a edição 2024).
- No Windows, as Ferramentas de Build do Visual Studio 2022.
- `cmake` no PATH: o aplicativo e a sonda compilam o libopus (em C) junto. O `cmake` que vem com as Ferramentas de Build do Visual Studio serve:
  `C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin`

Depois:

```
cargo build --release
```

Os programas ficam em `target/release/`.

## Como usar

### Aplicativo

```
ps5-revenge
```

Por padrão ele abre na bandeja do sistema. Opções:

| Opção | O que faz |
|---|---|
| `--janela` | Abre com a janela à vista. |
| `--pagina=<nome>` | Abre numa aba: `Controle`, `Luz`, `Gatilhos`, `Touchpad`, `Sensores`, `Áudio`, `Temas`, `Configurações`, `Sobre`. |
| `--tema=<nome>` | Usa um tema nesta abertura, pelo nome da aba Temas (por exemplo, `--tema=Escuro`). |
| `--demonstracao` | Usa um controle imaginário; nada do sistema é tocado. |
| `--sair` | Fecha a cópia que já está aberta. |

Os ajustes ficam em `ajustes.txt`, na pasta de configuração do usuário (`%APPDATA%\PS5-REVENGE` no Windows).

### Sonda (só para desenvolvimento)

`ds-sonda` fala direto com o controle e mostra os bytes. Serve para conferir o núcleo contra o aparelho real e para experimentos.

```
ds-sonda listar
ds-sonda ler 5
ds-sonda luz 255 0 80
ds-sonda tocar alto-falante 2000 440
ds-sonda escutar 8000
ds-sonda ajuda
```

## Organização

| Crate | O que é |
|---|---|
| `crates/nucleo` (`ds-nucleo`) | O protocolo do DualSense, em `no_std`: lê os relatórios que o controle manda e monta os que ele recebe. Não fala com o aparelho nem com o sistema, e é testado sem controle. |
| `crates/hid` (`ds-hid`) | Acha, abre e conversa com o controle pelo HID do sistema, em modo usuário. |
| `crates/app` (`ds-app`) | O aplicativo de ajustes (`ps5-revenge`), feito com `egui`. |
| `crates/sonda` (`ds-sonda`) | Programa de teste que confere o núcleo contra um controle real. |

As decisões de arquitetura estão em `CLAUDE.md` e nas issues do repositório.

## Verificação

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

## Licença

Ainda não definida (#28). PlayStation, PS5 e DualSense são marcas da Sony Interactive Entertainment; este projeto não tem ligação com a Sony.
