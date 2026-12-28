# Sky Orb

O `sky-orb` é uma biblioteca do Sky Jarvis para Windows. O painel controla a esfera em **Início → Orb flutuante**. A janela tem transparência por pixel e acompanha os limites da região visível da entrada do Skydive sem assumir o foco. O Orb usa o espaço acima da barra quando falta espaço abaixo dela.

Arraste para ajustar a posição relativa. Dê dois cliques para voltar à entrada. No menu do botão direito, altere o tamanho, a transparência ou a rotação. **Ocultar Orb** desmarca o controle no painel.

O Orb flutuante e as esferas em **Início** e **Rotinas** acompanham a narração reproduzida pelo Sky Jarvis. O retorno de áudio do dispositivo fornece um pico de volume por bloco depois da conversão de frequência e do ajuste de volume. O Orb guarda apenas a intensidade e o instante do pico. O sinal expira em até 50 ms e a animação desacelera suavemente. O Orb não consulta o microfone nem as sessões de áudio de outros aplicativos.

As faixas de luz, a esfera translúcida e as partículas são geradas em Rust. O controle **Rotação lenta** permite parar o movimento de repouso da janela flutuante. Para testar com a voz selecionada, clique em **Voz → Ouvir exemplo** no painel.

## Desenvolvimento

A partir da raiz do repositório, execute os testes e gere uma prévia com áudio simulado.

```powershell
cargo test --release --locked -p sky-orb
cargo run --release --locked -p sky-orb --example preview -- "$env:TEMP" --turn --backdrop
```

O último comando gera 60 segundos de animação em `orb.gif`. Para verificar o encaixe em uma sessão interativa, feche o Sky Jarvis e o protótipo separado e deixe a entrada do Skydive visível. O teste mostra e oculta uma esfera temporária sem ativar o microfone.

```powershell
$env:SKY_JARVIS_HOME = Join-Path $env:TEMP ("sky-jarvis-" + [guid]::NewGuid())
cargo test --release --locked -p sky-orb -- --ignored
```
