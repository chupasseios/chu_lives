# Benchmarks e Medições Reais de Desempenho

Todas as medições abaixo foram executadas **em hardware real**, usando o binário compilado em modo `--release` (`target\release\chulives.exe` e `target\release\examples\verify_and_bench.exe`, `opt-level = 3`, `lto = "thin"`). Nenhum valor foi estimado ou simulado.

## 1. Ambiente e Condições de Teste

- **Sistema Operacional**: Windows 11 Pro 26H2 (Build `26300.10251`, detectado via `RtlGetVersion`)
- **CPU**: AMD Ryzen 7 5700X3D (8 núcleos / 16 threads)
- **Memória RAM**: 24 GB (25.69 GB)
- **GPU**: NVIDIA GeForce RTX 3060 Ti (driver `32.0.16.2147`, 8 GB VRAM)
- **Monitores**: 2 monitores simultâneos — Monitor 1 `1920×1080` (100% DPI, principal) e Monitor 2 `1080×1920` (100% DPI, vertical)
- **Codificador ativo**: `NVIDIA H.264 Encoder MFT` (hardware NVENC com superfícies NV12 D3D11 zero-copy na GPU)
- **Condição de carga do sistema**: testes executados com aplicativos reais abertos simultaneamente (Discord com 2 árvores de processo, Steam, navegador/IDE e carga 3D de fundo utilizando ~63–70% da GPU)
- **Tamanho dos binários release**:
  - `chulives.exe`: **14,24 MB** (autocontido, sem DLLs externas de FFmpeg/GStreamer nem WebView2)
  - `chulives-signer.exe`: **0,41 MB**

## 2. Resultados Medidos

| Cenário | Resolução / FPS alvo | FPS capturado / codificado | Drops (cap / enc) | Bitrate efetivo | Latência de encode (média / p95) | RAM (Working Set) | CPU do processo | NVENC (GPU enc%) |
|---|---|---|---|---|---|---|---|---|
| **Repouso (GUI `chulives.exe`)** | Janela aberta, ocioso | — | — | 0 kbps | — | **160,9 MB** (150,6 MB priv.; inclui ICD OpenGL NVIDIA) | **0,10%** | **0%** |
| **Repouso (núcleo headless)** | Processo base sem janela GL | — | — | 0 kbps | — | **8,6 MB** | ~0% | **0%** |
| **720p30** (`NVENC`, alvo 2,7 Mbps) | `1280×720` @ 30 fps | **30,0 / 29,6 fps** | 1 / 0 | **2,3 Mbps** | **2,19 ms / 7,34 ms** | **69,9 MB** (pós-parada: 65,4 MB) | **0,51%** | **2%** |
| **1080p30** (`NVENC`, alvo 6,0 Mbps) | `1920×1080` @ 30 fps | **30,0 / 29,8 fps** | 1 / 0 | **5,7 Mbps** | **3,64 ms / 9,14 ms** | **78,0 MB** (pós-parada: 72,7 MB) | **0,57%** | **5%** |
| **1080p60** (`NVENC`, alvo 10,0 Mbps) | `1920×1080` @ 60 fps | **58,2 / 57,6 fps** | 2 / 0 | **9,2 Mbps** | **4,09 ms / 10,10 ms** | **81,0 MB** (pós-parada: 73,0 MB) | **0,62%** | **11%** |

> **Observação sobre RAM da GUI**: o processo completo `chulives.exe` em repouso utiliza **160,9 MB** em processo único (onde ~90–110 MB correspondem às DLLs do driver OpenGL da GPU + atlas de renderização `glow`/`egui`), com apenas **0,10% de CPU** e **+17 MB de VRAM**. Ao adicionar a pipeline de captura WGC + conversão GPU NV12 + NVENC H.264, o acréscimo de RAM da pipeline de mídia é de **~61–72 MB** (com liberação imediata ao encerrar a transmissão).

## 3. Validações Funcionais Executadas

1. **Áudio por aplicativo (Modo A)**: `Modo A · Somente airspace acars.exe (1 árvore(s))` — 25 pacotes Opus (48 kHz estéreo, 20 ms) emitidos continuamente sem falhas.
2. **Áudio do sistema com exclusão nativa (Modo B, 1 app em árvore única)**: `Modo B · Sistema excluindo antigravity ide.exe (PID 12440, exclusão nativa)` — 25 pacotes Opus emitidos sem silenciar o aplicativo no Windows.
3. **Detecção multi-processo real do Discord**: `ProcessTree` identificou automaticamente que o Discord em execução possuía **2 raízes disjuntas** (`discord.exe`, `roots=[12476, 17548]`), demonstrando a necessidade real da resolução de múltiplas raízes e do fallback automático para mixagem dinâmica por inclusão quando >1 árvore precisa ser excluída.
4. **Áudio com múltiplas exclusões + Microfone (Modo B multi + Modo C)**: 2 aplicativos excluídos + 3 fontes ativas mixadas + microfone ativo (`mic_active=true`, `warning=None`), 25 pacotes Opus contínuos com soft-limiter anti-clipping e liberação limpa no `stop()`.
5. **Teste E2E com servidor real `screen-share`**:
   - Host CHULIVES criou sala `66UA-BNXG` no servidor real `screen-share` (`http://127.0.0.1:18787`, modo Mesh).
   - Viewer CHULIVES entrou na sala, enviou sinal `watch` (*Assistir sob demanda*) e mensagem de chat (`Teste E2E CHULIVES!`).
   - Handshake WebRTC Mesh completo (`peer_states: connected`), entrega de chat confirmada (`chat_ok=true`) e **quadro H.264 `1280×720` codificado no NVENC recebido e decodificado no Viewer**.
   - Encerramento limpo e liberação de recursos (`BENCH_EXIT_CODE=0`).
6. **Assinatura criptográfica do atualizador (`chulives-signer`)**:
   - Geração de par Ed25519, assinatura de `latest.json` com SHA-256 real do binário e verificação válida (`exit 0`).
   - Adulteração de versão no manifesto rejeitada imediatamente (`exit != 0`).
7. **Encerramento limpo da GUI**: fechamento via `WM_CLOSE` (`CloseMainWindow() = True`) com liberação de sessão, captura, áudio e salvamento atômico de `config.json`.

## 4. Metas Operacionais Baseadas nas Medições

| Indicador | Meta definida (hardware com GPU NVENC/QSV/AMF) | Resultado medido |
|---|---|---|
| CPU em repouso (GUI) | ≤ 1,0% | 0,10% |
| CPU transmitindo 1080p60 (HW) | ≤ 3,0% | 0,62% |
| Latência média de codificação 1080p60 | ≤ 8,0 ms | 4,09 ms |
| Drops de codificação em 1080p60 | 0% | 0% (0 de 288 quadros) |
| Acréscimo de RAM da pipeline de captura/encode | ≤ 100 MB | ~72 MB (1080p60) |

## 5. Como Reproduzir o Benchmark

```powershell
cargo run --release --example verify_and_bench
# Opcionalmente incluindo teste E2E contra um servidor screen-share local:
cargo run --release --example verify_and_bench -- http://127.0.0.1:8787
```
