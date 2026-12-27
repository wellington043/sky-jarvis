# Contribuir com o Sky Jarvis

Use um perfil vazio ao desenvolver e ao capturar imagens. No PowerShell, dentro do projeto, configure um diretório temporário exclusivo para a sessão.

```powershell
$env:SKY_JARVIS_HOME = Join-Path $env:TEMP ("sky-jarvis-" + [guid]::NewGuid())
cargo fmt --all -- --check
cargo clippy --workspace --release --locked --all-targets -- -D warnings
cargo build --release --locked
$env:PATH = "$PWD\target\release;$env:PATH"
cargo test --workspace --release --locked
```

Os testes automatizados usam dados sintéticos. Para conferir também a integração com o Parakeet e uma voz local em português, execute os exemplos abaixo. O primeiro instala ou verifica o modelo no diretório selecionado. O segundo sintetiza quinze frases em memória e valida o resultado sem tocar som, acessar o microfone ou acionar o Skydive.

```powershell
cargo run --release --locked --example prepare
cargo run --release --locked --example offline
```

O teste abaixo renderiza uma frase neutra em memória e usa o OCR do Windows para confirmar a diferença entre leitura comum e leitura com prefixo. Requer o recurso de reconhecimento de texto do Windows e a fonte Segoe UI.

```powershell
cargo test --release --locked --lib reader::tests::offline_ocr -- --ignored
```

Para testar os serviços públicos e os botões com uma cidade de exemplo, rode os testes opcionais abaixo. Eles consultam Open-Meteo e AwesomeAPI sem abrir o microfone, reproduzir áudio ou usar Fish Audio.

```powershell
cargo test --lib --release --locked queries::tests::live_services -- --ignored
cargo test --bin sky-jarvis --release --locked consultas::tests::button_flow -- --ignored
```

## Organização do código

| Arquivo | Responsabilidade |
| --- | --- |
| `src/main.rs`, `src/ui.rs`, `src/paint.rs` | Janela, telas e elementos gráficos |
| `src/glass.rs`, `src/sky.rs` | Superfícies de vidro, cenário procedural e esfera de voz |
| `src/engine.rs` | Sessões de treino, teste e escuta, filas e cancelamento |
| `src/messages.rs`, `src/messages/windows_feed.rs` | Estados da conversa, identificação das fontes e leitura de novas notificações |
| `src/inbox.rs`, `src/engine/whatsapp.rs` | Interface, simulação, reconhecimento e despacho após confirmação |
| `access/src/reply.rs` | Formato da resposta e verificação do campo do Skydive |
| `src/audio.rs`, `src/model.rs` | Captura, segmentação, treino acústico, verificação SHA-256 e inferência |
| `src/consultas.rs`, `src/queries.rs` | Painel, classificação de frases, clima e cotações |
| `src/turn.rs` | Inatividade e conclusão estimada da resposta |
| `src/commands.rs` | Frases de ativação e parada, filtros para leitura |
| `access/src/skydive.rs` | Identificação do pacote, foco, controles e sessões de áudio |
| `access/src/lib.rs`, `access/src/session.rs` | Níveis de integridade, confirmação do Windows e canal local da sessão |
| `src/permission.rs`, `src/bin/sky-jarvis-access.rs` | Interface de autorização e entrada do auxiliar separado |
| `src/fish_form.rs`, `src/fish.rs` | Credenciais locais protegidas pelo Windows e cliente da Fish Audio |
| `src/reader.rs`, `src/speech.rs` | Captura de janela, OCR, síntese e reprodução |
| `src/news.rs` | Seleção local de manchetes e validação dos links de origem |
| `src/calendar.rs`, `src/calendar_form.rs` | Leitura iCal, recorrências, proteção do endereço e preferências de narração |
| `src/routines.rs`, `src/engine/routine.rs` | Comandos, agendamento, prévia, consultas e narração dos blocos |
| `src/rotinas.rs`, `orb/src/badge.rs` | Editor, apresentação no painel e cartões transparentes do Orb |
| `src/settings.rs` | Preferências e perfil de voz locais |

