# Compatibilidade com Versões do Windows

O CHULIVES detecta a versão real do Windows em tempo de execução via `RtlGetVersion` (`ntdll.dll`), sem sofrer mascaramento por shims de compatibilidade.

## Matriz de Versão Mínima por Recurso

| Recurso | Versão mínima do Windows | Build mínimo | Comportamento em builds anteriores |
|---|---|---|---|
| Execução do aplicativo, interface nativa, WebRTC, chat e salas | Windows 10 1803 | `17134` | Não suportado oficialmente |
| Captura nativa de monitor e janela (Windows Graphics Capture + D3D11) | Windows 10 1803 (`CreateFreeThreaded`: 1903) | `17134` / `18362` | Exibe aviso claro ao usuário |
| Ativar / desativar captura do cursor (`IsCursorCaptureEnabled`) | Windows 10 2004 | `19041` | Controle ignorado graciosamente (cursor permanece capturado pelo SO) |
| **Áudio por aplicativo (Modo A)** e **Exclusão de apps (Modo B)** via WASAPI Process Loopback (`VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK`) | **Windows 10 Build 20348 / Windows 11 21H2** | **`20348`** (`22000` no Win11) | Modo A informa indisponibilidade; Modo B faz fallback explícito para WASAPI Endpoint Loopback completo com aviso visível |
| Captura sem borda amarela do WGC (`IsBorderRequired = false`) | Windows 11 21H2 | `22000` | Windows 10 exibe a borda padrão de privacidade do WGC |
| Codificação por hardware (NVENC / Quick Sync / AMF) | Windows 10 1803 + driver GPU atualizado | `17134` | Fallback automático para OpenH264 (software CPU) |
| Armazenamento criptografado de PINs/segredos (Windows DPAPI) | Windows 10 (todas as versões) | `10240` | N/A (nativo em todas as versões) |

## Observações sobre Per-Monitor DPI

O binário chama `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)` no início de `main()` antes de criar a janela ou enumerar monitores, garantindo coordenadas e resoluções físicas exatas em configurações com múltiplos monitores em escalas diferentes (100%, 125%, 150%, 200%).
