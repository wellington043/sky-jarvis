# Voz local do Sky Jarvis

O painel e o processo de voz são escritos em Rust. O processo carrega uma biblioteca opcional de inferência em C++ com GGML. A saída é PCM mono de 24 kHz. As três referências são sintéticas e foram desenhadas para o projeto a partir de descrições de voz. Nenhum áudio de usuário ou de um serviço de síntese entrou na criação desses perfis.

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

## Testar sem tocar áudio

Após baixar os pesos em **Voz → Jarvis Offline**, rode os comandos abaixo com o diretório de modelos configurado para a instalação testada. A suíte comum não exige GPU.

```powershell
cargo test --workspace --locked --release
cargo test --release --locked --lib -- qwen::tests::offline_timbres_stream_without_speakers --exact --ignored --nocapture
```

O segundo comando executa os três timbres com frases fictícias, verifica os blocos PCM e a liberação do processo. As medições indicam a chegada das primeiras amostras ao aplicativo. A saída do dispositivo de áudio pode acrescentar latência.
