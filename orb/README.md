# Sky Orb

O `sky-orb` é uma biblioteca do Sky Jarvis para Windows. O painel controla a esfera em **Visão geral → Orb flutuante**. A janela tem transparência por pixel e acompanha os limites da região visível da entrada do Skydive sem assumir o foco. O Orb usa o espaço acima da barra quando falta espaço abaixo dela.

Arraste para ajustar a posição relativa. Dê dois cliques para voltar à entrada. No menu do botão direito, altere o tamanho, a transparência ou a rotação. **Ocultar Orb** desmarca o controle no painel.

O azul reage à entrada de áudio e o rosa à reprodução, que tem prioridade. A animação usa os níveis das sessões dos dois processos. Ela não inicia gravações. **Rotação lenta** completa uma volta por minuto. A transparência inicial do núcleo é de 80%.

## Desenvolvimento

A partir da raiz do repositório, execute os testes e gere uma prévia com áudio simulado.

```powershell
cargo test --release --locked -p sky-orb
cargo run --release --locked -p sky-orb --example preview -- "$env:TEMP" --turn --backdrop
```

O último comando gera `orb.gif` com uma volta de 60 segundos. Para verificar o encaixe em uma sessão interativa, feche o Sky Jarvis e o protótipo separado e deixe a entrada do Skydive visível. O teste mostra e oculta uma esfera temporária sem ativar o microfone.

```powershell
$env:SKY_JARVIS_HOME = Join-Path $env:TEMP ("sky-jarvis-" + [guid]::NewGuid())
cargo test --release --locked -p sky-orb -- --ignored
```
