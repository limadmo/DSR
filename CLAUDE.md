# DSR

## O que é

Software para usar os recursos do controle de PS5 (DualSense): luz, vibração, gatilhos adaptáveis, sensores e háptica. Tem de funcionar em Windows, Linux e macOS e é feito para distribuir a outras pessoas.

**Nome (dono, 20/12/2026, #46):** DSR. Antes o projeto se chamava PS5-REVENGE. O repositório no GitHub passou a `limadmo/DSR` em 20/12/2026 (#48). O Project no GitHub passou a se chamar DSR em 21/12/2026. No Mac a pasta local já é `DSR`; onde ela ainda tiver o nome antigo, segue assim até o dono mandar renomear.

O que quem instala ganha (dono, 09/12/2026, registrado na #2):

1. Os jogos do PC usam o DualSense como um controle que já entendem, e a vibração dos jogos chega ao controle.
2. Um painel de ajustes: luz, gatilhos, volume, mudo, bateria e afins.

Ser só uma base (API) para outros programadores ficou de fora, por ora.

## Decisões de arquitetura (dono, 08/12/2026)

Cada decisão está na issue indicada. Não mude nenhuma sem perguntar.

- **Linguagem:** Rust, o mais puro possível (#1).
- **Núcleo comum:** o protocolo do DualSense fica num crate `no_std` único, separado de qualquer código de sistema e testável sem driver (#5).
- **Windows:** driver de kernel com `windows-drivers-rs`, levando o núcleo dentro (#1, #5). O tipo de driver ainda está em aberto na #2.
- **Bluetooth como cabo, no Windows (dono, 10/12/2026, #15):** os jogos veem um DualSense de cabo virtual, criado por USB/IP sobre o usbip-win2 (driver de terceiros, já assinado). O programa em modo usuário faz a ponte para o Bluetooth, e o HidHide esconde o controle real. Nesta parte não há driver nosso. O controle Xbox virtual segue em aberto na #2.
- **Linux e macOS:** programa em modo usuário que fala HID com o controle, usando o mesmo núcleo (#5).
- **Camadas do aplicativo (dono, 20/12/2026):** o código base é um só para Windows, Linux e macOS, e o que é de cada sistema fica na camada daquele sistema (`crates/app/src/sistema/`), não espalhado pelo código comum (#50). O serviço, sempre ligado, é separado da interface, que só existe com a janela aberta (#51): são dois processos do mesmo executável. O residente (`residente.rs`) cuida do controle, dos ajustes e da bandeja, e não carrega nada de vídeo. Ele abre a interface (`interface/`) quando pedem a janela, e os dois conversam pelo canal (`canal.rs`).
- **Telas e som, só no Windows por ora (dono, 26/12/2026, DIE-227 e DIE-229 no Linear):** quantas cenas a pessoa quiser, cada uma com a imagem, a resolução, o HDR e a saída de som dela. Gesto L1 + R1 + direcional por 2 segundos, também nos jogos; resposta em 15 segundos ou a imagem volta, com o foco da pergunta em voltar (dono, 27/12/2026); nada troca sozinho quando o controle liga ou desliga. O que fala com o Windows fica no crate `crates/monitores`, o único com `unsafe`; as regras ficam em `crates/app/src/monitores/`.
- **Distribuição:** para outras pessoas. No Windows exige conta no programa de hardware da Microsoft e certificado EV (#3).
- **Teste do driver:** driver nosso, sempre numa VM, nunca na máquina principal (#2, #4). Os drivers de terceiros (usbip-win2 e HidHide) seguiam a mesma regra até 12/12/2026, quando o dono decidiu instalá-los na máquina principal, pelo DSZ, para o experimento da #45. Vale só para o usbip-win2 0.9.8.1 (nunca a 0.9.7.8, que corrompe memória) e o HidHide 1.5.230, com ponto de restauração antes.

## Desenvolvimento e teste são locais (dono, 08/12/2026)

- Tudo é desenvolvido e testado na máquina, antes de qualquer commit.
- **Não use o CI do GitHub.** Não crie arquivo em `.github/workflows` nem dependa de verificação remota.
- A verificação de cada mudança é rodada à mão e o resultado vai na issue:

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p ds-nucleo --target thumbv7em-none-eabihf
```

A última linha prova que o núcleo compila sem biblioteca padrão.

## Ambiente de build no Windows

- Rust estável (`x86_64-pc-windows-msvc`), LLVM 17.0.6, Ferramentas de Build do Visual Studio 2022 com bibliotecas Spectre, SDK e WDK 26100, `cargo-wdk`.
- `cargo wdk build` só funciona dentro do ambiente do Visual Studio (`vcvars64.bat`).
- Não troque a versão do LLVM: é a que o `windows-drivers-rs` manda usar.
- A sonda compila o libopus (em C) junto: o `cmake` precisa estar no PATH. O do Visual Studio Build Tools serve e fica em `Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin` (#29).

## Ambiente de build no macOS

- Rust estável pelo `rustup` do Homebrew (`brew install rustup`), que não entra sozinho no PATH: use `export PATH=/opt/homebrew/opt/rustup/bin:$PATH`. O alvo `thumbv7em-none-eabihf` vem com `rustup target add`.
- O `cmake` do Homebrew, pelo mesmo motivo do Windows: a sonda compila o libopus em C.
- Para rodar o aplicativo em teste sem mexer no começo com o sistema de verdade, abra com `HOME` apontando para uma pasta temporária: o LaunchAgent e os ajustes vão para lá (#54).

## Onde o trabalho fica

O projeto é conduzido pelo GitHub (decisão do dono, 08/12/2026):

- Repositório: `limadmo/DSR` (público).
- Project: "DSR", número 3 do usuário `limadmo` — https://github.com/users/limadmo/projects/3

## Regra: tudo é catalogado no Project

Nada é feito sem estar no Project. Vale para tarefa, defeito, ideia, pesquisa e decisão.

- Antes de começar um trabalho, ele precisa existir como issue no repositório e estar no Project.
- Se aparecer trabalho novo no meio de uma tarefa, abra a issue e coloque no Project antes de seguir.
- Mantenha o campo Status em dia: `Todo` ao catalogar, `In Progress` ao começar, `Done` ao concluir.
- Todo pull request cita a issue que resolve (`Closes #N`), para o Project acompanhar sozinho.
- Decisão tomada em conversa é registrada na issue correspondente, não só no chat.
- Nada de assinatura de IA em commit, PR, issue ou comentário: sem `Co-Authored-By` de ferramenta, `Claude-Session`, "Generated with/by Claude Code", "Requested by ... project thread" nem link de sessão do Claude como rodapé ou cabeçalho. Ferramenta de IA não é coautor. Citar o Claude quando é o assunto do texto pode.

Comandos úteis:

```
gh issue create --repo limadmo/DSR --title "..." --body "..."
gh project item-add 3 --owner limadmo --url <endereço da issue>
gh project item-list 3 --owner limadmo
```
