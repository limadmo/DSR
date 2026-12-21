# DSR · Guia de interface para a sala

Proposta para [#56](https://github.com/limadmo/DSR/issues/56) baseada em c5f5cf8. Aguarda validação na TV. As imagens em ../imagens documentam a versão atual. As desta pasta representam o redesenho.

Mudança de 21/12/2026, pedida pelo dono no teste com o controle: a faixa do alto não tem mais a marca DSR nem a linha "Central do controle". O título da tela fica na mesma linha da situação do controle (DualSense, Bluetooth e bateria). As capturas em imagens/ são de antes dessa mudança.

Organização dos menus, refeita em 21/12/2026 a pedido do dono (a anterior tinha telas que levavam umas às outras e uma lista única com tudo): o Início tem quatro menus e cada tela mora num só.

- **Controle**: Luz, Gatilhos, Som, Movimento e Testar o controle.
- **Mouse e teclado**: Mouse pelo touchpad e Teclado na tela.
- **Jogos**: o que o jogo reconhece.
- **Aplicativo**: Aparência, Sistema, Sobre, e a janela (tela cheia, fechar, encerrar).

O Menu rápido (quadrado) fica só com o que se muda sem procurar: mouse, microfone e janela. Os textos de dentro de algumas telas do protótipo ainda citam atalhos antigos.

Também de 21/12/2026: o Menu rápido ganhou o grupo Janela (sair da tela cheia, fechar a janela e encerrar o DSR com confirmação), porque em tela cheia os botões do sistema somem e não havia como sair só com o controle.

Na mesma data o dono mandou eliminar do projeto o modo de conversa (telefone, confirmação e chamada pelo WhatsApp): saíram as três telas, as capturas e os atalhos que levavam a elas.

![Central do controle](imagens/inicio.png)

## Como testar

Abra inicio.html no navegador a partir da pasta local. Cada HTML abre diretamente uma tela e compartilha layout.css e layout.js. Use as setas, Enter, Esc, Home e Q. No controle com mapeamento padrão do navegador, use direcional, cruz, círculo, triângulo e quadrado. Nas barras, use esquerda e direita. Nenhuma ação aciona hardware nem altera o Windows. Recarregar limpa o estado.

## Percursos

1. Na sala, abra Usar o PC, teste o ponteiro e volte. O foco retorna ao ponto de partida. O menu rápido deve permitir recuperar o mouse sem depender dele.
2. Para jogar, confira o caminho do sinal e escolha o dispositivo. Volte ao controle real para desfazer. A ponte virtual no Windows é experimental.

## Referências por tela

| Arquivo | Tela | O que mostra | Captura |
|---|---|---|---|
| [inicio.html](inicio.html) | Central do controle | Usar o PC como primeira ação | [PNG](imagens/inicio.png) |
| [mouse.html](mouse.html) | Touchpad | Testar ponteiro sem alterar o Windows | [PNG](imagens/mouse.png) |
| [teclas.html](teclas.html) | Teclado na TV | Compor texto localmente | [PNG](imagens/teclas.png) |
| [atalhos.html](atalhos.html) | Menu rápido | Recuperar mouse e áudio durante um jogo | [PNG](imagens/atalhos.png) |
| [jogos.html](jogos.html) | Jogos | Escolher o dispositivo exposto ao jogo | [PNG](imagens/jogos.png) |
| [controle.html](controle.html) | Controle | Inspecionar entradas e testar vibração | [PNG](imagens/controle.png) |
| [ajustes.html](ajustes.html) | Controle (menu) | As telas do que se ajusta no controle | [PNG](imagens/ajustes.png) |
| [luz.html](luz.html) | Luz | Cor, brilho, efeito e LEDs | [PNG](imagens/luz.png) |
| [gatilhos.html](gatilhos.html) | Gatilhos | Regular cada lado e liberar os dois | [PNG](imagens/gatilhos.png) |
| [sensores.html](sensores.html) | Sensores | Interpretar movimento e calibrar | [PNG](imagens/sensores.png) |
| [audio.html](audio.html) | Áudio | Separar saída, cópia do PC e microfone | [PNG](imagens/audio.png) |
| [temas.html](temas.html) | Aparência | TV ou mesa, mais cinco opções de cor | [PNG](imagens/temas.png) |
| [sistema.html](sistema.html) | Configurações | Inicialização, bandeja e preferências | [PNG](imagens/sistema.png) |
| [sobre.html](sobre.html) | Sobre | Informar limitações e versão | [PNG](imagens/sobre.png) |
| [futuro.html](futuro.html) | Laboratório | Descobrir ideias em avaliação | [PNG](imagens/futuro.png) |

[Claro](imagens/day.png)

[Azul PS5](imagens/blue.png)

[Carvão Xbox](imagens/green.png)

## Implementação nativa

Preservar o modelo 3D e os ajustes existentes em Rust. O desenho vetorial é apenas uma referência para os atalhos. Tratar serviço indisponível, controle desconectado, falha de driver e modo demonstração como estados diferentes. Validar tempos de resposta, foco a três metros, retomada e desempenho sem interação.

[Mapa das nove abas originais e próximos testes](cobertura.md) · [Licença da fonte Geist](OFL.txt)
