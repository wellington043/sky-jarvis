# Sky Jarvis

Controle o **Skydive no Windows** por voz. Diga **“Jarvis”** ou **“Ei, Jarvis”** para ativar o microfone do Skydive enquanto usa outro aplicativo. Diga **“Parar”** para silenciar o Skydive. O Sky Jarvis continua aguardando a próxima chamada.

**[Baixar Sky Jarvis 0.7.1 para Windows x64](https://github.com/wellington043/sky-jarvis/releases/download/v0.7.1/Sky-Jarvis-0.7.1-Windows-x64-Setup.exe)** · [Notas da versão](https://github.com/wellington043/sky-jarvis/releases/tag/v0.7.1) · [SHA-256](https://github.com/wellington043/sky-jarvis/releases/download/v0.7.1/Sky-Jarvis-0.7.1-Windows-x64-Setup.exe.sha256)

O **Jarvis Offline** narra respostas e rotinas em português do Brasil no próprio computador. A versão 0.7.1 inclui o timbre opcional Jarvis no instalador, um [Orb que acompanha a fala](#orb-flutuante) e o [resumo de tecnologia do g1](#tecnologia) com uma única apresentação da fonte.

![Sky Jarvis 0.7.1 com o Orb, o botão Iniciar escuta e o controle Silenciar Skydive](docs/painel.png)

## Instalar no Windows

1. Feche o Sky Jarvis se ele já estiver aberto. Baixe o arquivo `Sky-Jarvis-0.7.1-Windows-x64-Setup.exe` em [Releases](https://github.com/wellington043/sky-jarvis/releases/tag/v0.7.1). Os arquivos **Source code** contêm o código para desenvolvedores.
2. Execute o instalador na conta do Windows que usará o painel. Mantenha **Incluir o timbre Jarvis** marcado para disponibilizar essa voz. As preferências salvas e o treino da conta são preservados.
3. Para ouvir a voz, abra **Voz → Jarvis Offline → Jarvis**, clique em **Baixar modelo** se necessário e depois em **Ouvir exemplo**. A síntese funciona sem chave da Fish Audio.
4. Para chamar o assistente pelo microfone, abra **Início**, baixe o modelo de reconhecimento e clique em **Iniciar escuta**. Consulte os [primeiros passos](#primeiros-passos) para testar a chamada e configurar o Skydive.

O instalador não baixa os modelos automaticamente. Escolha no painel os recursos que deseja usar.

| Recurso | Onde baixar | Download inicial |
| --- | --- | --- |
| Chamadas e comandos de voz com Parakeet TDT v3 | **Início** | 640 MiB |
| Narração local com Qwen3-TTS 1.7B | **Voz → Jarvis Offline** | 2,44 GB para todos os timbres |

O instalador ainda não tem assinatura digital. Para conferir a integridade, compare o resultado do PowerShell com o [SHA-256 publicado](https://github.com/wellington043/sky-jarvis/releases/download/v0.7.1/Sky-Jarvis-0.7.1-Windows-x64-Setup.exe.sha256). Execute o comando na pasta do download.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath '.\Sky-Jarvis-0.7.1-Windows-x64-Setup.exe'
```

[Configurar a leitura](#voz-e-leitura) · [Criar a rotina Bom dia](#rotinas-e-protocolo-de-bom-dia) · [Configurar o WhatsApp](#whatsapp-e-respostas-por-voz) · [Compilar o projeto](#compilar-e-abrir)

## Usar o painel

Na barra superior, clique em uma aba, arraste a seleção ou use **Tab** e as setas. Em **Início**, a esfera reage apenas à voz reproduzida pelo Sky Jarvis. **Pausar escuta** interrompe o reconhecimento local e a leitura. Para fechar apenas o microfone do Skydive, use **Silenciar Skydive**.

Você pode consultar **Voz** e **Ajustes** enquanto a escuta está ativa. Para editar essas opções, clique em **Pausar escuta** no topo. Volte a **Início** para reiniciar a escuta.

A interface usa uma implementação própria em Rust e egui inspirada nos [componentes do Liquid Glass UI](https://liquidglass.onemorethink.dev/docs). O cenário é gerado localmente. O efeito de vidro usa a textura desse cenário, sem capturar o desktop.

## WhatsApp e respostas por voz

Na aba **WhatsApp**, marque **Ler notificações do WhatsApp**, escolha as origens e clique em **Iniciar escuta**. Se aparecer **Permitir notificações**, autorize a leitura do Windows. Para usar o Skydive como administrador, veja também [Permissão para controlar o Skydive](#permissão-para-controlar-o-skydive).

![Controles de leitura de notificações e exemplo de resposta por voz](docs/whatsapp.png)

O monitor acompanha **novas** notificações do Windows. É preciso ativar as prévias com nome e mensagem. Não há busca de histórico ou de conversas no WhatsApp.

| Origem | Quando funciona |
| --- | --- |
| WhatsApp Desktop | O aplicativo da Microsoft Store entrega uma notificação identificada. |
| WhatsApp Beta | O pacote Beta entrega uma notificação identificada. |
| WhatsApp Web | Chrome ou Edge envia ao Windows uma notificação com a origem exata `web.whatsapp.com` no campo de atribuição. Se o navegador ocultar essa origem, o aviso é ignorado. |

Com **Perguntar antes de ler**, o Jarvis anuncia o nome e aguarda **“ler”** ou **“ignorar”**. Desmarque a opção para ouvir o texto diretamente. O horário silencioso e o microfone ativo do Skydive suspendem novos avisos. O painel filtra notificações repetidas com nome e texto iguais por 90 segundos.

1. Após a leitura, diga **“Responda dizendo que não vou poder ir hoje”**. Também é possível dizer **“responder”** e ditar a frase em seguida.
2. Aguarde o Jarvis repetir o destinatário, a origem e a frase. Se precisar, diga **“corrigir”**, **“repetir”** ou **“cancelar”**.
3. Diga **“confirmar envio”** em uma fala separada ou clique em **Confirmar envio**. A confirmação por voz vale por 25 segundos após a narração. Um “sim” pode iniciar a leitura ou o ditado, mas nunca autoriza o envio.

![Simulação do pedido de confirmação com dados fictícios](docs/resposta.png)

**Simular mensagem** usa uma conversa fictícia, sem narração, acesso ao WhatsApp ou envio. Com a escuta pausada, use os botões. Com a escuta ativa, também é possível testar as frases pelo microfone.

### Quem envia a resposta

O Sky Jarvis confere a notificação original e solicita ao [Skydive](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows) que envie a frase literal uma vez, na mesma versão do WhatsApp, em uma conversa individual com o nome exato. O pedido inclui o nome, a origem e a resposta. O painel não inclui o texto recebido na instrução. O Skydive pode ver a conversa ao operar o aplicativo e pedir suas próprias permissões.

O nome exibido **não é um identificador único**. Use com contatos que você reconhece. O painel recusa formatos ambíguos de grupo e orienta o Skydive a parar se houver nomes repetidos, contas incertas ou novas mensagens. A automação é experimental. **Pedido encaminhado** indica que o campo do Skydive foi esvaziado após a tentativa. Confira o resultado no WhatsApp antes de repetir. O Jarvis não reenvia automaticamente.

O campo precisa estar vazio e o microfone do Skydive, desligado. Se o aviso sumir, mudar ou expirar antes da confirmação, descarte o rascunho. Diga **“cancelar”** para abandonar a resposta. **“Parar”** continua silenciando o Skydive.

### Privacidade das notificações

Em perfis novos, o monitor e a narração online de mensagens vêm desligados. A [permissão do Windows](https://learn.microsoft.com/en-us/windows/apps/design/shell/tiles-and-notifications/notification-listener) dá acesso a notificações de vários aplicativos. O painel filtra o identificador do aplicativo antes de interpretar o conteúdo. Para navegadores autorizados, confere também a origem do site. O Jarvis não grava notificações e rascunhos em disco.

Se você habilitar **Permitir leitura com a Fish Audio** e escolher essa voz na aba **Voz**, o serviço recebe o que for narrado, inclusive nomes, mensagens e respostas ditadas. As opções Windows e Jarvis Offline mantêm a narração no computador. Os filtros tentam bloquear senhas, códigos e avisos financeiros, mas podem errar. A confirmação por voz reconhece a frase e não autentica a identidade de quem falou. Pause a escuta em ambientes compartilhados.

## Rotinas e protocolo de bom dia

Com a escuta local ativa, diga **“Bom dia, Jarvis”** ou **“Jarvis, bom dia”** em uma única frase. O Sky Jarvis apresenta uma saudação de acordo com a hora, a data e a hora locais, a previsão de hoje, o dólar, até três manchetes do g1 Tecnologia e os compromissos restantes do dia. A rotina funciona com o Skydive fechado. Para ver os cartões junto à entrada, abra o Skydive e ative o **Orb flutuante** em **Início**.

![Editor de rotinas com frase, tratamento, narração, horário e sequência de blocos](docs/rotinas.png)

1. Em **Consultas**, escolha a cidade para a previsão. Em **Voz**, escolha o serviço de narração.
2. Em **Rotinas**, edite **Bom dia** ou clique em **Nova**. Informe a frase sem o nome de chamada. Deixe o tratamento vazio para omiti-lo.
3. Ative os blocos desejados e use as setas para ordenar. Também estão disponíveis a previsão de amanhã, o euro e o bitcoin.
4. Use **Prévia** para testar os cartões com exemplos, sem rede, microfone ou áudio. **Executar** usa a configuração em edição e consulta os serviços necessários. Se a narração estiver ativa, usa a voz selecionada. A Fish Audio recebe o texto que narra e pode consumir créditos. A agenda tem uma permissão própria.
5. Clique em **Salvar** para aplicar à chamada por voz e ao agendamento. Para excluir uma rotina, selecione-a e confirme a exclusão. O editor mantém pelo menos uma rotina.

![Prévia silenciosa do cartão de tecnologia com uma manchete fictícia e o resumo da sequência](docs/resumo.png)

**Pular**, **Repetir** e **Encerrar** controlam a apresentação. Com a escuta local ativa, também é possível dizer “Pular”, “Repetir” ou “Encerrar resumo”. “Parar” continua reservado ao microfone do Skydive. Depois da apresentação, clique em qualquer item exibido no resumo para rever os detalhes sem repetir o áudio. Se faltar uma consulta, o respectivo cartão indica o problema e a rotina segue.

Com a Fish Audio, o Sky Jarvis consulta as fontes em paralelo e aguarda até 12 segundos pelos dados. Reúne o texto autorizado de todos os cartões em uma única solicitação de voz. O início depende tanto das fontes quanto da espera pelo primeiro áudio da Fish Audio. O rodapé mostra essa espera em segundos. A reprodução começa assim que chega áudio suficiente. **Pular** e **Repetir** usam trechos dessa mesma gravação em memória. Se você encerrar a apresentação, a Fish Audio pode já ter recebido todo o texto.

O painel e o Orb mudam de cartão conforme a reprodução alcança as [marcações de tempo da Fish Audio](https://docs.fish.audio/api-reference/endpoint/openapi-v1/text-to-speech-stream-with-timestamps). Pausas por falta de áudio também pausam o avanço. Se faltarem marcações, o Sky Jarvis estima os tempos pelo número de palavras e pela duração disponível. Os cartões sem fala ficam visíveis por alguns segundos. A agenda configurada para voz local continua a ser lida pelo Windows, na ordem escolhida.

Um resumo completo pode ser reutilizado por até 20 minutos na memória desta sessão, se o texto, a chave e o ID de voz forem os mesmos. O limite é de 24 áudios ou 12 MiB. Resumos com narração online da agenda, mensagens do WhatsApp e respostas do Skydive ficam fora desse cache.

**Agendar rotina** vem desligado. Ao ativar, selecione os dias de segunda a domingo e o horário local no formato de 24 horas. Mantenha o computador ligado e o painel aberto. A escuta pode ficar pausada. O agendamento não acorda o computador, não recupera horários perdidos e não interrompe outra rotina, treino, teste ou leitura em andamento. O aplicativo registra a data e o minuto de cada disparo para evitar repetição ao reiniciar.

As frases, o tratamento e a programação ficam em `routines.json` na pasta local das preferências. O controle de horários fica em `routine-times.json`. Não publique esses arquivos. O resumo da sessão fica em memória.

### Tecnologia

O bloco **g1 Tecnologia** consulta exclusivamente o [feed de tecnologia do g1](https://g1.globo.com/rss/g1/tecnologia/). A rotina seleciona até três manchetes das últimas 72 horas pela posição no feed e pela hora de publicação. Filtra ofertas e evita títulos repetidos ou muito parecidos.

A narração anuncia o g1 Tecnologia uma vez no começo do bloco. Cada cartão traz uma manchete, o veículo, a data e a hora. Use **Abrir notícia na fonte** para abrir o artigo no navegador. Durante a apresentação, **Pular** avança uma notícia. Ao terminar, as setas na coluna **Resumo** permitem percorrer as páginas. A prévia usa exemplos fictícios sem links.

Se houver apenas uma ou duas manchetes válidas, a rotina apresenta só as disponíveis. Se o g1 estiver indisponível ou não houver notícias recentes, o cartão avisa e a rotina segue com os outros blocos. A seleção completa pode ficar dez minutos na memória.

### Google Agenda

![Configuração da agenda de leitura e da permissão de voz](docs/agenda.png)

1. Abra **Rotinas → Conectar agenda → Abrir Google Agenda**.
2. Em **Configurações das minhas agendas**, escolha a agenda e entre em **Integrar agenda**. Copie o **Endereço secreto no formato iCal**. Esse endereço dá acesso de leitura à agenda. Mantenha-o privado. Algumas organizações limitam esse recurso. Consulte a [ajuda do Google Agenda](https://support.google.com/calendar/answer/37648?hl=pt-BR).
3. Cole o endereço no campo protegido do Sky Jarvis. Clique em **Salvar e testar**. A verificação informa a quantidade de compromissos restantes, sem reproduzir áudio. O aplicativo só substitui uma conexão salva depois de validar a nova.
4. Em **Voltar às rotinas**, confira se **Google Agenda** e **g1 Tecnologia** estão ativos em **Bom dia**. Rotinas personalizadas salvas antes da 0.5.0 conservam seus blocos. Ative os novos e clique em **Salvar**.

A integração lê uma agenda. O Google fornece um arquivo iCal que pode conter eventos de outras datas e campos adicionais. O Sky Jarvis processa o arquivo em memória e mostra os compromissos restantes no dia local do Windows. Primeiro vêm os próximos horários, depois eventos em andamento e de dia inteiro. O resumo sinaliza sobreposições e considera repetições, cancelamentos e alterações de horário. Uma falha de leitura gera um aviso separado de uma agenda livre.

![Cartão de compromisso com dados de exemplo](docs/compromissos.png)

O endereço é protegido pelo Windows em `calendar.dat`. Em **Gerenciar agenda**, use **Desconectar** para removê-lo. Para invalidar um endereço exposto, redefina-o também no Google. Eventos privados e confidenciais aparecem como **Compromisso privado**. O título, a descrição e os participantes desses eventos ficam fora da narração.

A agenda usa a voz do Windows por padrão ou o Jarvis Offline quando selecionado. Para usar a Fish Audio, escolha-a em **Voz** e habilite **Permitir horários e títulos na Fish Audio** nas opções da agenda. Nesse caso, a Fish Audio recebe o texto narrado, incluindo horários e títulos permitidos. O endereço iCal, as notas, os convidados e os campos de localização ficam fora da narração. Para manter apenas os cartões de agenda, desligue **Narrar compromissos**.

## Consultas diretas

![Clima, cotações e comportamento do microfone na aba Consultas](docs/consultas.png)

Em **Consultas**, digite o nome de um município do Brasil, clique em **Buscar** e confirme a cidade e o estado. A previsão de hoje aparece após a seleção. Para trocar de município ou alterar os controles de voz, pause a escuta. Os botões **Hoje**, **Amanhã**, **Dólar**, **Euro** e **Bitcoin** funcionam sem iniciar o reconhecimento de voz ou autorizar o controle do Skydive. Clique em **Ouvir** para reproduzir o resultado com a voz configurada.

Com a escuta local ativa, diga a chamada e a pergunta na mesma frase. Uma pausa longa após a chamada abre o Skydive. As consultas reconhecidas diretamente dispensam a abertura do navegador e do Skydive. Se o microfone do próprio Skydive já estiver ativo, ele também poderá ouvir o que for dito.

| Diga | Resposta |
| --- | --- |
| “Jarvis, como está o tempo hoje?” | Temperatura, condições atuais, mínima, máxima e chance de chuva |
| “Jarvis, vai chover amanhã?” | Previsão para o dia seguinte na cidade salva |
| “Jarvis, quanto está o dólar?” | Última cotação de compra em reais com data e hora |
| “Jarvis, cotação do euro” ou “Jarvis, quanto vale o bitcoin?” | Cotação de compra do ativo escolhido em reais |

O interruptor **Responder por voz** controla a reprodução automática para perguntas feitas por voz. Os resultados ficam na aba **Consultas**. A leitura do texto do Skydive tem um controle separado em **Voz**. Se a voz selecionada for da Fish Audio, o texto lido é enviado ao serviço e pode consumir créditos. **Testar chamada** reconhece a intenção sem consultar os serviços.

O [Open-Meteo](https://open-meteo.com/en/docs) recebe o nome do município na busca e as coordenadas na previsão. A [AwesomeAPI](https://docs.awesomeapi.com.br/api-de-moedas) recebe os pares de moedas. Esses serviços não recebem o áudio ou a transcrição. O painel reutiliza as previsões por até 15 minutos e as cotações por até um minuto nas consultas por voz. Os botões solicitam uma nova consulta. O horário exibido é o informado pelo provedor e pode corresponder a uma data anterior.

## Microfone do Skydive

Em **Consultas**, escolha o comportamento após uma resposta. O encerramento automático vale para o microfone aberto pelo Sky Jarvis. O microfone aberto manualmente continua sob seu controle.

| Opção | Comportamento |
| --- | --- |
| **Silenciar** | Padrão. Aguarda o fim da fila de leitura e um intervalo de estabilidade de cerca de dois segundos. |
| **Só se perguntar** | Se o último trecho terminar em interrogação, aguarda uma nova fala até o limite de inatividade. |
| **Sempre ouvir** | Mantém o microfone do Skydive ligado até uma parada manual. |

O **Tempo sem atividade** pode ser ajustado de 5 a 90 segundos e começa em 15 segundos. A conclusão é estimada a partir dos trechos lidos por OCR e da reprodução. Uma pausa longa entre trechos pode antecipar o silêncio. Com leitura desativada, sem resposta legível ou com texto bloqueado pelo filtro, os dois modos automáticos usam o tempo de inatividade. O ruído ambiente pode adiar o silêncio.

A ação silencia o microfone do Skydive sem pressionar o botão de encerrar a tarefa. A escuta local continua disponível para a próxima chamada. O painel sinaliza falhas no controle do microfone.

## Orb flutuante

Em **Início**, **Orb flutuante** vem ligado. A esfera acompanha a barra de entrada do Skydive, mesmo com o painel do Sky Jarvis minimizado. Quando a barra desaparece, a esfera se oculta até a entrada voltar. Você pode desligar o Orb sem interromper a escuta ou a leitura. O painel lembra sua escolha.

Arraste a esfera para ajustar a posição e dê dois cliques para centralizá-la novamente. Com o botão direito, ajuste o tamanho, a transparência e a rotação. Para ver a reação à voz, abra **Voz → Ouvir exemplo**. A demonstração usa a voz selecionada. Se escolher a Fish Audio, o serviço poderá contabilizar o uso.

O Orb já faz parte do Sky Jarvis. Se usava o protótipo separado, feche o **Sky Orb.exe** antes de abrir o painel atualizado. Os ajustes visuais anteriores são aproveitados. A posição inicial passa a ser relativa à entrada do Skydive.

## Compilar e abrir

Use Windows 11 x64, [Rust estável](https://rustup.rs/) com o alvo padrão MSVC e as ferramentas de compilação do Visual Studio para desenvolvimento em C++ com o Windows SDK. A primeira compilação baixa as dependências e os binários nativos do sherpa-onnx.

```powershell
git clone https://github.com/wellington043/sky-jarvis.git
cd sky-jarvis
cargo build --release --locked
.\target\release\sky-jarvis.exe
```

Para incluir o Jarvis Offline, [compile também a biblioteca nativa](docs/qwen.md).

Ao copiar o executável, mantenha ao lado dele o auxiliar `sky-jarvis-access.exe` e as DLLs de sherpa-onnx e ONNX Runtime geradas na mesma pasta. Usar outra versão do runtime pode impedir a inicialização.

## Primeiros passos

1. Em **Início**, clique em **Baixar modelo**. O download de aproximadamente 640 MiB ocorre uma vez. Em **Ajustes**, você pode verificar e reparar os arquivos.
2. Escolha o microfone em **Ajustes**. Para usar o padrão do sistema, deixe a opção inicial. Se a voz baixa não for detectada, reduza o limiar. [Veja a tela de ajustes](docs/ajustes.png).
3. Clique em **Testar chamada**, espere a indicação para falar e diga “Ei, Jarvis”. O resultado mostra a transcrição e o tempo de reconhecimento. O teste funciona sem o Skydive aberto.
4. Se quiser personalizar a chamada, use **Treino**. O treino é opcional.
5. Para controlar o Skydive, abra-o no Windows e clique em **Iniciar escuta**. Minimize o painel para usar outro aplicativo. Diga a chamada, faça uma pausa e aguarde a confirmação do microfone antes de ditar a tarefa.

| Comando ou botão | Efeito |
| --- | --- |
| “Jarvis” ou “Ei, Jarvis” | Tenta abrir ou focar o Skydive e iniciar a entrada de voz. |
| “Parar”, “Chega Jarvis” ou “Encerrar Jarvis” | Solicita que o Skydive pare de ouvir. A escuta local continua ativa. |
| **Silenciar Skydive** | Faz o mesmo pedido sem precisar falar. |
| **Pausar escuta** | Interrompe a escuta local e a leitura automática. O microfone do Skydive é independente. |

O nome de ativação é configurável. Ao escolher “Luna”, por exemplo, diga “Ei, Luna” ou “Chega Luna”. Use a frase sozinha para evitar ambiguidades. **O Skydive pode ouvir o comando de parada antes de ficar em silêncio.** Use o botão se precisar evitar isso.

## Permissão para controlar o Skydive

Se o Skydive estiver em um nível de integridade mais alto, o Windows pode impedir o acesso aos controles da janela mesmo com a permissão de microfone ativada. O Sky Jarvis compara os níveis dos dois processos e mostra **Autorizar acesso** em **Início** quando detecta essa diferença.

![Diálogo de autorização do auxiliar do Skydive](docs/acesso.png)

1. Clique em **Autorizar acesso** e leia a explicação.
2. Clique em **Solicitar ao Windows**. Confira o nome e a origem de `sky-jarvis-access.exe` na confirmação do sistema. Autorize somente uma cópia de confiança.
3. Aguarde o resultado no rodapé. A verificação consulta os controles sem ligar o microfone nem repetir comandos anteriores. No modo compacto, o auxiliar consegue identificar o botão de expansão antes de ter acesso ao campo de texto.
4. Quando quiser falar, inicie a escuta e diga a chamada de novo.

Só o auxiliar pede elevação. Ele usa uma conexão local exclusiva com o painel e pode ativar ou silenciar a voz e encaminhar pedidos de resposta ao WhatsApp após a confirmação no painel ou por voz. Ele verifica a janela do Skydive antes de agir. O painel mantém as preferências, a chave da Fish Audio e o reconhecimento de voz no processo normal.

Use **Encerrar acesso** para desconectar o auxiliar. Ele também termina quando o painel fecha. Não há serviço instalado nem autorização permanente. Se cancelar a solicitação, o treino e o teste local continuam disponíveis.

Quando os níveis são iguais, o aplicativo não solicita elevação. Se a entrada não estiver disponível, expanda o painel do Skydive. Se houver uma falha de foco, restaure a janela e tente de novo.

## Perfil de voz

![Progresso do treino de voz e teste local no painel](docs/treino.png)

Grave cinco amostras da chamada em ritmos, volumes e entonações diferentes. O progresso é salvo a cada amostra. Use **Desfazer última** para repetir uma gravação ou **Apagar perfil** para excluir o treino local.

O perfil guarda características espectrais e compara sequências acústicas com alinhamento temporal dinâmico (DTW). Para falas curtas, duas amostras semelhantes podem complementar o reconhecimento de texto. O Parakeet mantém os pesos originais. O perfil não autentica quem está falando. Há um perfil salvo por instalação. Gravar com um novo nome substitui o anterior.

## Voz e leitura

A voz padrão usa o sintetizador do Windows com preferência por português do Brasil. Selecione uma voz instalada, ajuste o ritmo e o volume e clique em **Ouvir exemplo**.

A leitura automática vem desligada. Ao habilitá-la, o aplicativo usa a captura de janela e o OCR do Windows para procurar texto na camada de respostas do Skydive. Com **Exigir o prefixo “Voz:”** marcado, só as respostas que começam com `Voz:` são encaminhadas para síntese. Desmarque essa opção para ler respostas comuns. Com Fish Audio, essa escolha permite enviar ao provedor o texto das respostas que passam pelo filtro local. O reconhecimento visual pode errar, omitir trechos e repetir texto. O filtro de informações sensíveis é parcial.

A leitura funciona durante a escuta ativa. Confira o cartão **Voz** em **Início** se uma resposta ficar em silêncio. Ele mostra se a leitura está pausada, se a janela ou o texto ainda não foram detectados e se faltou o prefixo ou houve bloqueio por conteúdo sensível. Para verificar a voz separadamente, use **Ouvir exemplo**.

### Jarvis Offline

![Aba Voz com o timbre Jarvis selecionado entre quatro opções e o carregamento em memória ativado](docs/jarvis-offline.png)

1. Abra **Voz** e escolha **Jarvis Offline**. Se o painel estiver bloqueado, pause a escuta antes de editar.
2. Clique em **Baixar modelo**. A primeira instalação transfere cerca de 2,44 GB do Hugging Face. **Verificar** confere os arquivos por SHA-256 e baixa novamente os que estiverem ausentes ou corrompidos.
3. Selecione **Clássico**, **Grave**, **Direto** ou **Jarvis** (opcional) e clique em **Ouvir exemplo**. Se o timbre Jarvis não aparecer, execute a edição do instalador que o inclui e marque a opção correspondente. Um [perfil pessoal instalado](docs/qwen.md#perfil-pessoal) aparece como **Pessoal**. Se for idêntico ao Jarvis do pacote, aparece uma única opção **Jarvis**. O painel salva o timbre e o volume automaticamente.
4. Com **Manter na memória** ligado, o Sky Jarvis prepara a voz em segundo plano ao abrir o painel ou selecionar o Jarvis Offline. O teste de inicialização é local e silencioso. A aba **Voz** mostra **Jarvis Offline pronto** quando o modelo já pode responder. Se uma resposta chegar antes, ela aguarda o fim do carregamento.

Desligue **Manter na memória** para carregar o modelo só na hora da leitura e liberar a memória da GPU depois de cada síntese. Interromper uma geração em andamento também pode descarregar o modelo.

A síntese usa [Qwen3-TTS 1.7B Base](https://huggingface.co/Qwen/Qwen3-TTS-12Hz-1.7B-Base) em Q8 e o decodificador de 12 Hz em BF16. A seleção vale para as respostas do Skydive, consultas, rotina, agenda e notificações com narração habilitada. Os cartões da rotina acompanham a reprodução de cada trecho. A voz local funciona sem chave ou conexão depois do download. O Skydive e as consultas a fontes externas ainda dependem dos respectivos serviços.

O processo local `sky-jarvis-voice.exe` recebe o texto por um canal privado e devolve áudio mono de 24 kHz em blocos. Falhas de síntese são sinalizadas no painel. O aplicativo só volta a usar a Fish Audio se você a selecionar. A chave salva é preservada.

Os modelos ficam em `%LOCALAPPDATA%\SkyJarvis\community\models\qwen3-tts`. A pasta do aplicativo deve incluir `sky-jarvis-voice.exe` e `sky-qwen.dll`. O modelo foi testado no Windows x64 com GPU NVIDIA e Vulkan. Para a compilação a partir do código-fonte, veja [Motor de voz e licenças](docs/qwen.md).

### Fish Audio (opcional)

1. Em **Voz**, selecione **Fish Audio**.
2. Cole a chave em **Chave da API** sem o prefixo `Bearer`. O campo oculta o que você digita.
3. Para manter uma voz específica, informe o **ID da voz**. Se deixar em branco, a voz pode variar. Use uma voz que tenha autorização para utilizar.
4. Clique em **Salvar**. Use **Ouvir exemplo** para testar a síntese. Salvar não faz uma chamada à API.

![Configuração da Fish Audio com os campos vazios](docs/fish-audio.png)

O Windows protege a chave e o ID da voz com DPAPI no arquivo local `fish.dat`. Você pode trocar a chave, alterar apenas o ID da voz ou usar **Remover chave** para apagar ambos. Para manter a chave já salva, deixe o campo da chave vazio ao atualizar o ID.

A configuração do painel tem prioridade sobre as variáveis de ambiente `FISH_AUDIO_API_KEY` e `FISH_AUDIO_VOICE_ID`. Se remover a configuração do painel, as variáveis voltam a valer. Para usar a síntese local, selecione **Windows** ou **Jarvis Offline**.

A síntese online envia ao provedor o texto a ser lido, inclusive a frase de exemplo. Pode haver cobrança. O aplicativo informa falhas e mantém o provedor selecionado.

### Se a Fish Audio demorar ou falhar

Para a síntese, o Sky Jarvis usa [S3 Pro Free](https://docs.fish.audio/developer-guide/models-pricing/models/s3-pro). O tempo até o primeiro áudio pode variar. Se o painel indicar **403** com `tts:write`, habilite a [permissão de síntese](https://docs.fish.audio/cli/tts) na chave da equipe certa. Se tiver criado outra chave, salve-a em **Voz**. Um erro de tempo esgotado indica que o áudio não chegou dentro do prazo.

Nas rotinas, a espera por leitura da rede é de até 22 segundos. Se a transmissão falhar, os cartões continuam disponíveis e o Jarvis evita reenviar o resumo automaticamente.

Nas demais leituras, o cartão **Voz** e o rodapé mostram o tempo de espera, a segunda tentativa e o início da reprodução. Se ocorrer uma falha temporária antes de chegar a primeira amostra de áudio, o aplicativo tenta mais uma vez com a mesma voz. O limite de espera por leitura de rede é de 7 segundos na primeira tentativa e de 9 segundos na segunda. A conexão e a reprodução levam tempo adicional. O serviço pode contabilizar cada requisição.

Se a transmissão cair depois de começar, o Sky Jarvis evita repetir a frase automaticamente. Uma recusa por chave, saldo ou limite de requisições também interrompe as tentativas automáticas. Confira o aviso no rodapé.

Após uma falha na leitura online de uma resposta do Skydive, o último trecho fica em memória por até 90 segundos, até a próxima leitura ou até você pausar a escuta. Você pode escolher uma das ações no rodapé.

- **Tentar novamente** envia o trecho inteiro de novo à Fish Audio.
- **Ler no Windows** usa a voz local apenas nesse trecho e mantém sua preferência para a próxima resposta.

Se parte do áudio já tocou, os dois botões recomeçam o trecho. **Parar leitura** interrompe a reprodução ou a espera local. Um pedido que já chegou ao provedor ainda pode ser processado por ele.

## Privacidade e limites

- A escuta começa pausada. O microfone só é aberto ao iniciar a escuta, o treino ou um teste. O áudio captado é processado em memória.
- O programa salva as preferências, o perfil acústico e o modelo em `%LOCALAPPDATA%\SkyJarvis\community`. A variável `SKY_JARVIS_HOME` permite escolher um diretório separado. Trate o perfil como dado pessoal.
- Para posicionar o Orb, o painel consulta a geometria da janela do Skydive. As faixas de luz e as partículas reagem apenas ao áudio de voz enviado à saída do Sky Jarvis. A rotação suave continua nos intervalos. A fala no microfone, o som de outros aplicativos e o carregamento silencioso do Qwen não geram pulsos. As preferências visuais ficam em `%LOCALAPPDATA%\SkyJarvis\Orb` ou em `Orb` dentro de `SKY_JARVIS_HOME` quando configurado.
- A captura é limitada à janela de respostas identificada do pacote do Skydive. Quadros opacos são rejeitados. Imagens e transcrições não são gravadas em disco pelo painel.
- Com a voz do Windows, o reconhecimento e a síntese funcionam localmente após a instalação do modelo. O próprio Skydive tem processamento e permissões independentes.
- A integração usa os controles de acessibilidade do pacote do Windows e verifica a sessão de áudio do processo. Mudanças nos botões, nas permissões ou na política de foco do Windows podem impedir o controle. Prefira iniciar ambos com os privilégios normais do usuário. O painel não dispara atalhos globais. A permissão opcional do auxiliar vale somente para a sessão atual.
- Treino e teste local funcionam sem Skydive. A automação, o OCR e a síntese online precisam de validação em cada ambiente.

## Desenvolvimento

O projeto é independente e experimental. O aplicativo é escrito em Rust com interface nativa em egui. Consulte o [guia de contribuição](CONTRIBUTING.md) para ver os módulos, os testes e como reproduzir as capturas do painel. Veja também [como gerar o instalador](docs/qwen.md#gerar-o-instalador).

## Créditos e licença

O projeto se baseia no [Sky Listener](https://github.com/gjoliveira9634/sky-listener/tree/53253cb86b6f0ed92ab441670f805592604a73b7), de gjoliveira9634. O código do Sky Jarvis é distribuído sob a [licença MIT](LICENSE).

O timbre opcional **Jarvis** é distribuído dentro do instalador da versão 0.7.1, separadamente dos três timbres sintéticos do código-fonte. A licença MIT do código não abrange esse arquivo de voz. Consulte os [detalhes dos perfis e do motor de voz](docs/qwen.md).

O modelo [Parakeet TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) é obtido separadamente na [conversão INT8 para sherpa-onnx](https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/tree/ed5d745623472f97cfc2e6c2916ee248798fc5a8). Os pesos, o [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), o [ONNX Runtime](https://github.com/microsoft/onnxruntime), as vozes e os serviços externos seguem as respectivas licenças e termos.