Para testar o acesso manualmente, abra o Skydive e use **Autorizar acesso** quando o botão aparecer. O parâmetro `--request-skydive-access` solicita a mesma confirmação do Windows na abertura do painel, somente se houver diferença de níveis. Nunca use esse parâmetro na automação de testes. Para abrir diretamente a tela de voz sem solicitar acesso, use `--voice-settings`. Use `--whatsapp` para abrir as opções de mensagens. Para abrir Consultas, use `--queries`. Para abrir Rotinas, use `--routines`. Use `--calendar` para entrar nas configurações de agenda. O parâmetro `--routine-preview` abre a prévia local silenciosa da primeira rotina.

## Capturas da interface

Para gerar uma imagem apenas do painel, use o recurso opcional de captura com um perfil de teste. Os índices de 0 a 6 correspondem às páginas na ordem do menu. WhatsApp fica no índice 5. Use `SKY_JARVIS_MESSAGE=1` para capturar a resposta fictícia. Rotinas está no índice 4. Defina `SKY_JARVIS_PREVIEW=1` para capturar os cartões de exemplo. Acrescente `SKY_JARVIS_AGENDA_DEMO=1` para mostrar a primeira reunião. Use `SKY_JARVIS_CALENDAR=1` sem a prévia para a tela de conexão. O modo de captura desabilita o agendador e o Orb flutuante.

```powershell
$env:SKY_JARVIS_PAGE = "0"
$env:EFRAME_SCREENSHOT_TO = "$PWD\painel.png"
cargo run --release --locked --features screenshot
```

Com o recurso `screenshot`, defina `SKY_JARVIS_SIZE` como `small` ou `large` para conferir os tamanhos 960 × 680 e 1440 × 960. O tamanho inicial é 1120 × 744. Se o Skydive exigir autorização, defina `SKY_JARVIS_DIALOG=1` para incluir o aviso explicativo na captura. Essa opção não solicita elevação. Remova essas variáveis ao terminar e use dados sintéticos para demonstrar o progresso do treino.

## Verificar notificações

Use **Simular mensagem** com a escuta pausada e dados fictícios. Confira as opções de correção e cancelamento e o encerramento da simulação. O botão **Simular** não deve sair do processo. Para validar o acesso do Windows sem examinar textos, execute o teste abaixo. Ele registra apenas os identificadores e horários em memória para formar a linha de base.

```powershell
cargo test --lib --release --locked messages::windows_feed::tests::live_baseline -- --ignored
```

Não automatize envios reais nos testes. Mantenha a confirmação vinculada à mesma notificação e ao mesmo ditado. Verifique que comandos antigos, falhas de narração e confirmações expiradas não autorizam o envio por voz. Nunca inclua conversas reais nas capturas.

## Verificar rotinas

Use `cargo test --workspace --release --locked routine` para testar frases, controles, falhas e bloqueios. O teste `editor_buttons` exercita a interface. Para testar os sete blocos sem reprodução, rode `cargo test --lib --release --locked live_routine_cards -- --ignored` com acesso aos serviços públicos. O teste ignorado `saved_schedule_survives_restart_without_firing_twice` exige que `SKY_JARVIS_HOME` aponte para uma pasta temporária ainda inexistente.

Os testes `calendar::tests` usam eventos fictícios. O teste opcional `news::tests::live_headlines` consulta os três feeds públicos, sem áudio. Para rodá-lo, use `cargo test --lib --release --locked live_headlines -- --ignored`. Nunca use um endereço privado real nas capturas e nos testes automatizados.

## Antes de enviar uma alteração

- Inclua um teste reproduzível para mudanças nos comandos, no reconhecimento e nos filtros de leitura.
- Preserve o isolamento dos modos de teste e treino. Evite qualquer atalho global que possa chegar a outro aplicativo.
- Confira se os materiais enviados estão livres de gravações, perfis acústicos, credenciais, nomes de dispositivos e conteúdo de conversas.
- Informe a versão do Windows e descreva separadamente o resultado local e o resultado no Skydive. Uma falha de foco pode ocorrer mesmo com a transcrição correta.
