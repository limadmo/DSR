# DSR · Guia de interface para a sala

Proposta para [#56](https://github.com/limadmo/DSR/issues/56) baseada em c5f5cf8. Aguarda validação na TV. As imagens em ../imagens documentam a versão atual. As desta pasta representam o redesenho.

Mudança de 21/12/2026, pedida pelo dono no teste com o controle: a faixa do alto não tem mais a marca DSR nem a linha "Central do controle". O título da tela fica na mesma linha da situação do controle (DualSense, Bluetooth e bateria). As capturas em imagens/ são de antes dessa mudança.

Organização final de 21/12/2026, pedida pelo dono depois de testar duas outras no mesmo dia (uma lista única com tudo, e quatro menus no Início, que ele achou vazia): uma barra na esquerda com todas as telas, simples, no espírito do modo de tela grande das lojas de jogos.

- A barra tem Início; Controle (Luz, Gatilhos, Som, Touchpad, Testar, que junta as teclas, a vibração e o movimento); Jogos (Jogos e, no Windows, Telas e som); Aplicativo (Aparência, Sistema, Sobre).
- A tela aparece à direita quando o foco pousa no item. ✕ ou a seta para a direita entram nela; ○ volta para a barra, e ○ na barra vai ao Início.
- Nenhuma tela leva a outra. O Início mostra o controle parado, com L2 e R2 em barra, e um resumo do que está valendo.
- O Menu rápido (□) fica com mouse, microfone, as cenas de Telas e som e janela. Os botões da janela também ficam em Sistema.
- Sistema começa pela escolha do idioma: Automático, que segue o sistema, e cada idioma do aplicativo, com o nome escrito nele mesmo (issue 62). Os protótipos desta pasta estão só em português.

Telas e som (dono, 26/12/2026): as cenas em cartões, com o desenho dos monitores, e embaixo o que a cena escolhida guarda. O foco escolhe a cena e ✕ no cartão troca para ela; ajustar só guarda. A saída de som sai da lista do Windows, e cada cena guarda a sua. O nome da aba é "Telas e som" ("Displays & sound" em inglês), e "cena" é o nome de cada combinação salva. O aviso por cima do jogo usa sempre as cores escuras: a faixa do gesto no pé da tela, a pergunta dos 15 segundos no meio e o recado no alto. Na pergunta, o foco nasce em "Voltar agora" e fica lá até a pessoa mexer nele: ✕ aperta o botão em foco e ○ sempre volta (dono, 27/12/2026). O botão em foco leva a cor, o anel e o ✕. Quando a imagem muda de monitor, de resolução ou de HDR, a janela aberta se refaz sozinha no mesmo lugar, com a mesma tela e o mesmo foco; atrás de outro programa, ela só faz isso quando volta a ter o foco.

Teclado na tela: saiu de vez do projeto (dono, 21/12/2026, no teste no Windows). O aplicativo não tem essa tela, e o protótipo dela também saiu do repositório.

Padrão para voltar aos ajustes de fábrica (dono, 21/12/2026): toda tela de ajuste que tem um padrão mostra o botão "Restaurar o padrão" no alto, à direita do título, apagado enquanto a tela já está no padrão. Vale hoje para Luz, Gatilhos e Telas e som; nesta última ele pede confirmação, porque apaga as cenas criadas. Nada de botão com outro nome ou em outro lugar para a mesma coisa.

No protótipo a barra aparece em todas as telas; a troca de tela ao pousar o foco e os textos de dentro de algumas telas ainda são os da versão anterior.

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
| [atalhos.html](atalhos.html) | Menu rápido | Recuperar mouse e áudio durante um jogo | [PNG](imagens/atalhos.png) |
| [jogos.html](jogos.html) | Jogos | Escolher o dispositivo exposto ao jogo | [PNG](imagens/jogos.png) |
| [controle.html](controle.html) | Testar | Inspecionar entradas, o movimento e testar a vibração | [PNG](imagens/controle.png) |
| [ajustes.html](ajustes.html) | Controle (menu) | As telas do que se ajusta no controle | [PNG](imagens/ajustes.png) |
| [luz.html](luz.html) | Luz | Cor, brilho, efeito e LEDs | [PNG](imagens/luz.png) |
| [gatilhos.html](gatilhos.html) | Gatilhos | Regular cada lado e liberar os dois | [PNG](imagens/gatilhos.png) |
| [audio.html](audio.html) | Áudio | Separar saída, cópia do PC e microfone | [PNG](imagens/audio.png) |
| [temas.html](temas.html) | Aparência | Automático, Expandido ou Compacto (antes Automático, TV e Mesa; nomes do dono, 21/12/2026), mais cinco opções de cor | [PNG](imagens/temas.png) |
| [sistema.html](sistema.html) | Configurações | Inicialização, bandeja e preferências | [PNG](imagens/sistema.png) |
| [sobre.html](sobre.html) | Sobre | Informar limitações e versão | [PNG](imagens/sobre.png) |
| [futuro.html](futuro.html) | Laboratório | Descobrir ideias em avaliação | [PNG](imagens/futuro.png) |

[Claro](imagens/day.png)

[Azul PS5](imagens/blue.png)

[Carvão Xbox](imagens/green.png)

## Implementação nativa

Preservar o modelo 3D e os ajustes existentes em Rust. O desenho vetorial é apenas uma referência para os atalhos. Tratar serviço indisponível, controle desconectado, falha de driver e modo demonstração como estados diferentes. Validar tempos de resposta, foco a três metros, retomada e desempenho sem interação.

[Mapa das nove abas originais e próximos testes](cobertura.md) · [Licença da fonte Geist](OFL.txt)
