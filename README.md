# CHULIVES

Aplicativo desktop em **Rust** para transmissão de tela e janelas ao vivo — leve, nativo para Windows 10/11, compatível com o protocolo WebSocket + WebRTC (Mesh P2P e Cloudflare Realtime SFU) do projeto `screen-share`.

## Principais Recursos

- **Captura Nativa Windows (WGC + Direct3D 11)**: monitor inteiro ou janela específica, múltiplos monitores com DPI independente (Per-Monitor DPI V2), prévia ao vivo, resolução (`Nativa`, `1440p`, `1080p`, `720p`, `540p`), FPS (`15`/`30`/`60`), alternância de cursor, troca de fonte durante a live e detecção de janela minimizada/fechada.
- **Pipeline GPU-First**: conversão BGRA → NV12 e redimensionamento direto na GPU via `ID3D11VideoProcessor` com pool circular de texturas e envio direto (zero-copy CPU) para codificadores de hardware via Windows Media Foundation (`NVENC`, `Intel Quick Sync`, `AMD AMF`), com fallback automático para `OpenH264`.
- **Áudio por Aplicativo e Exclusões (WASAPI)**:
  - **Modo A — Somente um aplicativo**: captura isolada do aplicativo (com resolução de árvore de processos e processos irmãos/filhos para Electron, Discord, navegadores e jogos com launcher).
  - **Modo B — Sistema com exclusões**: remove aplicativos selecionados (ex.: Discord, Spotify, Chrome) **apenas da live**, mantendo-os 100% audíveis localmente no Windows — sem jamais silenciar o aplicativo no mixer do Windows. Usa `PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE` nativo para 1 app e mixagem dinâmica de árvores incluídas para 2+ apps.
  - **Modo C — Microfone e Mixagem em Tempo Real**: seleção independente de microfone e dispositivo de saída, volume/mute por fonte, VU meters lock-free, reamostragem 48 kHz estéreo, limiter anti-clipping, recuperação automática de desconexão (`IMMNotificationClient`) e codificação Opus (`mousiki`).
- **Compatibilidade total com `screen-share`**: servidor padrão `https://live.chupasseios.com`, salas temporárias (`XXXX-XXXX`), salas fixas (`slug`) com PIN armazenado via Windows DPAPI, sub-salas, bate-papo, moderação (trancar, promover, expulsar, desbanir), assistir sob demanda (`watch`), miniaturas JPEG, modo Mesh P2P e modo Cloudflare Realtime SFU.
- **Identidade visual CHULIVES**: tema escuro de alto contraste com acento laranja `#FF5100` e logo provisória facilmente substituível em `assets/icon-256.png` / `assets/logo.svg`.
- **Atualizações automáticas via GitHub Releases**: verificação criptográfica **Ed25519** do manifesto `latest.json` + validação **SHA-256** do instalador, progresso de download, adiamento automático durante transmissões ativas e preservação das configurações em `%APPDATA%\chulives\CHULIVES`.

## Requisitos

### Para executar
- **Windows 10** (Build `17134`+ para captura WGC; Build `19041`+ para toggle de cursor; Build **`20348`+**) ou **Windows 11** (`22000`+, recomendado para áudio por processo/exclusões e captura sem borda).
- GPU com suporte a Direct3D 11 (hardware H.264 NVENC/Quick Sync/AMF recomendado; fallback CPU OpenH264 incluso).

### Para compilar do código-fonte
- Rust 1.85+ (`x86_64-pc-windows-msvc`) com `rustfmt` e `clippy`.
- Visual Studio Build Tools 2022+ (MSVC C++ + Windows 10/11 SDK).
- *(Opcional, apenas para gerar o instalador `.exe` localmente)* NSIS 3 (`makensis`).

## Comandos de Desenvolvimento

```powershell
# Formatação e análise estática
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings

# Testes unitários e de integração
cargo test --workspace

# Executar em modo debug
cargo run --bin chulives

# Compilar em modo release otimizado
cargo build --release --bin chulives --bin chulives-signer
```

O executável compilado fica em `target\release\chulives.exe`.

## Gerando o Instalador Windows (NSIS)

Com o [NSIS 3](https://nsis.sourceforge.io/) instalado (`makensis` no PATH):

```powershell
cargo build --release --bin chulives
New-Item -ItemType Directory -Force -Path dist | Out-Null
makensis /DAPP_VERSION="0.1.0" /DBIN_PATH="..\target\release\chulives.exe" /DICON_PATH="..\assets\icon.ico" /DOUT_FILE="..\dist\CHULIVES-Setup-0.1.0-x64.exe" installer\chulives.nsi
```

## Estrutura do Projeto

```
chu_lives/
├── assets/                   # Ícones e logo provisória (#FF5100)
├── crates/
│   ├── chulives-core/        # Protocolo screen-share, config, DPAPI, logs, métricas, detecção WinVer
│   ├── chulives-capture/     # Captura nativa WGC + D3D11 + VideoProcessor BGRA->NV12 + enumeração
│   ├── chulives-audio/       # WASAPI Process Loopback (Modos A/B/C), ProcessTree, mixer RT, Opus
│   ├── chulives-encode/      # Media Foundation Hardware H.264 MFT (NVENC/QSV/AMF) + OpenH264
│   ├── chulives-transport/   # WebSocket /ws, Cloudflare SFU HTTP, WebRTC Mesh+SFU, orquestrador
│   ├── chulives-updater/     # Atualizador GitHub Releases com verificação Ed25519 + SHA-256
│   ├── chulives-signer/      # CLI de geração de chaves Ed25519 e assinatura de latest.json
│   └── chulives-app/         # Interface desktop nativa (eframe/egui)
├── installer/chulives.nsi    # Script do instalador Windows NSIS
├── .github/workflows/        # CI (ci.yml) e publicação automática (release.yml)
└── docs/                     # Arquitetura, compatibilidade Windows, atualizações, benchmarks e limitações
```

## Documentação Adicional

- [Arquitetura e Decisões Técnicas](docs/ARCHITECTURE.md)
- [Compatibilidade por Versão do Windows](docs/WINDOWS_COMPATIBILITY.md)
- [Atualizações Automáticas e GitHub Actions](docs/AUTO_UPDATE.md)
- [Benchmarks e Consumo de Recursos](docs/BENCHMARKS.md)
- [Limitações Conhecidas](docs/LIMITATIONS.md)
