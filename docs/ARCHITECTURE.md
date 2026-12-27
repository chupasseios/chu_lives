# Arquitetura do CHULIVES

## 1. Diagnóstico do Projeto de Referência (`screen-share`)

A análise completa de `c:\Users\ailto\OneDrive\Documentos\git\screen-share` identificou:

- **Sinalização (`shared/protocol.ts`, `server/src/signaling.ts`)**: WebSocket `/ws` com JSON tipado (`create`, `join`, `publish`, `signal`, `chat`, `audio-state`, `lock`, `kick`, `promote`, `unban`, `channel-*`, `leave`, `bye`, `ping`/`pong`).
- **Configuração e Salas (`server/src/http.ts`)**:
  - `GET /api/config` entrega `iceServers` (STUN + Cloudflare TURN/coturn), `mode` (`mesh` | `sfu`), `maxParticipants`, `brand`, `streamStats`, `ads`.
  - `GET /api/rooms/:code` consulta existência, trava e exigência de PIN.
  - Salas temporárias (`XXXX-XXXX`, em memória) e salas fixas (`slug`, SQLite, dono via Discord OAuth — entrar em salas nunca exige login).
- **Transporte de Mídia**:
  - **Modo `mesh` (padrão)**: WebRTC P2P com 1 `RTCPeerConnection` por par na mesma sub-sala, *Perfect Negotiation* (`polite = selfId > peerId`), assistência sob demanda (`watch`), miniaturas JPEG periódicas (`thumbnail`), repasse em árvore e freio de congestionamento.
  - **Modo `sfu`**: proxy HTTP `/api/sfu/*` autenticado por `x-session-token` para **Cloudflare Realtime SFU**.
- **Codecs**: vídeo **H.264** (`packetization-mode=1`, Baseline `42e01f`/`42001f`) ou VP8; áudio **Opus** 48 kHz estéreo.
- **Limitações herdadas do navegador**: dependência de `getDisplayMedia`, incapacidade de capturar áudio de janela específica, impossibilidade de excluir aplicativos (como Discord) do som do sistema sem silenciá-los e sobrecarga de memória do Chromium.

## 2. Escolha da Interface: Rust Nativo (`eframe`/`egui`) vs Tauri

| Critério | Rust Nativo (`eframe` / `egui` + `glow`) — **Escolhido** | Tauri v2 (WebView2 + React) |
|---|---|---|
| **Consumo de RAM** | ~8,6 MB (núcleo headless) / ~161 MB em processo único com driver OpenGL NVIDIA carregado e 0,1% de CPU | ~180–300 MB em repouso (4–6 processos WebView2/Chromium) |
| **Compatibilidade Windows** | Binário standalone `x86_64-pc-windows-msvc`, zero dependência do WebView2 Evergreen | Depende do runtime Microsoft Edge WebView2 instalado/atualizado |
| **Prévia de vídeo e VU meters** | Upload direto de textura GPU na mesma memória do processo, sem serialização IPC/base64 | Exige ponte IPC ou servidor local para quadros de prévia e medidores a 30 Hz |
| **Manutenção** | Workspace 100% Rust, 1 toolchain (`cargo fmt`, `cargo clippy`, `cargo test`), sem dual-stack JS/TS+Rust | Duas toolchains, contratos IPC duplicados e manutenção de dependências npm + Cargo |
| **Fidelidade visual** | Paleta escura `#09090B`/`#0E0E11`/`#26262C`, identidade laranja `#FF5100`, layout Landing + Sala (topbar, sidebar, palco, dock flutuante), foco de teclado e estados explícitos centralizados em `theme.rs` | Reaproveitaria CSS/React diretamente, porém ao custo de ~4× mais RAM e ponte IPC |

**Decisão**: **Rust nativo com `eframe`/`egui`**, priorizando baixo consumo de memória, zero dependência de WebView2, prévia de baixa latência e arquitetura modular única em Rust.

## 3. Estrutura Modular do Workspace

```mermaid
flowchart LR
    UI["chulives-app (eframe/egui)"] -->|SessionCommand| ORCH["chulives-transport (Session Orchestrator)"]
    ORCH --> CAP["chulives-capture (WGC + D3D11 VideoProcessor)"]
    CAP -->|"GpuVideoFrame (NV12 VRAM, fila=2)"| ENC["chulives-encode (MF HW MFT: NVENC/QSV/AMF + OpenH264)"]
    CAP -->|"PreviewFrame (<=640px, fila=1)"| UI
    ORCH --> AUD["chulives-audio (WASAPI Process Loopback + Mixer 48kHz + Mousiki Opus)"]
    ENC -->|"EncodedVideoPacket (fila=4)"| RTC["WebRTC Engine (webrtc-rs: Mesh + Cloudflare SFU)"]
    AUD -->|"EncodedAudioPacket (fila=16)"| RTC
    RTC <--> SIG["Signaling WS (/ws) + SFU HTTP (/api/sfu/*)"]
    UI <--> UPD["chulives-updater (GitHub Releases + Ed25519 + SHA-256)"]
    UI <--> CORE["chulives-core (Protocol, Config, DPAPI Secrets, Logging, Metrics)"]
```

### Separação de Threads e Filas Limitadas

