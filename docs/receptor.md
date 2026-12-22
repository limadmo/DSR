# DSR · bancada do receptor USB (#40)

O objetivo é um único gamepad USB para o jogo e o DSR, com o DualSense ligado por Bluetooth apenas ao receptor. Validar em um jogo com suporte nativo. XInput é um teste separado. Não usar cabo no DualSense (#14). Não instalar drivers.

## Placas
- [Pico 2 W](https://github.com/awalol/DS5Dongle/releases/tag/v0.8.0). O UF2 ds5-bridge-v0.8.0.uf2 baixado confere com o SHA-256 publicado f28bce8b8e900641bd648113cbe2058474d00844849623a2e607d542b7420441. Exclusivo para a placa compatível. Conferir a revisão antes de gravar.
- [Haute42 Adapter 4DS](https://github.com/up2urheadlights/DS5Dongle-OTS). Firmware próprio BL616. Exigir confirmação do despertar S3 na versão fornecida. Não usar o UF2 do Pico.
- [LCTech BL616 ou Sipeed M0S Dock](https://github.com/3kwes/controllerdongle-bl616). Outra implementação com suporte declarado ao repasse de toque e ao despertar USB.

## Ensaio
1. Seguir o manual da placa. Com jogo fechado, isolar o receptor de outros controles, Steam Input e emulação virtual. Conferir um único gamepad em joy.cpl. VID/PID sozinho não identifica o receptor.
2. Rodar cargo run -p ds-hid --example receptor para inventário. Só depois de isolar, repetir acrescentando -- --ler. O teste lê por 20 segundos e não injeta cliques. Verificar movimentos, pressionar e soltar, rolagem e PS. Um resultado parcial não comprova o mouse do Windows.
3. Abrir o DSR, habilitar mouse e testar o clique numa janela vazia. Testar também com jogo nativo, com e sem DSR. Conferir gatilhos, háptica e áudio separadamente. Registrar falhas de escrita concorrente.
4. Para o Pico, seguir [Wake-on-PS](https://github.com/awalol/DS5Dongle#enabling-wake-on-ps). Verificar powercfg /devicequery wake_armed antes e depois. Com trabalho salvo, testar S3 e verificar powercfg /lastwake. Repetir com a saída de áudio ativa e inativa. Não inferir S4/S5.
5. Reverter desligando o recurso de despertar, removendo o receptor e restaurando o pareamento direto. Não alterar o Registro automaticamente.
