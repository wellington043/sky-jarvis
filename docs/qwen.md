# Voz local do Sky Jarvis

O painel e o processo de voz são escritos em Rust. O processo carrega uma biblioteca opcional de inferência em C++ com GGML. A saída é PCM mono de 24 kHz. Os três timbres do repositório (Clássico, Grave e Direto) foram gerados a partir de descrições de voz. O instalador também pode incluir um timbre Jarvis separado.

## Arquivos

| Componente | Origem e licença |
| --- | --- |
| Síntese | [Qwen3-TTS 1.7B Base](https://huggingface.co/Qwen/Qwen3-TTS-12Hz-1.7B-Base) e [VoiceDesign](https://huggingface.co/Qwen/Qwen3-TTS-12Hz-1.7B-VoiceDesign), Apache 2.0 |
| Pesos convertidos | [Serveurperso/Qwen3-TTS-GGUF](https://huggingface.co/Serveurperso/Qwen3-TTS-GGUF/tree/b7ee2e8c7459c3bea99da23e3d178125a7d1713c), Apache 2.0 |
| Biblioteca | [qwentts.cpp](https://github.com/ServeurpersoCom/qwentts.cpp/tree/f7e9ad57e01b2fb6a3f55785d683e09a19cc0153) e [GGML](https://github.com/ServeurpersoCom/ggml/tree/9b044a1dabb929ba14444fab3fdff5ddebe067ee), MIT |
| Perfis | `voices/*.spk` e `voices/*.rvq` com os respectivos textos em `src/bin/sky-jarvis-voice.rs`. Perfis sintéticos distribuídos com o projeto sob MIT. |

O aplicativo baixa os dois arquivos abaixo apenas por solicitação do usuário. Os tamanhos e resumos SHA-256 estão em `src/qwen.rs`. A verificação confere os pesos antes da inicialização do processo. O modelo VoiceDesign é necessário apenas para produzir novos timbres.

- `qwen-talker-1.7b-base-Q8_0.gguf`
- `qwen-tokenizer-12hz-BF16.gguf`

## Timbre opcional do instalador

No [instalador 0.7.1 para Windows x64](https://github.com/wellington043/sky-jarvis/releases/tag/v0.7.1), selecione **Incluir o timbre Jarvis**. Na aba **Voz**, selecione **Jarvis Offline → Jarvis** e baixe o modelo uma vez. O programa lê `jarvis.sjvoice` ao lado do executável e funciona sem chave da Fish Audio. O timbre usa uma referência gerada com a Fish Audio. O arquivo de voz fica fora da árvore de código-fonte e da licença MIT do código.

Se um perfil pessoal já estiver instalado, a instalação preserva o arquivo protegido e o timbre selecionado. O painel agrupa perfis idênticos. Se o timbre escolhido ficar indisponível, restaure-o ou escolha outro.

## Perfil pessoal

Para usar uma referência própria já codificada pelo Qwen3-TTS Base, feche o painel e execute o comando a partir da pasta do aplicativo, na conta do Windows que usará a voz. A importação substitui o perfil pessoal anterior dessa conta.

```powershell
.\sky-jarvis-voice.exe --install-profile "C:\Caminho\Do\Perfil"
```

A pasta precisa conter os quatro arquivos abaixo.

| Arquivo | Conteúdo |
| --- | --- |
| `jarvis.spk` | Vetor com 2048 valores float32 em little-endian |
| `jarvis.rvq` | De 13 a 150 quadros de 80 ms, com 22 bytes por quadro |
| `jarvis.txt` | Transcrição da amostra em uma linha de texto UTF-8 |
| `parametros.json` | Objeto JSON com `seed` inteiro sem sinal de 32 bits, `temp` e `sub_temp` entre 0,1 e 1,5 |

O importador valida os arquivos e grava `personal-voice.dat` na pasta de dados do Sky Jarvis, protegido pela DPAPI do usuário atual. Os originais continuam na pasta de origem. Guarde-os fora do repositório e da pasta de distribuição. A instalação funciona sem o áudio original e sem acesso à Fish Audio.

Ao reabrir, selecione **Voz → Jarvis Offline → Pessoal** e clique em **Ouvir exemplo**. Se a referência for idêntica à do instalador, escolha **Jarvis**.

## Compilar para Windows x64

Use Rust estável, Git, CMake, Ninja, um compilador C++17 e o Vulkan SDK com glslc e SPIRV-Headers. Execute os comandos na raiz do projeto com o ambiente de compilação configurado. O painel funciona também sem o motor opcional.

```powershell
cargo build --release --locked
$src = Join-Path $PWD 'target/qwentts-src'
$build = Join-Path $PWD 'target/qwentts-build'
git clone https://github.com/ServeurpersoCom/qwentts.cpp.git $src
git -C $src checkout --detach f7e9ad57e01b2fb6a3f55785d683e09a19cc0153
git -C $src submodule update --init --recursive
cmake -S $src -B $build -G Ninja -DCMAKE_BUILD_TYPE=Release -DGGML_OPENMP=OFF -DGGML_NATIVE=OFF -DGGML_VULKAN=ON -DBUILD_SHARED_LIBS=OFF -DQWEN_SHARED=ON -DGGML_BUILD_EXAMPLES=OFF -DGGML_BUILD_TESTS=OFF
cmake --build $build --target qwen --parallel 4
$dll = Get-ChildItem -LiteralPath $build -File | Where-Object { $_.Name -in 'qwen.dll','libqwen.dll' } | Select-Object -First 1
if (!$dll) { throw 'Biblioteca ausente' }
Copy-Item -LiteralPath $dll.FullName -Destination 'target/release/sky-qwen.dll'
```

O pacote local foi compilado com LLVM-MinGW e o runtime C++ estático (`-DCMAKE_SHARED_LINKER_FLAGS=-static`). Se usar um runtime dinâmico, verifique as dependências na máquina de destino. A biblioteca precisa corresponder à revisão indicada e à ABI 6. Uma atualização exige revisar a disposição das estruturas de `src/qwen.h` antes de mudar a verificação da revisão no auxiliar.

Distribua a DLL com `sky-jarvis-voice.exe` e o painel na mesma pasta. Inclua os avisos e licenças das bibliotecas. Os pesos são instalados separadamente.

## Gerar o instalador

Prepare uma pasta limpa com `Sky Jarvis.exe`, os dois auxiliares, as DLLs e os avisos em `notices`. Consulte a lista de arquivos em `installer/SkyJarvis.iss`. Na raiz do projeto, execute o compilador do Inno Setup 6 com o caminho absoluto da pasta.

```powershell
$pacote = (Resolve-Path '.\dist\Sky Jarvis').Path
ISCC.exe "/DPayloadDir=$pacote" /DAppVersion=0.7.1 .\installer\SkyJarvis.iss
```

Para incluir um timbre autorizado para distribuição, use uma pasta de origem com os quatro arquivos descritos em **Perfil pessoal**. O comando abaixo lê apenas essa pasta e cria `jarvis.sjvoice` na pasta de destino. O arquivo contém os dados reutilizáveis da voz em formato aberto. Quem tiver o instalador poderá extraí-los mesmo sem selecionar o timbre. Mantenha as referências e o pacote fora do Git.

```powershell
& "$pacote\sky-jarvis-voice.exe" --package-profile 'C:\Caminho\Da\Referencia' $pacote
if ($LASTEXITCODE) { throw 'Falha ao criar o pacote de voz' }
ISCC.exe "/DPayloadDir=$pacote" /DAppVersion=0.7.1 /DWithJarvis .\installer\SkyJarvis.iss
```

O empacotador recusa sobrescrever uma voz existente. Use uma pasta de destino nova para outra referência. A compilação sem `/DWithJarvis` exclui o timbre opcional mesmo se o arquivo estiver presente.

## Testar sem tocar áudio

Após baixar os pesos em **Voz → Jarvis Offline**, rode os comandos abaixo com o diretório de modelos configurado para a instalação testada. A suíte comum não exige GPU.

```powershell
cargo test --workspace --locked --release
cargo test --release --locked --lib -- qwen::tests::offline_timbres_stream_without_speakers --exact --ignored --nocapture
cargo test --release --locked --lib -- qwen::tests::startup_preload_reuses_the_process_and_does_not_leak_audio --exact --ignored --nocapture
```

O segundo comando executa os três timbres com frases fictícias, verifica os blocos PCM e a liberação do processo. O terceiro mede o carregamento em segundo plano e o início da primeira frase com o mesmo processo. Ele usa o perfil pessoal quando disponível. As medições indicam a chegada das primeiras amostras ao aplicativo. A saída do dispositivo de áudio pode acrescentar latência.