| Thread / Runtime | Responsabilidade | Fila de saída / Política de descarte |
|---|---|---|
| Thread principal (UI) | Renderização `egui` (30 Hz ao vivo, ~3 Hz em repouso), sem bloqueio de rede/captura | Comandos assíncronos via `try_send` |
| `chulives-wgc` | Windows Graphics Capture (`CreateFreeThreaded`) + D3D11 `ID3D11VideoProcessor` BGRA→NV12 em VRAM | `bounded(2)` (`try_send`, descarta quadro novo quando encoder satura) |
| `chulives-video-enc` | Codificação H.264 por hardware (Media Foundation DXGI MFT: NVENC/QSV/AMF) ou OpenH264 | `bounded(4)` (`try_send`, contabiliza `frames_dropped_encode`) |
| `chulives-wasapi-*` | Captura WASAPI orientada a evento (`WaitForSingleObject`), reamostragem sem alocação | `HeapRb<f32>` SPSC lock-free (160 ms por fonte) |
| `chulives-audio-mix` | Mixagem tempo real a cada 20 ms (960 amostras @ 48 kHz), soft-limiter, VU atômicos, Opus | `bounded(25)` (500 ms máx.) |
| `chulives-audio-sup` | Supervisão não-RT (reconciliação de árvores de processos + `IMMNotificationClient`) | Intervalo 600 ms / eventos de dispositivo |
| `chulives-rt` (Tokio 4 workers) | Sinalização `/ws`, SFU HTTP, `webrtc-rs` (Mesh/SFU), decodificação remota, atualizador | Filas limitadas + controle de congestionamento |

## 4. Pipeline GPU-First de Vídeo

1. `D3D11Context` cria um `ID3D11Device` com `D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT` e `ID3D10Multithread::SetMultithreadProtected(true)`.
2. O WGC entrega `ID3D11Texture2D` (BGRA) diretamente em VRAM.
3. `GpuColorProcessor` usa `ID3D11VideoProcessor` com um pool circular de **4 texturas NV12 pré-alocadas** na GPU para escalar e converter BGRA→NV12 sem alocar texturas por quadro e sem copiar pixels para a CPU.
4. `MfHardwareH264Encoder` compartilha o mesmo `ID3D11Device` via `IMFDXGIDeviceManager` e envia a superfície NV12 direto via `MFCreateDXGISurfaceBuffer` ao encoder de hardware (NVIDIA NVENC, Intel Quick Sync ou AMD AMF).
5. Apenas o bitstream H.264 comprimido (~10–30 KB) retorna à CPU para empacotamento RTP WebRTC.
6. Em caso de ausência ou falha de encoder de hardware, `OpenH264SoftwareEncoder` realiza readback de uma única textura staging NV12 reutilizada e mantém a transmissão ativa em software.

## 5. Áudio por Aplicativo e Exclusões (Modos A, B e C)

- **Modo A (Somente um aplicativo)**: resolve o PID da janela ou executável em `ProcessTree` subindo até o ancestral de mesmo executável e agregando raízes disjuntas (cobrindo Electron, Chrome, Discord e launchers multi-processo) com deduplicação ancestral/descendente para evitar áudio duplicado. Abre `PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE` por raiz disjunta.
- **Modo B (Sistema com exclusões — sem silenciar no Windows)**:
  - **0 apps excluídos**: WASAPI Endpoint Loopback padrão no dispositivo de saída escolhido.
  - **1 app excluído com 1 árvore de processos (ex.: Discord)**: `PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE(root_pid)`. O Discord permanece 100% audível localmente no Windows enquanto todo o resto do sistema vai para a live.
  - **2+ apps excluídos (ou app com múltiplas raízes disjuntas)**: como `AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS` aceita apenas **um único `TargetProcessId`**, o supervisor descobre dinamicamente as sessões WASAPI ativas (`IAudioSessionManager2`), filtra fora todos os apps excluídos e o próprio PID do CHULIVES (evitando eco/loopback), abre `INCLUDE_TARGET_PROCESS_TREE` por raiz não-excluída e mixa tudo em tempo real.
- **Modo C (Microfone e Mixagem)**: captura independente de microfone, reamostragem streaming (16/44.1/48/96 kHz, mono/estéreo/5.1 → 48 kHz estéreo), rampas suaves de ganho sem cliques, limitador suave acima de -1 dBFS (anti-clipping), VU meters atômicos lock-free e recuperação automática de desconexão (`IMMNotificationClient` + `AUDCLNT_E_DEVICE_INVALIDATED`).

## 6. Dependências de Mídia e Licenciamento

O CHULIVES **não depende de FFmpeg nem GStreamer**, eliminando DLLs externas e conflitos GPL/LGPL:

| Componente | Tecnologia | Licença |
|---|---|---|
| Captura de tela / janelas | Windows Graphics Capture + D3D11 (nativo do Windows) | API do SO |
| Captura de áudio / exclusões | Windows WASAPI + Process Loopback (nativo do Windows) | API do SO |
| Codificação H.264 (hardware) | Windows Media Foundation MFT (NVENC / Quick Sync / AMF) | Driver/SO |
| Codificação/Decodificação H.264 (software) | `openh264` (Cisco OpenH264 compilado da fonte) | BSD-2-Clause |
| Codificação/Decodificação Opus | `mousiki` (Opus 100% Rust puro) | MIT |
| WebRTC | `webrtc` (`webrtc-rs`, Rust puro) | MIT / Apache-2.0 |
| Interface gráfica | `eframe` / `egui` | MIT / Apache-2.0 |
| Criptografia do atualizador | `ed25519-dalek`, `sha2` | BSD-3-Clause / MIT / Apache-2.0 |
