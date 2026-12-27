# Limitações Conhecidas e Decisões Técnicas

Este documento registra com transparência as limitações reais das APIs do Windows e do ecossistema atual, sem promessas artificiais.

## 1. Captura de Tela e Janelas (WGC / D3D11)

- **Janelas minimizadas**: por design do Windows Graphics Capture, janelas minimizadas param de receber atualizações do DWM e ficam congeladas no último quadro até serem restauradas. O CHULIVES detecta `IsIconic(hwnd)` e exibe aviso explícito no palco.
- **Conteúdo protegido (DRM / HDCP / `WDA_EXCLUDEFROMCAPTURE`)**: janelas protegidas por DRM (streaming protegido, players com HDCP ou aplicativos que configuram `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`) são renderizadas como preto pelo compositor do Windows. Não há contorno legítimo nem desejável para essa proteção do SO.
- **Borda amarela no Windows 10**: a propriedade `IsBorderRequired = false` existe somente a partir do Windows 11 (Build 22000). No Windows 10 a borda indicativa do WGC é exibida pelo sistema operacional.
- **Troca de monitor / resolução / DPI**: redimensionamentos recriam o `Direct3D11CaptureFramePool`, realocam as vistas do `ID3D11VideoProcessor` e reinicializam o codificador com novo IDR automaticamente, causando apenas um breve reset de GOP (~1 quadro).

## 2. Áudio por Aplicativo e Exclusões (WASAPI Process Loopback)

- **Versão mínima do SO**: WASAPI Process Loopback exige **Windows 10 Build 20348+ ou Windows 11**. Em builds antigos do Windows 10 (1803–21H1 sem backport), o recurso não existe no kernel de áudio do Windows.
- **Limitação da API nativa para exclusões múltiplas**: `AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS` aceita **apenas um único `TargetProcessId`** por sessão `EXCLUDE_TARGET_PROCESS_TREE`.
  - Com **1 aplicativo excluído** em árvore única (ex.: excluir Discord), o CHULIVES usa `EXCLUDE_TARGET_PROCESS_TREE` nativo — captura instantânea de todo o sistema exceto aquele app.
  - Com **2 ou mais aplicativos excluídos** (ex.: excluir Discord + Spotify + Chrome), o CHULIVES ativa a **agregação dinâmica por inclusão (`INCLUDE_TARGET_PROCESS_TREE`)** das sessões WASAPI ativas não-excluídas, mixando-as em tempo real sem silenciar nada no Windows. Limitação conhecida desse modo: um novo aplicativo que comece a tocar áudio pode levar até ~600 ms (ciclo de descoberta do supervisor) para entrar na mixagem, e sons do sistema que não registrem sessão WASAPI associada a um PID de usuário podem não ser capturados nesse modo específico.
- **Escopo de dispositivo no Process Loopback**: o endpoint virtual `VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK` do Windows captura o áudio do(s) processo(s) independentemente do dispositivo físico de saída selecionado no Windows. O seletor de dispositivo de saída atua diretamente no modo Endpoint Loopback (sem exclusões) e na filtragem de sessões ativas no modo de exclusões múltiplas.
- **Processos com privilégios elevados (Admin / anti-cheat)**: aplicativos rodando como Administrador ou protegidos por drivers kernel podem restringir consultas de caminho executável quando o CHULIVES roda sem elevação; o nome do processo ainda é resolvido via snapshot ToolHelp32 sempre que o Windows permitir.

## 3. Codificação e Transmissão

- **Codec de vídeo**: o CHULIVES prioriza **H.264 Baseline (`42e01f`/`42001f`, `packetization-mode=1`)** via Media Foundation Hardware MFT (NVENC, Intel Quick Sync, AMD AMF) com fallback para OpenH264 em CPU. VP8/VP9/AV1 nativo não é usado no desktop porque H.264 é acelerado por hardware nas três famílias de GPU no Windows e compatível com todos os navegadores do `screen-share` e com o Cloudflare Realtime SFU.
- **Qualidade de decodificação remota**: tiles remotos recebidos no aplicativo desktop são decodificados via OpenH264 em CPU; múltiplas streams 1080p60 recebidas simultaneamente aumentarão o uso de CPU (o modo *Assistir sob demanda* mantém 0 decodificadores abertos até você clicar em *Assistir*).
- **Salas fixas / Login Discord**: entrar em qualquer sala (temporária ou fixa, com ou sem PIN) e participar de sub-salas funciona diretamente no CHULIVES. Criar ou administrar salas fixas exige OAuth2 do Discord no servidor web do `screen-share`.

## 4. Atualização Automática

- Os workflows do GitHub Actions e o assinador `chulives-signer` estão prontos e testados localmente com chaves Ed25519 efêmeras, mas a publicação de releases reais depende da configuração externa do repositório GitHub, do secret `CHULIVES_UPDATER_PRIVATE_KEY`, da variável `CHULIVES_UPDATER_PUBLIC_KEY` e (opcionalmente) de um certificado Authenticode do Windows.
