# DSR — cobertura das nove abas

Leitura estática de `c5f5cf8`, em `crates/app/src/interface/paginas.rs`. A coluna atual descreve o que a interface oferece. O funcionamento no hardware não foi testado. A última coluna orienta a revisão do protótipo independente.

| Aba | Interface atual | Teste desejado para a implementação nativa |
|---|---|---|
| Controle | Modelo giratório, entradas, bateria, teste de vibração e atalhos | Simular uma tecla, girar o modelo e abrir Luz pelo resumo. |
| Luz | Cor, brilho, efeito e LEDs de jogador | Mudar cor e brilho e conferir o resumo em Controle. |
| Gatilhos | Efeitos independentes, curso ao vivo e liberação conjunta | Ajustar só L2, conferir R2 intacto e soltar ambos. |
| Touchpad | Mouse, sensibilidade, gestos e área ao vivo | Ativar o mouse e conferir o resumo sem mover o ponteiro real. |
| Testar (movimento) | Inclinação, gráficos de giro e aceleração, ajuste de zero | Simular repouso, zerar e inclinar em um eixo. |
| Áudio | Mudo, saídas e volumes. Medidor de voz e cópia do som do PC no Windows | Simular mudo e verificar a barra parada e o aviso. |
| Temas | Escolha visual e acompanhamento do sistema | Alternar claro e escuro e conferir a legibilidade dos estados. |
| Configurações | Inicialização, bandeja, ajustes salvos e controle virtual experimental por Bluetooth | Mostrar dependências e distinguir preferências simuladas das alterações no sistema. |
| Sobre | Versão, instruções de demonstração e planos | Localizar a versão e a opção `--demonstracao`. |

## Melhorias propostas em ordem de prioridade

| Prioridade | Ideia futura e motivo | Critério de aceitação |
|---|---|---|
| P0 | Alinhar Sobre e Configurações. A compatibilidade com jogos aparece como futura em Sobre, embora já haja opções experimentais. | Ambas as abas indicam o caráter experimental e a exigência de Bluetooth. Sem os drivers necessários, a interface identifica o que falta e não indica ativação. |
| P1 | Separar o estado do serviço da conexão do DualSense para orientar a recuperação. | Simular serviço indisponível e serviço ativo sem controle. Só o segundo caso orienta o pareamento. Ao reconectar, o aviso desaparece sem reabrir a janela. |
| P2 | Criar perfis por jogo, já anunciados em Sobre, para evitar reconfiguração manual. | Associar cores e efeitos distintos a dois jogos. Alternar entre eles e conferir L2, R2 e luz. Ao fechar ambos, restaurar os ajustes globais. |
| P2 | Implementar o atalho de mouse anunciado em Sobre. | Acionar a combinação duas vezes. Controle e Touchpad mostram ligado e depois desligado, com uma mudança por acionamento. |
