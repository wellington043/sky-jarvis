# Contribuir com o Sky Jarvis

Use um perfil vazio ao desenvolver e ao capturar imagens. No PowerShell, dentro do projeto, configure um diretório temporário exclusivo para a sessão.

```powershell
$env:SKY_JARVIS_HOME = Join-Path $env:TEMP ("sky-jarvis-" + [guid]::NewGuid())
cargo fmt --all -- --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo build --release --locked
$env:PATH = "$PWD\target\release;$env:PATH"
cargo test --release --locked
```

Os testes automatizados usam dados sintéticos. Para conferir também a integração com o Parakeet e uma voz local em português, execute os exemplos abaixo. O primeiro instala ou verifica o modelo no diretório selecionado. O segundo sintetiza quatro frases em memória e valida o resultado sem tocar som, acessar o microfone ou acionar o Skydive.

```powershell
cargo run --release --locked --example prepare
cargo run --release --locked --example offline
```

## Organização do código

| Arquivo | Responsabilidade |
| --- | --- |
| `src/main.rs`, `src/ui.rs`, `src/paint.rs` | Janela, telas e elementos gráficos |
| `src/engine.rs` | Sessões de treino, teste e escuta, filas e cancelamento |
| `src/audio.rs`, `src/model.rs` | Captura, segmentação, treino acústico, verificação SHA-256 e inferência |
| `src/commands.rs` | Frases de ativação e parada, filtros para leitura |
| `src/skydive.rs` | Identificação do pacote, foco, controles e sessões de áudio |
| `src/reader.rs`, `src/speech.rs` | Captura de janela, OCR, síntese e reprodução |
| `src/settings.rs` | Preferências e perfil de voz locais |

## Capturas da interface

Para gerar uma imagem apenas do painel, use o recurso opcional de captura com um perfil de teste. Os índices de 0 a 3 correspondem às páginas na ordem do menu.

```powershell
$env:SKY_JARVIS_PAGE = "0"
$env:EFRAME_SCREENSHOT_TO = "$PWD\painel.png"
cargo run --release --locked --features screenshot
```

## Antes de enviar uma alteração

- Inclua um teste reproduzível para mudanças nos comandos, no reconhecimento e nos filtros de leitura.
- Preserve o isolamento dos modos de teste e treino. Evite qualquer atalho global que possa chegar a outro aplicativo.
- Confira se os materiais enviados estão livres de gravações, perfis acústicos, credenciais, nomes de dispositivos e conteúdo de conversas.
- Informe a versão do Windows e descreva separadamente o resultado local e o resultado no Skydive. Uma falha de foco pode ocorrer mesmo com a transcrição correta.
