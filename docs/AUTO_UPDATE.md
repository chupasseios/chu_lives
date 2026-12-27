# Atualizações Automáticas via GitHub Actions e GitHub Releases

## 1. Fluxo Ponta a Ponta

1. Um commit é enviado à branch `main` (ou executado manualmente via `workflow_dispatch`).
2. O workflow `.github/workflows/release.yml` executa o job `verify` (`cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --workspace --locked`).
3. Somente após a verificação passar, o job `build-and-release` gera uma versão SemVer única e monotônica (`MAJOR.MINOR.<run_number>` ou `version_override`), grava em `Cargo.toml` e compila `chulives.exe` e `chulives-signer.exe` em modo `--release`.
4. Empacota o instalador Windows NSIS (`CHULIVES-Setup-<ver>-x64.exe`, que suporta atualização silenciosa `/S /LAUNCH` preservando `%APPDATA%\chulives\CHULIVES`) e o pacote portátil (`CHULIVES-Portable-<ver>-x64.zip`).
5. Calcula `SHA256SUMS.txt` e gera `latest.json` assinado criptograficamente com **Ed25519** via `chulives-signer` usando o secret `CHULIVES_UPDATER_PRIVATE_KEY`.
6. Cria o GitHub Release em modo **draft**, sobe todos os artefatos e somente então publica o Release atomicamente (`--draft=false`).
7. Os aplicativos instalados consultam `/releases/latest` (na inicialização, periodicamente e no botão **Verificar atualizações**). Como drafts e commits sem release não aparecem nessa rota, **um push isolado nunca dispara aviso falso de atualização**.

## 2. Separação entre Assinatura do Atualizador e Assinatura de Código do Windows

São dois mecanismos distintos e complementares:

| Camada | Algoritmo / Ferramenta | Onde a chave fica | Proteção garantida |
|---|---|---|---|
| **Assinatura do pacote de atualização** (obrigatória no atualizador) | **Ed25519** (`chulives-signer` + `chulives-updater`) + **SHA-256** | Chave privada em GitHub Secret `CHULIVES_UPDATER_PRIVATE_KEY`; chave pública embutida no binário via GitHub Variable `CHULIVES_UPDATER_PUBLIC_KEY` | Garante que o CHULIVES nunca baixe nem execute um manifesto `latest.json` ou instalador adulterado, mesmo em caso de comprometimento de CDN/mirror ou MITM |
| **Assinatura de código do Windows (Authenticode)** (opcional no CI) | Certificado X.509 Code Signing (`.pfx` / EV / Trusted Signing) via `signtool.exe` com timestamp RFC 3161 | GitHub Secrets `WINDOWS_CERT_BASE64` e `WINDOWS_CERT_PASSWORD` | Elimina alertas do Windows SmartScreen ao executar o instalador e autentica o publicador perante o sistema operacional |

## 3. Configuração Externa Necessária no Repositório GitHub

Para ativar publicações reais no GitHub:

1. Gere o par de chaves Ed25519 localmente (uma única vez):
   ```powershell
   cargo run --bin chulives-signer -- keygen
   ```
2. No repositório GitHub (`Settings > Secrets and variables > Actions`):
   - **Secret** `CHULIVES_UPDATER_PRIVATE_KEY`: cole a chave privada Base64 gerada (nunca commite no repositório).
   - **Variable** `CHULIVES_UPDATER_PUBLIC_KEY`: cole a chave pública Base64 correspondente (será embutida em tempo de compilação no `chulives.exe`).
   - *(Opcional para SmartScreen)* **Secrets** `WINDOWS_CERT_BASE64` (arquivo `.pfx` em Base64) e `WINDOWS_CERT_PASSWORD`.
3. Confirme que `Settings > Actions > General > Workflow permissions` permite `Read and write permissions` (ou o bloco `permissions: contents: write` já declarado no workflow).

## 4. Segurança Durante a Live e Recuperação de Falhas

- **Sem interrupção de transmissão**: se o usuário estiver ao vivo (`is_live == true`), o download pode ser verificado e preparado, mas a instalação entra em `DeferredWhileLive` e só é liberada após encerrar a live.
- **Preservação de configurações**: `config.json` e `secrets.dpapi.json` residem em `%APPDATA%\chulives\CHULIVES\config\`, fora de `%LOCALAPPDATA%\Programs\CHULIVES`, permanecendo intactos durante upgrades e reinstalações.
- **Recuperação**: o download ocorre para `.part`, passa por verificação SHA-256 antes do rename e passa por re-verificação SHA-256 imediatamente antes de executar (defesa contra TOCTOU). Antes de iniciar o instalador, `rollback.json` registra versão/executável anterior; em caso de falha de rede ou assinatura inválida, o arquivo temporário é descartado e o aplicativo instalado permanece íntegro.
