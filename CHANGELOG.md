# Histórico de versões

Resumo de cada versão. Os relatórios completos, com testes, capturas e medições, ficam em [`docs/`](docs/); as capturas de versões anteriores continuam acessíveis pelas tags do repositório.

## 0.7.3 — data a definir

- **As pendências guardadas, e a OXY sem nós:** a Pintura ganha quatro ferramentas, o UV ganha o **Desdobrar**, a Biblioteca ganha a vista em ícones, e os agentes de IA passam a ver por que um script falhou e a conferir os tipos dos scripts. A lógica de nós saiu: a lógica do jogo é em scripts. O formato passa a ser `schema_version 7`.
- **Os nós saíram.** A aba **Lógica**, o grafo de cada objeto e os nós não existem mais, no editor, no jogo e para os agentes.
  - **Um projeto com nós não abre mais.** A OXY diz quantos nós ele tem e em quantos objetos, com a lista no Console, e não muda nenhum arquivo. **A última versão que o abre é a 0.7.2.** Vale também para o player (um jogo já exportado continua com o dele), e um modelo com nós não é importado. Para trazer o projeto, abra-o na 0.7.2, passe a lógica para scripts e apague os nós, também os dos modelos.
  - **No lugar de cada coisa:**
    - os nós: scripts em Luau. A API faz tudo o que eles faziam, e o Guia tem a referência das 174 funções;
    - **Ações de entrada…** e **Variáveis do jogo…**, que ficavam na Lógica: no menu **Projeto**. Elas mostram os scripts que usam cada ação e cada variável, com as linhas, também na pergunta antes de excluir;
    - o **Guia**: por **F1**, pelo **?** e pela tela inicial. As catorze receitas em nós saíram, e há sete em script; as sete só de movimento e câmera não têm versão nova;
    - o par de nós da **Plataforma móvel**: **Tocar ao iniciar**.
  - **Formato 7:** é o 6 sem os nós. Os projetos sem nós, de qualquer versão, abrem como antes. Num projeto já em pastas, o primeiro salvamento guarda o arquivo do projeto e os modelos como estavam em `.oxy/backup/formato-6-<data>/`; copiar o conteúdo dessa pasta por cima do projeto devolve o que a 0.7.2 abre. Um projeto ainda sem pastas continua a ser organizado no primeiro salvamento, com a cópia completa dele.
- **Pintura:** quatro ferramentas novas, com as opções lembradas neste computador, fora do projeto. Na primeira linha, só a ferramenta em uso mostra o nome; as outras mostram o ícone, com o nome e a tecla na dica.
  - **Formas** (**U**): **Retângulo** ou **Elipse**, **Cheia** ou **Contorno**, com **Espessura** de 1 a 64 pixels, arrastando na textura. **Shift** faz um quadrado ou um círculo.
  - **Gradiente** (**D**): da cor do pincel até a **Segunda cor** ou até **Transparente**, liso ou em **Faixas** (2 a 256), na face onde o arrasto começa ou na peça inteira. **Shift** prende a linha a cada 45°. O Gradiente nunca apaga.
  - **Carimbo** (**S**): copia um trecho da textura para outro lugar dela, na textura ou na peça. **Ctrl+clique** marca de onde copiar; **Alinhado** guarda a distância do primeiro traço, e **Fixo** volta ao ponto marcado a cada traço.
  - **Selecionar área** (**M**): marca um retângulo de pixels, e as outras ferramentas só pintam dentro dele; o resto da peça selecionada aparece mais escuro. **Ctrl+A** marca a imagem inteira, **Esc** solta a área e **Delete** apaga os pixels dela.
  - **Mover, copiar e colar pixels:** arrastar por dentro da área levanta os pixels num pedaço solto, que as setas movem (1 pixel, ou 8 com **Shift**), **H** e **V** espelham e **R** gira. **Enter** pousa, num passo de Ctrl+Z; **Esc** devolve. **Ctrl+C**, **Ctrl+X** e **Ctrl+V**, ou os botões, servem para outra peça, textura, cena ou projeto, até fechar a OXY.
  - As Formas, o Gradiente e a área são arrastados só na textura. Imagens copiadas em outro programa não são coladas.
  - Ctrl+Z com o botão apertado, pintando na peça, encerra o traço sem deixar sobra. O conta-gotas funciona também com o aviso de textura compartilhada na tela, e **Alt+clique** com **Selecionar faces** copia a cor e mantém as faces selecionadas.
- **Desdobrar**, na aba UV, depois do Auto UV: abre as faces selecionadas como uma caixa de papel. As vizinhas que dobram até o ângulo de **Dobra até** (36° no começo, com 20° e 45° à mão) ficam numa ilha só, e as dobras maiores viram corte. Com **Mover a pintura junto**, as ilhas ficam no tamanho de hoje ou, sem espaço, no maior que cabe, e um aviso diz quando a pintura estica.
- **Animação:** **Espelhar ao vivo**, no menu **Pose**, põe no par (esquerda e direita) a mesma pose, espelhada, enquanto você move ou gira uma peça. Começa desligado e, com **Gravar ao mover**, grava os dois quadros num passo de Ctrl+Z.
- **Tocar ao iniciar**, no cartão Animação, debaixo de **Repetir**: a animação começa sozinha quando a cena abre, sem script, e também nas cópias feitas durante o jogo. Ligar numa animação desliga nas outras do objeto. A **Plataforma móvel** de **+ Objeto** agora anda assim.
- **Modelos:** **Atualizar modelo…**, no botão direito de uma cópia, põe a cópia inteira no lugar do modelo. O diálogo diz quantas peças mudam e quantas cópias já estão colocadas; elas ficam como estão.
- **Biblioteca** em **Lista** ou em **Ícones**: as imagens com miniatura, os modelos com o cubo, e uma régua de 48 a 112 pixels. Tudo o que a lista faz vale nos dois modos.
- **Atributos que faltam:** quando um script pede um atributo que o objeto não tem, o bloco dele fica com a borda amarela e diz quais. **Criar atributos que faltam** os cria neste objeto, e outro botão, em todos os objetos que usam o script.
- **Tela inicial e Guia:** o OXY Parkour é o primeiro exemplo. O **Projeto de exemplo** foi refeito em scripts, em pastas, com as mesmas cenas e o mesmo jogo, e o **Laboratório 3D** saiu da tela inicial e do pacote. O Guia passa de três para sete receitas em script: entram **Primeira mensagem**, **Passagem entre cenas**, **Menu de pausa** e **Recorde salvo**.
- **Console:** um script que escreve centenas de linhas num passo não apaga mais, de uma vez, as linhas de antes; as gravações do progresso no teste não enchem a lista; e as mensagens da engine mostram o nome do objeto, também no **F3** do jogo, no lugar do ID. A origem e o filtro **Lógica** saíram.
- **Scripts:** o evento do `on_character` tem todos os campos nos tipos do VS Code, com os mesmos nomes de `obj.character` (`own_velocity`, `horizontal_velocity`, `support_point` e `support_normal`), e diz em `contact_point` e `contact_normal` onde o personagem encostou de lado. Os nomes antigos continuam valendo. `obj.logic_enabled`, que só ligava e desligava os nós, saiu: um script que o usa recebe um erro. As recusas que mandavam usar um nó dizem a função, como `obj.character:teleport`. Os erros de atributo e os avisos da recarga dizem como criar o que falta.
- **Projetos grandes e versões:** salvar um arquivo que a OXY não conseguiria ler de novo é recusado antes de gravar, com o que mais pesa, e há um aviso a partir da metade do limite. Um projeto salvo por uma OXY mais nova diz isso, em português, e pede para atualizar.
- **Janela:** o editor abre maximizado. Restaurar a janela a deixa com 1440 × 900.
- **Janelas estreitas:** textos, botões e títulos que cobriam uns aos outros ou saíam do painel agora cabem ou são cortados com reticências, e os painéis voltam à largura de antes quando a janela cresce.
- **Cartões e avisos:** os cartões **Nova forma** e **Encaixar vértices** mostram sempre o Aplicar; **Aplicar** espera a caixa **Criar cópia ampliada (2×)** quando falta espaço na textura; o aviso de um arquivo ausente sai da tela quando ele volta ou é religado, e os de um projeto, quando outro é aberto; e a pausa do jogo mostra os nomes das ações, como "Atacar", no lugar dos internos.
- **Para agentes:**
  - **Sem nós:** saíram `add_node`, `remove_node`, `set_node_params`, `connect`, `disconnect`, `arrange_logic` e `clear_logic`; um pedido antigo é recusado e diz para escrever um script. Saíram também o catálogo de nós, o grafo no `oxy_entity`, `actions` no `oxy_simulate` e a origem `logica` do `oxy_console`.
  - **Erros de script:** o `oxy_simulate`, o `oxy_status`, o `oxy_play` e o `oxy_console` trazem o `traceback` (arquivo, linha e função de cada nível) e o `original`, a mensagem do Luau em inglês. Uma função local que o compilador embutiu não tem nível próprio.
  - **`oxy_console`:** cada linha traz, quando há, o nível (`level`: `warn` ou `error`), o tempo do jogo (`time`), o objeto e quantas vezes o erro se repetiu (`count`); os filtros `level` e `script` deixam só os problemas ou só um arquivo.
  - **Estado do jogo:** o `oxy_simulate` mostra em `state` a memória e os temporizadores dos scripts, e em `step_ms` o tempo do passo por parte; a ação `inspect` do `oxy_play` lê a memória e o custo no teste aberto no editor. As entradas aceitam a roda do mouse (`wheel`), e cada linha de `logs` diz o objeto que a escreveu (`object`).
  - **`oxy_scripts`:** `edit` troca só um trecho, mantém o fim de linha do arquivo e é recusado se o arquivo mudou desde a leitura; `read` aceita `lines`.
  - **Tipos:** `check`, `write`, `edit` e o `oxy_validate` conferem os tipos com o luau-lsp 1.70.1, que agora vem no pacote, ao lado do `oxy-mcp.exe`. Os achados só avisam: nada deixa de ser gravado por causa deles. Um jogo exportado nunca leva o luau-lsp.
  - **`set_clip`:** `play_on_start` faz a animação tocar ao iniciar; o `oxy_studio` e o `oxy_entity` mostram qual é.
  - **Modelos:** o `oxy_import` traz um `.modelo.json` de outro projeto, com as texturas, as superfícies e os scripts dele, sem substituir nada. O `place_model` aceita `rotation` e `scale`.
  - **`paint`:** passos `rect`, `ellipse`, `gradient` e `copy`, o `stroke` que clona com `source` e o `within`, que prende tudo a uma caixa.
  - **`uv_edit unwrap`:** o Desdobrar, com `angle`, `density`, cortes à mão em `seams` e `keep_seams`; o `oxy_studio` lista as costuras.
  - **Atributos:** `create_missing_attributes` cria os que faltam num objeto ou em todos, e o `oxy_validate`, o `oxy_entity` e o `oxy_scripts` avisam quais são.
  - **Nomes no lugar de IDs:** superfícies, objetos em atributos, na câmera e na interface, peças do `set_clip`, ações de entrada e o `apply_to` do `oxy_import`.
  - **Avisos novos:** editor e servidor de versões diferentes (`version_warning`), tamanho do projeto (`file_size`), faces novas numa parte transparente da textura, colisor em forma plana e esfera maior que a peça. O `oxy_validate` também avisa de uma função com nome de evento que não é evento, como o `check` já fazia. O `oxy_catalog` traz um script inteiro de exemplo.
- **Mudanças de uso:**
  - **No editor:**
    - Na Pintura, **Delete** com uma área marcada apaga os pixels, e não a peça.
    - **Ctrl+D** nos modos Aresta e Vértice não duplica mais a peça: não faz nada, e a linha de status diz onde o atalho vale.
    - **Espelhar geometria…** abre com **Soldar no plano** desligado quando a peça atravessa o plano, e ligá-lo ali é recusado, com o que fazer.
    - Anexar ou arrastar um script para um objeto que já o tem cria os atributos que faltam.
    - Um colisor ou uma plataforma novos num Plano ou num Disco nascem com 1 mm de altura, para o personagem pisar onde a forma aparece. Os que já existem não mudam.
    - Na Biblioteca, um clique com Ctrl ou Shift só seleciona, e dois cliques rápidos em itens diferentes não abrem o segundo.
  - **Recusas novas, também para agentes:**
    - abrir um projeto com nós, ou importar um modelo com nós;
    - salvar um projeto ou um modelo com mais de 64 MB, ou exportar um jogo cujo projeto passe disso com todos os modelos dentro;
    - importar um WAV de mais de 10 minutos, ou exportar um jogo que pode tocar um.
  - **No teste e no jogo:**
    - Cada arquivo de script escreve até 50 linhas por passo, com `print` e `warn`; o que passa disso vira uma linha que conta quantas faltam. Os erros não entram nesse limite.
    - O `state_hash` de todo jogo é outro que na 0.7.2: não compare os dois.
    - Gravar o progresso sem mudar nada não tem mais linha no Console do teste, e as gravações seguidas saem juntas, no máximo uma linha por segundo.
    - Só o `warn()` aparece como aviso no Console; um `print` que começa com "aviso:" é uma linha comum.
    - Jogar não espera mais um script que falta só num modelo sem cópia nas cenas: um aviso diz qual é (para agentes, também em `scripts.warnings` do `oxy_status`). Exportar continua esperando.
  - **Para agentes:**
    - No `mesh_edit mirror`, o `weld` só começa ligado quando a malha fica toda de um lado do plano, e `weld: true` numa malha que o atravessa é recusado. Antes, ele começava sempre ligado.
    - O `save_model` com `replace` mantém o nome, a rotação e a escala da raiz antiga do modelo. Para girar ou escalar o modelo, mude as peças de dentro ou salve um modelo novo.
    - As linhas do `oxy_console` trazem `level` no lugar de `warning`. O `types_unavailable` do `oxy_scripts` só vem quando os tipos não puderam ser conferidos, com o motivo; antes era sempre `true`.
    - Uma gravação que encontra outra em curso espera até 3 segundos antes de ser recusada, e renomear ou excluir um script ao vivo espera a pessoa terminar o que está arrastando ou digitando.
    - As mensagens dos recursos de vários jogadores dizem "chega com a rede", e não mais "chega na 0.8".
  - **Compatibilidade:** a 0.7.2 e as versões anteriores não abrem um projeto salvo pela 0.7.3; elas o recusam sem mudar o arquivo. Um script que usa os campos novos do `on_character` (`own_velocity`, `horizontal_velocity`, `support_point`, `support_normal`, `contact_point` e `contact_normal`) precisa da 0.7.3: na 0.7.2 eles dão nil, sem erro.
  - Depois de atualizar, abra uma conversa nova com o agente para ele carregar as descrições novas. Quem copia o `oxy-mcp.exe` para outra pasta precisa trocá-lo, porque o da 0.7.2 não abre projetos do formato 7, e copiar o `luau-lsp.exe` junto.

## 0.7.2 — 2026-11-30

- **Os atritos do MCP:** um agente montou uma pistola pintada e animada só pelo MCP, e o que travou o trabalho dele foi corrigido. O formato continua `schema_version 6`.
- **Capturas** (`oxy_screenshot`):
  - a vista `ortho` enquadra os `ids` com 8% de folga, sem o quarto de metro que sobrava em volta: uma peça de 0,2 m enche a imagem, e o que está fora da caixa não entra. As vistas `top` e `side` continuam como eram;
  - `align` faz os eixos da vista `ortho` seguirem a rotação de um objeto, e um grupo girado aparece de frente, sem encurtar (só em cenas 3D);
  - um `fov` fora de 10 a 150 ou um `pitch` da órbita fora de -89 a 89 vira o extremo mais perto, e a resposta diz isso em `warnings`.
- **Seleção e leituras:** o `oxy_studio` com `what: "mesh"` lista as faces dobradas, e o `select` ganha `{"folded": true}`, que pega todas elas. O `where` com `normal` vale também para vértices e arestas.
- **Mensagens:**
  - um comando que não pode ser lido diz o caminho do campo errado (`em steps[5].from[0]`), também no `setup` das capturas e das simulações, e como escrever um inteiro dado com ponto decimal;
  - o UV automático com uma `density` que não cabe diz o que as ilhas pedem, a maior delas e a maior densidade que cabe;
  - uma textura dada a um material que não é branco avisa que a cor a tinge, com o comando pronto que deixa o material branco, sem mostrar IDs no texto;
  - um `loop_cut` ou `knife` num componente que a malha não tem diz qual (`A aresta 42 não existe na malha de Caixa`).
- **Arredondar** (`mesh_edit bevel` e o cartão do Estúdio):
  - a recusa diz qual aresta ou vértice da seleção limita a largura, e qual aresta da peça o limita;
  - a largura que ela oferece é experimentada antes, e o **Usar** do cartão oferece só uma que passa;
  - numa seleção em que nenhuma largura passa, a recusa diz isso e o que mudar, em vez de pedir uma largura menor que também seria recusada.
- **Comandos:**
  - o `texture create` aceita `name` e `folder`, com a pasta criada na hora;
  - o `create_curve` aceita `plane.space: "parent"`, que desenha no espaço do objeto em que a peça entra, e avisa quando o pai está girado e o plano é o da cena;
  - a textura do `set_material`, do `paint`, do `oxy_studio` e do `material.texture` e do `ui.texture` do `update_entity` vem pelo nome, pelo caminho do arquivo ou pelo ID.
- **Documentos:** a regra de onde cai o `loop_cut` com `slide`, os campos de pixels inteiros e os números que mudam depois de uma edição de malha estão escritos na descrição das ferramentas, no `oxy_catalog` com `studio: true` e em [Agentes de IA (MCP)](docs/agentes-mcp.md).
- **Mudanças de uso:** uma captura `ortho` sai mais fechada na peça; para ver o que está em volta, passe esses objetos nos `ids`. Depois de atualizar, abra uma conversa nova com o agente para ele carregar as descrições novas.

## 0.7.1 — 2026-11-29

- **A versão do Estúdio:** Modelagem, Pintura, UV e Animação chegam perto das ferramentas do Blockbench, que serve só de referência de comportamento, e os agentes de IA passam a modelar, pintar e editar os quadros das animações pelo MCP, com as mesmas regras do editor. Tudo o que muda uma peça, uma textura ou uma animação é um passo de Ctrl+Z, com a malha, as UVs e os pixels juntos.
- **Vistas do Estúdio:** em cenas 3D, o menu **Visualização** ganha **Vista**, com **Perspectiva** ou **Ortográfica** e as vistas prontas **Frente**, **Trás**, **Direita**, **Esquerda**, **Topo** e **Base** (**Alt+1** a **Alt+6**; **Alt+0** alterna a projeção). Girar a câmera sai da vista pronta, também na ortográfica, e a linha de status diz a projeção e a vista.
  - **Disco dos eixos**, no canto superior direito: clicar em X, Y ou Z leva às vistas da direita, do topo e da frente, os anéis levam às opostas, e arrastar o disco gira a câmera.
  - **Fundo e grade:** em **Fundo do Estúdio**, o Estúdio abre no fundo **Neutro** (**Céu da cena** devolve o da cena), e a grade só aparece enquanto você arrasta uma peça ou um componente para movê-lo, a menos que **Mostrar grade** esteja ligado. O contorno da peça selecionada só aparece através dela com **Selecionar através**, e a caixa do colisor só com a ferramenta Colisor ou **Colisores** ligado. A Cena continua como era.
  - **Exibição:** **Textura**, **Sólido** (cinza claro, sem textura nem cor) ou **Aramado**, e **Arestas sobre a peça**, que desenha as arestas reais da malha, sem as diagonais dos triângulos.
  - **Imagem de referência:** um PNG por vista pronta, atrás da peça e centrado nela, que só aparece com a câmera naquela vista, com **Opacidade** de 10% a 100%. O arquivo não é copiado para o projeto.
  - O fundo, a exibição e a referência valem até fechar o editor, e a vista volta ao padrão ao trocar de cena ou com **Restaurar vista**. Nada disso entra no projeto.
- **Modelagem:**
  - **Faces dobradas:** mover um vértice ou uma aresta para fora do plano dobra a face numa diagonal, em vez de ser recusado, e cada lado da dobra recebe a sua luz. No modo Face, a dobra aparece tracejada, e **Trocar diagonal** (**Shift+D**) dobra na outra. **Borda interna** e **Arredondar** recusam faces dobradas.
  - **Menu Malha** dividido em **Mover**, **Seleção**, **Editar**, **Peça** e **Todas as operações**; um item que não vale para a seleção fica desligado e diz o motivo.
  - **Seleção:** **Alt+clique** seleciona o loop, **Ctrl+Alt+clique** o anel, o **duplo clique** tudo o que está ligado e **Ctrl+L** (**Selecionar conectado**) estende a seleção; **Shift** soma. A linha de status sugere o **Alt+clique** e o duplo clique e conta as faces dobradas da seleção.
  - **Mesclar vértices** **No centro** (**Shift+M**), **No primeiro selecionado**, **No último selecionado** ou **Por distância…**; **Dissolver** (**Ctrl+Delete**) tira arestas ou vértices sem abrir buraco; **Duplicar faces** (**Ctrl+D**, no modo Face, onde ele deixa de duplicar a peça) copia as faces no lugar, já com **Mover**.
  - **Espelhar geometria…** cria a outra metade do outro lado do pivô, com **Soldar no plano**, e **Dar espessura…** transforma uma superfície aberta numa peça com paredes. Os cartões desses comandos abrem em prévia e só aplicam com **Aplicar** ou Enter; Esc devolve a peça.
  - **Formas novas** em **+ Objeto**: **Toro**, **Disco**, **Icosfera** (1 a 5 **Subdivisões**) e **Cubo chanfrado** (1 a 16 **Segmentos do chanfro**), com UVs para pintar, colisor e **Converter em malha editável**.
  - **Separar em nova peça** (modo Face) leva as faces selecionadas para uma peça nova, com o nome da original seguido de **(parte)** e uma cópia da pintura quando a textura era só dela. **Unir peças** (**Ctrl+J**) põe as outras peças selecionadas na malha da primeira; pinturas diferentes vão para uma textura só (**Pintura unida · nome da peça**). O comando recusa, dizendo o que fazer, uma peça com filhos, scripts, nós, animações, atributos, componentes, câmera ou interface.
  - A **Ajuda da modelagem** (**F1**) ganha tópicos para as vistas, as operações novas, a edição proporcional e as curvas, e as mensagens de malha deixam de mostrar IDs internos.
- **Edição proporcional** (**O**, ou o botão **Proporcional**): ao mover, girar ou escalar componentes, os pontos em volta acompanham, cada vez menos até a borda do **Raio** (0,01 m a 100 m), na **Forma** **Suave**, **Redonda** ou **Pontuda**, e com **Só a parte ligada**. A roda do mouse durante o arrasto, ou **[** e **]**, mudam o raio, que começa num quarto do maior lado da peça. Um anel mostra o raio, cada ponto que acompanha ganha uma marca, e **Última operação** diz quantos pontos se moveram.
- **Desenhar curva** (**Shift+C**): numa vista pronta, cada clique põe um ponto por cima da imagem de referência, e a curva vira uma peça. O clique no primeiro ponto fecha a curva, **V** troca o ponto entre **Suave** e **Canto**, **Shift+clique** na linha põe um ponto no meio e **Backspace** tira um.
  - **Placa** preenche o contorno e dá **Espessura**, com o lado, as laterais e o **Preenchimento** em **Uma face** ou **Anéis**; **Torno** gira o perfil em volta do eixo, de 3 a 64 **Lados**; **Metade espelhada** desenha um lado e repete o outro sem costura. Os trechos que se cruzam ficam em vermelho.
  - **Destino** **Dentro** ou **Solta**, e **Reabrir a última curva**, no menu **Malha**, traz de volta a última curva com os pontos e os valores. Até 256 pontos clicados e 512 por contorno, sem buracos.
- **Arredondar refeito:** cadeias e laços de arestas viram faixas cujas pontas deslizam pelas arestas vizinhas, e arredondam também nas quinas côncavas do contorno (o braço de dentro de um C) e nas bordas inteiras de curvas e cilindros, até a largura que cabe de verdade, sem o limite de 45% da menor aresta.
  - Uma ponta cuja vizinha segue quase reta, volta para dentro ou é curta demais termina num degrau, uma face plana em quarto de disco, em vez de ser recusada. Um bloco erguido de uma base mais larga arredonda, com as arestas de pé terminando no piso.
  - Sai o limite de 64 componentes por operação: a prévia que passaria de 0,2 s é interrompida, para o editor não travar, e pede menos arestas ou vértices, ou menos segmentos.
  - Os vértices e os cantos com três ou mais arestas selecionadas arredondam como antes; regiões abertas, arestas côncavas e sobreposições continuam recusadas, com o motivo.
  - **Cartão Arredondar:** uma largura recusada não fecha mais o cartão: a peça aparece como era, **Aplicar** fica desligado e a vista mostra em vermelho a aresta que bloqueia e o que ela alcançaria. A linha **Até … nesta seleção.** diz a maior largura que passa, **Usar** a aplica na prévia, e a alça para nela com a marca **máx.**. Numa peça menor que 1, a largura anda de 0,001 em 0,001. Quando uma ponta termina em degrau, o cartão diz por quê, e **Selecionar a curva toda** soma as arestas que seguem a mesma curva, até as quinas de mais de 60°.
- **Pintura:**
  - **Borracha** (**E**), com as opções do pincel: **Raio** de 0,5 a 64 pixels, **Opacidade**, **Suavidade** e a forma **Redondo** ou **Quadrado**. Uma pincelada colore cada pixel uma vez, então uma cor translúcida não se acumula, e o contorno mostra o tamanho real do pincel.
  - **Preencher:** **Pixels vizinhos da mesma cor**, **Face**, **Peça inteira** ou **Toda a cor clicada**, com **Tolerância**. **Só nas faces selecionadas** limita todas as ferramentas às faces escolhidas.
  - **Shift+clique** traça uma linha reta, e **Alt+clique** copia a cor sem trocar de ferramenta. Na peça, um traço que salta para outro ponto da textura, como na costura de um cilindro ou em outra ilha UV, recomeça ali, em vez de riscar a textura entre os dois.
  - A cor e a segunda cor do pincel (o clique direito num quadro da paleta escolhe a segunda; **X** ou **Trocar** troca as duas) e a **Paleta do projeto**, salva no projeto, com **+ Cor atual** e **Gerar da textura** (as 32 cores mais usadas), até 256 cores. Ela substitui as sete cores fixas da 0.7.0.
  - **Zoom** de 50% a 6400% em torno do ponteiro, com **Ajustar**.
  - **Tamanho da textura…**, de 1 a 8192 pixels de lado, **Esticar a pintura** ou **Mudar a área** a partir de um canto, um lado ou o centro, com os UVs das peças corrigidos para a pintura ficar no lugar. Um corte que tiraria pixels à vista pede **Aplicar mesmo assim**.
  - **Atalhos da pintura** lista os atalhos (**B**, **E**, **G**, **I**, **F**, **X**, **[** e **]**), que valem só na aba Pintura.
- **Editor de UV:** a aba **UV**, entre **Modelagem** e **Pintura**, mostra a textura com as ilhas e a peça ao lado. Seleção por **Ilha**, **Face** ou **Ponto** (**1**, **2**, **3**), na imagem ou na peça, com caixa de seleção.
  - Uma caixa com alças move, escala e gira a seleção (com **Shift**, na proporção ou de 15 em 15 graus), e **Girar 90°** (**R**), **Espelhar ↔** (**H**) e **Espelhar ↕** (**V**) agem nela. Uma mudança que tiraria a seleção da imagem fica com o contorno vermelho e não muda nada.
  - **Encaixar em pixels** e **Mover a pintura junto**, que leva os pixels pintados com as faces, começam ligados.
  - **Auto UV** dá às faces selecionadas um lugar livre, e **Projetar da vista** as mapeia como a câmera as vê. O cartão **UV** das Propriedades mostra a posição e o tamanho em pixels e o giro em graus.
  - Um aviso conta as ilhas sobrepostas, com **Mostrar** e **Separar**, que leva as cópias para um espaço livre.
- **Animação:**
  - **Linha do tempo:** **Ctrl+roda** aproxima, **Shift+roda** rola e **Ajustar** volta à animação inteira. **Espaço** reproduz e pausa, **←** e **→** andam um quadro (com **Shift**, dez), e **Home** e **End** vão às pontas.
  - **Vários quadros:** **Shift+clique**, **Ctrl+clique**, caixa e **Ctrl+A** selecionam; arrastar move os quadros juntos, na grade de 60 quadros por segundo (**Alt** solta), e as alças da régua esticam a seleção. O clique direito traz **Copiar**, **Colar no cursor**, **Duplicar**, **Excluir**, **Inverter**, **Velocidade…** (10% a 400%, ou até 1000% digitando), **Selecionar coluna** e mais.
  - **Suave**, a terceira opção de **Até o próximo**: uma curva sem quinas que segue os ângulos gravados, então um giro de 0° a 360° dá a volta inteira. Quando a trilha tem três quadros ou mais, começa em 0 s e termina na pose do primeiro quadro, a curva emenda o fim no começo.
  - **Pose ▾:** **Copiar pose** e **Colar pose** (**Ctrl+Shift+C** e **Ctrl+Shift+V**), também em outra animação; **Espelhar pose** e **Espelhar animação**, com os lados achados pelo nome (Esq/Dir, Left/Right…) ou pela posição.
  - **Gravar ao mover** grava o quadro no cursor ao mover ou girar uma peça, sem pose provisória. **Fantasmas** mostra as poses antes e depois do cursor, e **Rastro**, o caminho da peça selecionada.
  - **Dividir voltas longas** põe quadros no meio de um giro Linear de mais de meia volta, para ele girar como foi escrito.
- **Propriedades e editor:**
  - O cartão Scripts sai: cada script anexado é um bloco **Atributos (nome.luau)**, ou uma linha com **sem atributos**, com o interruptor e o menu **⋯**, na ordem em que rodam. Os atributos nascem dos scripts: o formulário **Adicionar atributo** sai, e os atributos que nenhum script anexado declara ficam num bloco **Atributos** à parte, onde continuam valendo para a lógica em nós e podem ser removidos. **+ Anexar script** dá lugar ao arrasto.
  - **Anexar arrastando:** um script arrastado da Biblioteca, do Explorer ou do VS Code para um objeto na cena, na Hierarquia ou nas Propriedades é anexado; um arquivo de fora é copiado para a pasta aberta na Biblioteca, sem substituir nenhum.
  - O painel Propriedades não alarga mais sozinho, e **+ Adicionar componente** é sempre o último item. Os menus usam a altura da janela, em vez de parar em 400 pontos.
- **Câmera em 3ª pessoa:** não fica mais presa na quina de uma peça, e com **Só em 1ª pessoa** as peças de **Ocultar peças nesta câmera** também somem quando a câmera fica colada ao personagem.
- **MCP:**
  - **`oxy_apply`:** `mesh_edit` com as ferramentas da Modelagem (`extrude`, `inset`, `bevel`, `loop_cut`, `knife`, `merge`, `dissolve`, `mirror`, `solidify`, `transform` com a edição proporcional e outras), `create_curve`, `separate_piece`, `join_pieces`, `convert_to_mesh`, `set_shape`, `uv_edit`, `texture`, `paint` (até 64 passos), `set_palette` e `edit_keys`; o `create_entity` aceita `Torus`, `Disc`, `Icosphere` e `BeveledCube`, e o `set_clip`, a interpolação `smooth`. Um `select` escolhe faces, arestas ou vértices por número, normal, caixa, loop ou anel, e `{"from": N}` reaproveita o que o comando N deixou selecionado. Até 500 comandos do Estúdio por lote.
  - **`oxy_studio`** (nova; são 22 ferramentas) lê a malha, os componentes, as UVs, os pixels e as poses sem arredondar, para escrever de volta um valor lido sem mudá-lo.
  - **`oxy_screenshot`:** as vistas `ortho` (as seis do Estúdio) e `orbit` mostram o projeto como está, sem rodar o jogo, com `display`, `edges`, `highlight` de um `select`, `clip` posada em até 9 instantes e `view: "uv"`, as UVs sobre a textura. Com o projeto aberto no editor, as texturas dos objetos aparecem com a pintura ainda não salva, em todas as vistas, até 64 MiB de pixels por captura; as que passam disso aparecem como salvas e vêm listadas em `textures_omitted`. As imagens da interface do jogo continuam como salvas.
  - **Respostas e leituras:** o `oxy_project` traz a `palette`; o `oxy_apply` conta em `selections` o que cada comando do Estúdio deixou selecionado e em `notes` o que ele avisa sem recusar; o `oxy_catalog` ganha a seção `studio` (só ela com `studio: true`) e os parâmetros das formas em `shapes`; o `oxy_entity` aceita `fields: ["shape"]`; o colisor `auto` é `mesh` no Toro e no Disco e `convex` na Icosfera e no Cubo chanfrado.
  - **Nos arquivos**, o `paint` grava o PNG na hora, e o de antes fica em `.oxy/agente/<caminho>.bak` (em `previous_textures`), uma vez por sessão. O `setup` do `oxy_simulate` e do `oxy_screenshot` não pinta: `texture`, `paint` e `uv_edit` com `carry_paint` são recusados ali.
  - A recusa do `bevel` diz a aresta que bloqueia e a largura que a livra, e as pontas em degrau vêm em `notes`. Nenhum argumento da 0.7.0 mudou de nome ou saiu.
- **Formato do projeto:** continua o 6, e os projetos da 0.7.0 abrem como estão. Um projeto salvo por esta versão só não abre na 0.7.0 quando usa algo novo: uma forma **Toro**, **Disco**, **Icosfera** ou **Cubo chanfrado** ainda paramétrica, um quadro-chave **Suave**, uma **Paleta do projeto** com alguma cor (o campo `palette`) ou uma face dobrada: fora do plano, como as que ficam depois de mover um vértice ou uma aresta, com ou sem a edição proporcional, e, às vezes, na ponta de um degrau estreito do Arredondar. Um agente que muda pelo `update_entity` um dos campos novos de `primitive_parameters` (`tube_segments`, `subdivisions`, `bevel` ou `bevel_segments`) também deixa a peça fora da 0.7.0, mesmo numa forma antiga. A 0.7.0 recusa esse projeto sem alterar o arquivo. A paleta é do projeto inteiro e impede que ele abra; as outras novidades, quando estão num modelo, deixam indisponível só o modelo. Para voltar a abri-lo na 0.7.0, converta as formas em malha editável, troque Suave por Linear ou Manter, esvazie a paleta e triangule as faces dobradas.
- **O que muda em projetos existentes:**
  - No Estúdio, a grade fica oculta fora do arrasto, a caixa do colisor some sem a ferramenta Colisor e o fundo abre **Neutro**; **Mostrar grade**, **Colisores** e **Céu da cena** devolvem o que havia antes.
  - Mover um vértice ou uma aresta para fora do plano, que antes era recusado, dobra a face.
  - A paleta de sete cores fixas sai, e um projeto começa com a paleta vazia.
  - No modo Face do Estúdio, **Ctrl+D** duplica as faces selecionadas, e não mais a peça.
  - Nas Propriedades não se cria mais atributo à mão: um atributo novo vem de um script que o declara (ou de um agente, pelo `oxy_apply`).
  - Arredondamentos que já passavam, como arestas de cubo, tampas e laços de blocos, podem sair com outra ordem de faces e vértices, com as mesmas contagens e o mesmo volume. Outros mudam de forma: uma ponta que deslizava por uma vizinha quase reta termina num degrau, as aletas que alguns deixavam somem, uma aresta curta que era apagada fica, a borda de dentro da tampa de um tubo termina em degraus nas duas pontas e as arestas entre faces no mesmo plano ganham um vértice onde o arredondamento passa. Um arredondamento com lados de arco quase nulos (16 segmentos a 0,0001 num cubo de 1) passa a ser recusado.
  - Nos jogos com câmera em 3ª pessoa, no teste, no `oxy_simulate` e no jogo exportado, a câmera não para mais na quina de uma peça e, com **Só em 1ª pessoa**, as peças ocultas somem quando ela fica colada ao personagem.
  - As recusas de malha do `oxy_apply` não citam mais o número do componente (`A malha tem uma face duplicada.`), e mover pontos pelo `update_entity` dobra a face em vez de ser recusado.

## 0.7.0 — 2026-10-27

- **Scripts em Luau:** a lógica do jogo passa a ser escrita em Luau, em arquivos `.luau` de qualquer pasta do projeto, que os objetos anexam. É o caminho principal da lógica para todos os jogos da OXY: quem escreve é um agente de IA, pelo MCP, ou uma pessoa, no VS Code; a OXY anexa, roda, mostra os erros e recarrega. Um script serve a vários objetos, cada um com os seus valores em atributos. O Luau 0.740 roda pelo `mlua` 0.12.2, sem JIT, numa máquina virtual (VM) criada só quando a cena tem um script: um projeto só com nós joga como na 0.6 (a única mudança nos nós é o limite de trabalho por passo, abaixo).
  - **Caixa de areia:** nada de disco, rede, relógio do computador ou sorteio fora da engine. Os globais são só de leitura e recusam um nome desconhecido com o mais parecido, e o módulo fica congelado depois de carregar.
  - **Estado na engine:** nada do jogo fica guardado no Luau. O que dura de uma chamada para outra fica em atributos, na memória do script (`Modulo.state`, declarada no topo, com listas e mapas), nas variáveis do jogo, em temporizadores e em mensagens, todos guardados pela engine. Um `local` do topo alterado dentro de uma função é recusado ao carregar, com a linha. Assim, a recarga, os saves e a rede da 0.8 não perdem nada.
  - **Eventos:** `on_start`, `on_step`, `on_input`, `on_click`, `on_area_enter`, `on_area_exit`, `on_marker`, `on_character`, `on_pause` e `on_message`, na ordem da cena, depois da lógica de nós do objeto e na ordem da lista de scripts dele.
  - **Temporizadores e mensagens:** `self:after`, `self:every`, `self:sequence`, `self:schedule` e `self:cancel` contam o tempo de jogo, que para na pausa, sem `wait()` que deixe o script parado. `obj:send` e `on_message` trocam mensagens entre objetos, na ordem de envio.
  - **Limites:** o trabalho é contado em unidades que dão o mesmo em toda máquina, com uma trava contra laço sem fim e um teto de memória. Um laço sem fim ou um limite passado (trabalho demais numa chamada, temporizadores ou mensagens demais, a memória do script acima de 64 KB) desliga o script naquele objeto, até o arquivo ser salvo de novo ou a cena recomeçar.
  - **Erros com arquivo e linha:** um erro para só aquela chamada, e o resto do jogo segue. Ele vai ao Console uma vez, em português, com o objeto, o arquivo e a linha (`Pista/porta.luau:8`) e um contador quando se repete. É igual no teste do editor, no `oxy_simulate` e no jogo exportado.
  - **Recarga:** durante o teste no editor, salvar um script o recarrega entre dois passos, mesmo com o teste pausado, e o jogo continua de onde estava, com os atributos, a memória e os temporizadores. Um texto com erro fica de fora, e o teste segue com a versão anterior.
  - **Atributos declarados:** `Modulo.attributes = { Velocidade = 90 }` diz o que o script espera, e anexá-lo cria os atributos que faltam, num passo de desfazer, avisando quando o objeto já tem o atributo com outro tipo. `param.object()`, `param.surface()` e `param.vector2()` declaram os tipos que não têm valor literal.
  - **`require`** de outros scripts do projeto com `./`, `../` ou `@project/`, sempre dentro da pasta do projeto; cada módulo roda uma vez e é o mesmo para todos.
  - **Tipos para o VS Code:** a OXY grava os tipos da API em `.oxy/tipos/oxy.d.luau`, um `.luaurc` e as chaves da extensão luau-lsp (conferida na versão 1.70.1) no `.vscode/settings.json`, para o VS Code completar os nomes, mostrar a ajuda em português e acusar nomes e tipos errados.
- **API dos scripts, versão 1:** 175 funções, propriedades e eventos, com nomes em inglês (`scene.find`, `obj.world_position`, `audio.play`), que cobrem tudo o que os nós fazem e algumas coisas que eles não faziam: mensagens entre objetos, achar objetos pelo nome, pai e filhos, texto e cor da interface e o `on_start` das cópias. Os nomes de objetos, atributos, sons e cenas continuam os do projeto.
  - **Áreas:** objetos e cena, transformação, vetores e quatérnios (`vmath`, `quat`), personagem, física (`physics.raycast` e as outras consultas), câmera, animação, interface, som, jogo e progresso salvo, entrada, tempo e sorteios, com sequências nomeadas que dão o mesmo numa repetição.
  - **Referência gerada:** uma tabela só gera a API que o jogo instala, os tipos do VS Code, a referência em [`docs/api-scripts.md`](docs/api-scripts.md) e as páginas da API no Guia. Cada função tem a assinatura, a ajuda, o que faz a chamada parar com erro, os nós equivalentes, onde vai rodar com vários jogadores e um exemplo que um teste roda. Um teste confere que cada uma das 86 operações dos nós tem equivalente na API ou no Luau puro.
  - **Conferência de nomes:** sem rodar o script, os nomes do projeto escritos como texto (sons, variáveis, atributos, cenas, modelos, ações, clipes, objetos e superfícies) e os nomes da própria API (`audio.paly`) são conferidos, com a linha e o nome mais parecido.
  - Os nomes da 0.8 (`players`, `session`, `on_request`…) ficam reservados, com um erro que diz que chegam na 0.8, e `require("@native/…")` fica reservado para os módulos em Rust por jogo.
- **Árvore do projeto:** a pasta do projeto é a Biblioteca.
  - **Pastas reais:** imagens, sons, modelos e scripts ficam em qualquer pasta, juntos como a pessoa quiser (`Pista/` com tudo da pista), e as pastas da Biblioteca são as do disco. Pastas e arquivos que começam com ponto (`.oxy`, `.vscode`, `.git`) ficam fora do projeto.
  - **Nomes legíveis:** cada arquivo tem o nome que aparece na Biblioteca, único por tipo no projeto inteiro (o segundo vira "Música 2"). Renomear e mover na OXY renomeia e move no disco, sem nunca gravar por cima de um arquivo.
  - **Modelos como arquivos:** cada modelo é um arquivo `<Nome>.modelo.json`, com o ID dentro; um modelo movido fora da OXY é achado pelo ID.
  - **Conversão com backup:** um projeto antigo é organizado em pastas no primeiro salvamento, pelo diálogo **Organizar o projeto em pastas**, que mostra o que vai para onde, ou na primeira gravação de um agente: imagens em `Imagens/`, sons em `Sons/`, modelos em `Modelos/`, scripts onde estão, sem mudar nenhum ID. Antes, uma cópia completa do projeto vai para `.oxy/backup/antes-das-pastas-<data>/`, que ainda abre na 0.6, e uma conversão interrompida termina ou se desfaz na abertura seguinte.
  - **Desfazer com os arquivos:** criar, renomear, mover e excluir pastas e arquivos, e importar, são passos de Ctrl+Z que devolvem os arquivos. Excluir manda para a lixeira do projeto (`.oxy/lixeira`), **Descartar alterações** devolve também as pastas ao último salvamento, e um diário em `.oxy/` diz à abertura seguinte onde parou um lote interrompido.
  - **`require` que acompanha:** mover ou renomear um script ou uma pasta reescreve os `require` escritos por inteiro que deixariam de achar o módulo, no mesmo passo de desfazer.
  - Um script anexado que sumiu da pasta não impede abrir nem salvar o projeto; só jogar e exportar esperam até ele voltar.
- **Editor:** a interface aprovada no protótipo, para ver, anexar, ligar e ler os scripts.
  - **Cartão Scripts**, nas Propriedades: os scripts do objeto na ordem em que rodam, com **Ligado** (salvo por objeto e por script), quantos objetos usam cada um, o erro, **Ver código**, **Desanexar** e **Mover para cima** e **para baixo**. **+ Anexar script** lista os scripts por pasta, com busca, e os atributos criados aparecem com a nota **pedido por**. A Hierarquia marca **{ } N** nos objetos com scripts, em vermelho com **!** quando um falha ou falta.
  - **Aba do código:** só leitura, no painel de baixo, aberta por **Ver código** e pelos links do Console, na linha pedida, com cores, números de linha, quem usa o script e os erros embaixo das linhas. Ela lê o arquivo de novo quando ele muda e acompanha o script movido pela OXY.
  - **Console:** as origens **Editor**, **Agente**, **Jogo**, **Lógica** e **Script**, o filtro **Mostrar**, o arquivo e a linha como link para o código e as repetições juntadas com ×N.
  - **Biblioteca:** a coluna **PASTAS**, com as pastas reais e **Todos os recursos**; as fichas **Tudo**, **Imagens**, **Sons**, **Modelos** e **Scripts**; a busca no projeto inteiro; e a lista compacta, com o uso, o estado e a ação de cada item. Arrastar entre pastas (o alvo fica verde, ou vermelho com o motivo), **Mover para…**, **Nova subpasta**, **Renomear** e **Excluir…**, cada um com Ctrl+Z. Um arquivo que sumiu tem **Localizar arquivo…**, com sugestões, e os arquivos que a OXY não usa aparecem numa linha, com **Mostrar no Explorer**.
  - **Diálogos:** **Organizar o projeto em pastas**; excluir um item em uso ou um script anexado (**Tirar dos N e excluir**) e excluir uma pasta, que manda os itens para a raiz; **Descartar alterações**, com a lista do que volta nas pastas; e **Esvaziar lixeira do projeto**, no menu Projeto, que diz quantos passos de desfazer deixam de valer.
  - **Guia:** o Guia de lógica visual passa a se chamar **Guia** e começa pelos scripts (Primeiro script, Onde guardar valores, Esperar, repetir e mensagens, Erros e recarga), seguidos das três receitas em script e da **Referência da API**, uma página por assunto, com o total de funções. Os nós ficam embaixo, em amarelo, em **Nós (legado)**, e a busca acha páginas, receitas, funções e nós.
  - **Nós (legado):** a Lógica mostra o selo amarelo nos objetos com nós. Os nós continuam funcionando e editáveis, mas não ganham nós novos.
  - **Teste fora de foco:** **Continuar o teste quando a OXY perde o foco**, na seção nova **Teste** das Preferências do editor, desligada por padrão, deixa o teste rodando enquanto a pessoa usa o VS Code, para ver a recarga. A barra diz **Jogando · fora de foco**, e o teclado e o mouse só voltam ao jogo com a OXY em foco. Desligada, o **Pausado** da barra explica o motivo.
- **MCP:** as ferramentas passam a servir, antes de tudo, a quem escreve os scripts.
  - **`oxy_scripts`** (nova; são 21 ferramentas): lista os scripts com quem roda cada um, lê com números de linha, confere a sintaxe, a carga e os nomes sem gravar, grava tudo ou nada (com erro, nada é gravado), renomeia, move e exclui, e prepara o VS Code (`vscode`). Ao vivo, a gravação vai para o disco na hora, também durante o teste, que recarrega o script; o Ctrl+Z não a desfaz, e a primeira mudança de cada arquivo numa sessão fica em `.oxy/agente/`.
  - **`oxy_apply`:** `attach_script`, que cria os atributos declarados e diz quais em `attributes_created`, `detach_script`, `set_script_enabled` e `clear_logic`, que tira o grafo de nós de um objeto na troca por um script; `create_folder`, `rename_folder`, `move` e `delete_folder`, `save_model` com `folder` e recursos pelo caminho. Renomear ou excluir um som, uma cena ou uma variável que um script cita avisa com o arquivo e a linha.
  - **Leituras:** o `oxy_catalog` traz a API dos scripts por padrão, e os nós, que são legado, só com `nodes: true`; o `oxy_project` lista as pastas, os scripts e o que cada pasta tem, e conta como uso as linhas de script que citam um recurso; o `oxy_entity` descreve os scripts do objeto (eventos, atributos, memória e erro); o `oxy_import` aceita `folder`; o `oxy_console` aponta a linha do script, e o `oxy_status` resume os scripts e o layout do projeto.
  - **`oxy_simulate`:** logs e erros com `script {path, line}`, `script_errors`, `script_time` (o custo de cada arquivo) e `check_vm_reset`, que roda o jogo ao lado recriando a VM do Luau no meio e diz se algum script guarda estado escondido nela. Opções desconhecidas vêm em `unknown_options`, com a mais parecida.
  - **Conversão:** a primeira gravação de um agente nos arquivos organiza um projeto antigo em pastas, com backup, e a resposta traz `converted`, o que mudou; ao vivo, o `oxy_save` organiza como o primeiro Salvar da pessoa e diz em `note` que o desfazer do editor recomeçou.
  - Nos arquivos, a cópia do projeto de antes da primeira gravação de cada sessão do servidor passa a ficar em `.oxy/agente/project.oxy.json.bak`, fora da Biblioteca; antes, era `project.oxy.json.agente.bak`, ao lado do projeto.
- **OXY Parkour em Luau e receitas:** o parkour foi organizado em pastas (`Pista/`, `Menu/` e `Comum/`) pela própria OXY e reescrito em 16 scripts, com 387 linhas no lugar dos 449 nós, um por comportamento e reaproveitados entre objetos. A versão em nós da 0.6 virou um teste da engine, que joga as duas com os mesmos cliques e o mesmo bot e confere o percurso, os atributos, os saves, as trocas de cena e os sons. As receitas **Porta com chave**, **Carta e energia** e **Ataque por marcador** ganham versões em Luau, em `examples/guia-scripts`, que jogam igual às de nós.
- **Formato do projeto 6:** cada objeto ganha a lista ordenada `scripts`, com o caminho de cada arquivo a partir da pasta do projeto (e `"enabled": false` num script desligado); o projeto ganha a marca `"layout": "Tree"`, e os recursos passam a ter o caminho com o nome que aparece na Biblioteca (`Sons/Pulo.wav`), com cada modelo no seu arquivo `.modelo.json`, fora do arquivo do projeto. Projetos anteriores abrem como antes, convertidos em memória, e o primeiro salvamento grava o formato 6, já organizado em pastas. A 0.6.x e versões anteriores não abrem projetos salvos pela 0.7; a cópia completa em `.oxy/backup/` abre.
- **Pacote e build:** o Luau é C++. No build GNU, a `libstdc++` vai estática, e o `test-portable.ps1` recusa um executável que importe o runtime do GCC, o do Visual C++ ou uma DLL que não seja do Windows. O CI compila o Luau no MSVC com `/EHsc`, conferido arquivo por arquivo, e roda os testes de script no build do ZIP. As licenças do mlua e do Luau (MIT) vão no pacote e nos jogos exportados, e as notas de build estão no novo [`AGENTS.md`](AGENTS.md).
- **O que muda em projetos existentes:**
  - O primeiro salvamento organiza o projeto em pastas e dá aos arquivos o nome que aparece na Biblioteca, depois de guardar uma cópia completa; depois dele, o desfazer recomeça. Um projeto numa pasta com outros arquivos pede uma escolha: organizar numa pasta nova ou incluir esses arquivos no projeto.
  - O limite de trabalho da lógica de nós (1.024 unidades) passa a valer por passo do jogo, e não por quadro do editor ou do player: um projeto que o estourava agora se comporta igual em qualquer taxa de quadros. É a única mudança no comportamento dos nós; o parkour da 0.6 chega ao mesmo estado.
  - O Guia abre em Scripts, e as catorze receitas em nós ficam em **Nós (legado)**.
  - O `oxy_catalog` sem opções traz a API dos scripts; os nós vêm com `nodes: true`.
  - Um projeto novo precisa de uma pasta vazia, porque a pasta do projeto vira a Biblioteca.
  - O pacote e os jogos exportados não levam mais DLLs ao lado dos executáveis.
  - Os avisos de projeto em formato antigo e de projeto convertido de formato somem sozinhos depois de alguns segundos e continuam no Console; a faixa amarela da Biblioteca segue lembrando que o primeiro salvamento organiza o projeto em pastas.

## 0.6.0 — 2026-10-17

- **Formato do projeto 5:** o formato sobe uma vez só na 0.6, para que nós existentes possam ganhar parâmetros e entradas. Projetos anteriores abrem como antes, convertidos em memória, e cada nó recebe os parâmetros novos com o valor padrão. O primeiro salvamento grava o formato 5 e guarda o arquivo original num backup (como `project.oxy.json.schema-4.….backup.json`, para um projeto da 0.5), também quando um agente edita os arquivos. A 0.5.x e versões anteriores não abrem projetos salvos pela 0.6.
- **Variáveis do jogo:** valores do projeto inteiro, com tipo e valor inicial, que continuam valendo ao mudar ou reiniciar a cena, até a partida acabar. O botão **Variáveis do jogo**, na barra da Lógica, abre a tabela com nome, tipo, valor inicial, **Salva entre partidas** e onde cada variável é usada. **Ler variável do jogo** e **Alterar variável do jogo** aceitam uma **Chave** opcional, que guarda um valor por chave, como um recorde por cena.
- **Progresso salvo:** **Salvar progresso**, **Apagar progresso** e **Ler progresso salvo** levam as variáveis marcadas de uma partida para outra. O jogo exportado grava em `%APPDATA%\OXY Engine\Jogos\<id do projeto>\progresso.json` (ou na pasta de `OXY_SAVE_DIR`). Um arquivo ilegível é guardado à parte, e um de versão mais nova nunca é sobrescrito. No teste do editor, o progresso fica na memória até abrir outro projeto, no bloco **Progresso do teste**, com uma linha no Console a cada gravação.
- **Pausa do jogo:** o jogo ganha uma pausa própria, separada da pausa da engine, para menus feitos na lógica: o evento **Ao pausar ou retomar** e os nós **Pausar / retomar jogo**, **Ler estado do jogo** e **Sair do jogo**. Nela o mundo para (física, animações, áreas e esperas), e a lógica, as ações de entrada e os cliques na interface continuam.
  - Numa cena com esse evento, Esc abre o menu do jogo, no player e no teste do editor, com o mouse livre, e a barra do teste mostra **Pausa do jogo**.
  - A perda de foco continua acionando a pausa da engine, com a janela **Jogo pausado** por cima do menu, e retomar volta ao estado em que o jogo estava.
  - **Sair do jogo** fecha o player e, no editor, para o teste.
- **Som:** o `oxy_audio` troca o WinMM, que abria um dispositivo por som, por uma saída cpal e um mixador próprio, com loops sem emenda, transições e cache de decodificação.
  - A categoria nova **Som** reúne **Reproduzir WAV**, agora no canal de efeitos, **Tocar em loop**, **Parar som**, **Volume do canal** e **Ler volumes**.
  - A música segue sem recomeçar ao mudar ou reiniciar a cena e cruza com a seguinte. Os loops dos efeitos acabam com a cena, e os volumes valem até o fim da partida.
  - A pausa do jogo congela os efeitos e mantém a música; a pausa da engine congela tudo; **Parar** silencia o teste.
  - Sem dispositivo de som, o jogo segue calado e tenta de novo no próximo **Jogar** ou **Ouvir**.
- **Nós novos:** as categorias **Jogo** (variáveis, progresso, cena atual, pausa, cursor e sair) e **Som** entram no catálogo.
  - **Matemática e texto:** **Função matemática** (piso, teto, arredondar, truncar, valor absoluto, sinal e raiz quadrada), **Limitar entre mínimo e máximo** e **Formatar tempo**, que escreve segundos como `01:23.45`, cortando as casas e com ponto, em seis formatos. **Operação aritmética** ganha resto, mínimo e máximo.
  - **Cenas:** **Cena atual** (Jogo) e **Referência de cena** (Dados) fornecem o identificador e o nome de uma cena, e **Mudar de cena** ganha a entrada **Cena**. Assim, uma lógica de reiniciar ou de seguir para a próxima cena funciona copiada ou colocada a partir de um modelo, sem ID fixo.
  - **Sortear número** e **Definir semente aleatória** (Ações); **Mover / girar / escalar objeto** (Transformação 3D), que define ou soma posição, rotação ou escala de qualquer objeto; **Mostrar / esconder cursor** (Jogo), que solta o mouse sem pausar o jogo.
  - **Mensagem de diagnóstico** ganha a entrada **Valor**, para registrar um valor calculado. A falha de uma ação que nenhum nó lê escreve uma linha no log, uma vez por nó.
- **Faixas de números:** os parâmetros numéricos que o jogo recusa ou limita (a busca do teleporte, volumes, transições, esperas, semente, dano, consultas) declaram mínimo e máximo no catálogo. No editor, o campo só arrasta e aceita números dentro da faixa. O MCP recusa números fora dela, e o `oxy_validate` e a conferência da exportação avisam dos projetos antigos que os têm.
- **Plataformas que giram carregam o personagem:** uma plataforma móvel que gira, pela animação ou pela lógica, leva quem está em cima em volta do eixo dela e o gira junto. A câmera em primeira pessoa acompanha; a de terceira, não. Isso reverte o contrato da 0.3.0, em que qualquer giro soltava o apoio com aviso: agora só um giro de mais de 20° num passo, uma mudança de escala ou um salto soltam. No cartão **Plataforma móvel**, **Seguir animação** passa a se chamar **Seguir animação ou lógica**.
- **Física dos personagens:** o personagem não afunda mais no meio de pisos e caixas girados, nem no eixo de uma plataforma que gira.
  - O contato entre duas cápsulas é exato, e **Teleportar com segurança** não põe mais um personagem dentro de outro: o corpo de outro personagem conta como ocupado quando os grupos de colisão dos dois se aceitam.
  - O teleporte mantém as esperas da lógica que já começou. Antes, uma área que escondia um objeto e o mostrava depois de uma espera deixava de mostrá-lo se quem entrou nela fosse teleportado no meio da espera.
- **Colisores, áreas e plataformas 3D pela lógica:** **Ativar / desativar componente** liga e desliga também o colisor 3D, sólido ou área, e ganha a escolha **Plataforma móvel**. Uma área religada abre outra ativação, e quem está dentro entra de novo.
- **Interface do jogo:** **Alinhamento** (esquerda, centro ou direita) e **Tamanho do texto** (automático ou de 10 a 96 px) no cartão **Interface do jogo**. Uma **Imagem** sem imagem desenha um retângulo na Cor do elemento, com a transparência dela, para fundos de menus; no editor, um contorno tracejado indica a imagem ausente.
- **Fundo da cena:** o bloco **Cena aberta**, nas Propriedades sem seleção, escolhe o fundo: o **Céu da OXY**, o céu de dia estilizado do pacote Skyboxes da Kenney (CC0, licença em `licenses/`), ou uma **Cor**. Vale na vista, no teste, no jogo exportado e nas capturas. As cenas 3D novas começam com o céu; as 2D e as já existentes continuam com o fundo escuro.
- **Exportar jogo:** **Projeto → Exportar jogo…** cria uma pasta com `<Nome do jogo>.exe`, os dados, as licenças e um `LEIA-ME.txt`. A exportação abre e roda o jogo para conferi-lo antes de pô-lo no lugar, e só então substitui uma exportação anterior do mesmo jogo. O título, a janela e a tela cheia ficam no projeto. O player abre com o nome do jogo e o ícone da OXY, alterna a tela cheia com Alt+Enter e se confere sem janela com `--verificar`, que o `test-portable.ps1` também roda.
- **OXY Parkour:** um jogo completo em primeira pessoa, em `examples/parkour`, montado só pelo MCP com os nós e componentes da engine: menu, pista com plataformas móveis e que giram, ladrilhos que caem, cronômetro, pausa, recorde salvo por fase e música gerada por script. Ele abre como cópia pela tela inicial e vai no ZIP, na pasta `parkour`. O estado de cada jogador fica no próprio personagem, pensando no online da 0.7. O Guia ganha as receitas **Menu de pausa** e **Recorde salvo** (catorze no total).
- **MCP:** o parkour foi construído e conferido só pelo MCP, e cada atrito virou uma melhoria genérica.
  - **Ferramentas novas:** `oxy_new_project` cria um projeto como o **Novo projeto**, numa pasta nova ou vazia que a pessoa indicar. `oxy_play` inicia, pausa e para um teste no editor e manda entradas a ele, sem tomar o mouse; a barra mostra **Agente jogando**, e **Assumir** devolve o teste à pessoa. `oxy_save` salva ao vivo só com **Permitir que agentes salvem**, desligada por padrão, guardando antes o `project.oxy.json.agente.bak`. `oxy_export` exporta o jogo para a pasta que a pessoa indicar. São 20 ferramentas.
  - **Nomes em todo lugar:** cenas e objetos pelo nome em todas as ferramentas, nos comandos e nos nós de cena. O resumo da lógica nomeia ações, animações, cenas, variáveis, sons e objetos e distingue nós de mesmo rótulo pelo valor que muda. O `oxy_entity` diz quem aponta para o objeto (`referenced_by`), e as recusas listam as cenas ou os objetos possíveis.
  - **Bot:** o `oxy_simulate` e o `oxy_screenshot` levam um personagem 3D por um caminho de pontos, apertando pular, correr e agachar como uma pessoa. O bot assume quando a cena dele roda (depois de um menu, por exemplo), espera plataformas móveis com `wait_for` e recomeça a cada recarga da cena. Ao desistir, diz se o personagem caiu, ficou bloqueado, foi travado pela lógica ou esperou demais, e onde pisou por último.
  - **Lotes:** `connect` e `disconnect` com várias ligações em `links`, e `add_node` já ligado. A lógica criada sem posição é organizada no fim do lote, e o `arrange_logic` com `split_shared_data` evita fios longos. O `fit_collider` ganha `shape` (caixa, esfera, cápsula, convexo ou malha); `"$N@<ID>"` edita no mesmo lote as cópias de objetos, nós e animações; há `save_model` com `replace`, `rename_asset`, `delete_asset`, filtros de colisão pelo nome dos grupos e comandos para variáveis, fundo da cena e jogo exportado.
  - **Testes e relatórios:** `until.then_seconds` continua o teste depois da condição. O `click` aceita um ponto da vista, e o `ui` diz o que cobre cada elemento (`covered_by`). As capturas desenham a interface do jogo, e a vista tem o tamanho da janela do jogo. Os sons trazem o canal e o volume efetivo; há `sample_every` e `samples_at`; o relatório traz variáveis, progresso, pausa, cursor e o que toca.
  - **Catálogo:** cada nó tem descrição própria, com as unidades das saídas, e o catálogo diz quando os dados são lidos e a faixa de cada número.
  - **Determinismo:** `seed` decide os sorteios, e as cópias de **Criar cópia de objeto** recebem os mesmos IDs a cada execução. O `state_hash` resume o estado no fim, e `check_replay` roda duas cópias do jogo lado a lado e diz onde se separaram. O teste do editor e o jogo exportado começam com uma semente nova; a do teste aparece no `oxy_status`.
  - **Arquivos:** o `project.oxy.json.agente.bak` guarda o projeto de antes da primeira gravação de cada sessão do servidor e fica fora do repositório da OXY, da exportação do jogo e dos pacotes da engine; num projeto seu com Git, ignore-o também. O `oxy_import` aceita vários arquivos de uma vez, e o `oxy_status` diz a versão e a compilação do servidor.
  - Respostas que mudaram de formato estão listadas em [`docs/agentes-mcp.md`](docs/agentes-mcp.md).
- **Testes mais rápidos:** os testes de integração do `oxy_core` viram um binário só, e o perfil de testes guarda só arquivo e linha como informação de depuração. Recompilar os testes caiu de ~106 s para ~26 s, e rodá-los, de ~25 s para ~6 s.
- **O que muda em projetos existentes:**
  - Plataformas que giram passam a carregar quem está em cima (veja acima).
  - **Reproduzir WAV** está na categoria **Som**, com os mesmos parâmetros. Um nó de som sem áudio escolhido diz isso no erro.
  - **Ler tempo da simulação** e as esperas contam o tempo do jogo, que para na pausa do jogo; sem pausa, é igual ao de antes.
  - Uma animação terminada ou pausada deixa de repor a pose a cada passo. **Ler posição e orientação** no Mundo dá o pivô, como as Propriedades; num personagem 3D, continua dando a origem.
  - A câmera **Fixa na vista atual** fica onde a vista está, em vez de saltar para o objeto câmera; o salto antigo é **Fixa no objeto câmera**.
  - Um clique num elemento da interface oculto não chega à lógica, e um clique num botão com o mouse livre não aciona também a ação ligada ao botão do mouse.
  - Numa cena com **Ao pausar ou retomar**, Esc abre o menu do jogo em vez de pausar a engine.
  - Uma **Imagem** sem imagem aparece no jogo como um retângulo de cor, sem o aviso roxo.
  - O perfil de movimento Parkour se chama **Ágil com embalo**; o identificador continua `parkour`.
  - **Parar** silencia os sons do teste, e um novo **Jogar** começa em silêncio.
  - Exportar um jogo passa a ser pelo editor (ou pelo `oxy_export`). O `scripts/package.ps1` fica como empacotador da engine.

## 0.5.1 — 2026-10-12

- **MCP pronto para o parkour:** um agente constrói e confere o próprio trabalho sem adivinhar.
  - **Simulação:** as entradas programadas sobrevivem à troca e ao reinício de cena, e o relatório marca cada recarga. As ações vêm resumidas por padrão (objeto, ação, quantas vezes, quando), e os logs trazem o objeto e o nó, sem IDs. O relatório tem a velocidade, o chão, a postura e o olhar do personagem; a câmera do jogo; os eventos de pulo, aterrissagem, saída do chão, superfície e áreas; e a interface do jogo no fim. `setup` e `spawn` preparam o teste só na cópia, e `until` para o teste quando algo acontece.
  - **Capturas:** colisores e sensores visíveis, câmera livre e vistas de cima e de lado. As vistas do jogo listam a interface do jogo, que a imagem não desenha.
  - **Consultas compactas:** posições, rotações e escalas no mundo e caixas envolventes; projeção de campos; paginação da árvore da cena; catálogo filtrável; números arredondados. O `oxy_find` responde em páginas.
  - **Comandos novos:** ações de entrada (criar, renomear, trocar tecla, excluir), superfícies físicas e nomes de grupos de colisão; salvar e colocar modelos; copiar objetos entre cenas; duplicar em série; criar e editar animações e quadros-chave; aplicar perfis de movimento. Os presets se descrevem no catálogo, e os de personagem escolhem o que fazer com a câmera.
  - **Validação:** os parâmetros dos nós aceitam só as opções válidas, e o `oxy_apply` devolve avisos, por exemplo uma ação de entrada que o projeto não tem. Os marcadores aceitam `"$N.M"`, valem dentro de `patch` e usam `"$$"` como escape.
  - **`oxy_import`:** importa PNG e WAV como o Importar da Biblioteca, conferindo o conteúdo e copiando só para a pasta `assets`. Ao vivo, a importação entra no histórico do editor.
  - **Editor ao vivo:** `oxy_console` lê o Console com a origem de cada linha, e `oxy_status` informa se o jogo está em teste.
  - Respostas que mudaram de formato estão listadas em [`docs/agentes-mcp.md`](docs/agentes-mcp.md).
  - **Ajustes do teste prático:**
    - `fit_collider` ajusta o colisor à forma, como "Ajustar ao objeto", e o `oxy_apply` avisa quando o tamanho muda e o colisor fica para trás.
    - Nós de entrada aceitam a ação pelo nome.
    - Duas ações na mesma tecla geram aviso.
    - Valores simples (`3`, `"texto"`, `true`) valem quando o tipo do parâmetro é conhecido, e os erros dizem qual parâmetro e o formato esperado.
    - Os erros numeram os comandos a partir de 0, como os marcadores.
    - Modelos não repetem nome.
- **Som antes de trocar de cena:** um som pedido no mesmo passo de uma troca ou reinício de cena (por exemplo "tocar som e reiniciar a fase") era descartado e agora toca.
- **Aviso de plataforma:** o aviso de apoio liberado por uma plataforma que girou ou saltou sai uma vez por personagem e plataforma, com o nome da plataforma. Antes ele saía a cada início de cena, mesmo sem ninguém em cima.
- **Mover objetos animados:** mover, girar ou escalar um objeto cujas próprias animações o movem, como uma plataforma móvel, agora leva junto os quadros-chave, fora da aba Animação. Assim a plataforma continua o percurso a partir do lugar novo, em vez de voltar ao antigo durante o jogo.

## 0.5.0 — 2026-10-12

- **Agentes de IA (MCP):** o novo `oxy-mcp.exe` é um servidor MCP para agentes como o Claude. Pelas ferramentas, o agente lê o projeto (resumo, árvore da cena, objeto, busca, catálogo de nós e componentes), edita por lotes atômicos de comandos, valida, roda o jogo sem janela com entradas programadas e captura a vista do editor ou da câmera do jogo. Com o projeto aberto e **Permitir agentes de IA** ligado nas Preferências (desligado por padrão), as mudanças aparecem ao vivo, entram no histórico como **Agente: …**, aparecem no Console com a origem Agente e podem ser desfeitas; o agente não salva. Sem editor aberto, ele edita os arquivos e guarda a versão anterior. Veja [`docs/agentes-mcp.md`](docs/agentes-mcp.md).
- **Camada de comandos:** edições descritas como dados, aplicadas em lote atômico e validadas com as regras de salvar, no `oxy_core`. A regra de quais componentes cabem em cada objeto e as descrições dos nós passaram do editor para o `oxy_core`, compartilhadas pelo painel e pelos comandos.
- **Simulação e captura sem janela:** `oxy_core::headless` roda o jogo por um tempo simulado e relata logs, ações, sons, trocas de cena e objetos observados; `oxy_render::offscreen` desenha sem janela e gera PNG.

- **Janelas restantes no visual novo:** Excluir recurso e Animação em uso viraram diálogos no padrão dos demais, com a lista de usos pelo nome do objeto (sem IDs de nó). Desempenho mostra quadro, cena, memória e lógica em tabelas; Prévia da câmera e Ajustar caixa usam os mesmos controles e botões do editor.
- **Console:** cada linha indica a origem (Editor, Jogo, Lógica) e os avisos ficam destacados. Os traços de Lógica citam objeto e ação, sem o ID do nó.
- **QA nativa mais estável:** o redimensionamento espera o tamanho real da janela, e a medição de repouso ignora eventos reais do sistema (ponteiro, foco).
- **Guia do editor:** tela inicial, Propriedades sem seleção e com vários objetos, Preferências do editor, Console e Desempenho atualizados.
- **Roadmap:** [`docs/roadmap.md`](docs/roadmap.md) registra os jogos-alvo, a ordem das próximas versões, o servidor MCP e o terreno do Shadow Duel.

## 0.4.2 — 2026-10-11

- **Tela inicial no visual novo:** barra superior e barra de status iguais às do editor, cartões para **Novo projeto** e **Abrir projeto**, um bloco **Exemplos** com a explicação de cada exemplo, e **Projetos recentes** num bloco com busca, há quanto tempo cada projeto foi salvo, aviso de arquivo não encontrado e as ações (Abrir, Remover da lista) no "⋯". Em janelas estreitas as colunas se empilham.
- **Novo projeto:** a primeira cena (2D ou 3D) é escolhida em dois cartões lado a lado, com ícone e marca de seleção.
- **Diálogos no mesmo padrão:** cabeçalho com fechar e a ação principal à direita do rodapé em Nova cena, Renomear cena, Excluir cena, Alterações não salvas e Preferências do editor (antes "Escala da interface"). Excluir cena explica por que não pode excluir e lista os nós pelo nome do objeto, sem identificadores; em Alterações não salvas, "Descartar alterações" fica separado de "Salvar e continuar".
- **Propriedades sem seleção e com vários objetos:** sem seleção, um bloco Projeto com nome, arquivo, cena inicial e conteúdo, e uma indicação de como começar; com vários objetos, cabeçalho com os nomes, visibilidade de todos e o bloco Transformar o conjunto em linhas alinhadas.
- **Forma em prévia e Encaixar vértices:** no mesmo bloco das operações em prévia, com Cancelar/Aplicar; o encaixe mostra os passos Origem e Destino. Clicar fora da prévia de forma continua aplicando.
- **Ajuda da modelagem:** tópicos com tabela de atalhos no lugar dos parágrafos.
- **Borda interna sem fragmentar a face:** a face interna sai como uma face só, com um quad de moldura por aresta, e as faces vizinhas não ganham vértices. Antes, cada triângulo interno da face (por exemplo, a base de um cone) virava um pedaço próprio, o que também fazia o arredondamento recusar arestas próximas. Faces com UVs que não são lineares no plano continuam divididas para preservar a pintura.
- **Arrastar valores das operações:** arrastar Largura em Arredondar (ou outro campo do painel da operação) não passa mais para o campo de baixo quando a dica do painel desaparece.

## 0.4.1 — 2026-10-10

- **Estúdio no visual novo:** Modelagem, Pintura e Animação usam as duas linhas de cabeçalho, o chip de status no viewport e blocos em Propriedades (Malha, Textura, operação em prévia com Cancelar/Aplicar). A Animação ganhou a linha do tempo no painel inferior, com trilhas por peça, régua adaptável, barra em duas linhas em janelas estreitas e as ações da animação no próprio seletor.
- **Lógica redesenhada:** barra com o objeto e a contagem do grafo, catálogo **Adicionar nó** por categorias (ou menu, em janelas estreitas), nós com setas de execução e resumo dos parâmetros, legenda de portas, resultado de **Validar** sobre o canvas e sugestões de início para objetos sem lógica. O nó selecionado é editado em Propriedades, com Parâmetros e Conexões. **Ações de entrada** virou uma tabela com "Usada por" e exclusão confirmada na linha; o **Guia** tem navegação lateral com receitas e nós por categoria.
- **Mensagens sem identificadores:** validação, conexões recusadas e referências de ações citam nós e objetos pelo nome, e todo nó registrado tem descrição.
- **Hierarquia:** na Lógica, objetos com nós mostram a quantidade de nós.
- **Propriedades:** componentes em linhas alinhadas, com o rótulo à esquerda e o campo à direita. No Colisor 3D, uma única escolha de **Forma** (Caixa, Cápsula, Esfera, Convexo da peça, Malha estática da peça) substitui os botões de gerar, **Tipo** Sólido | Área substitui a caixa de seleção e os grupos de colisão ficam numa subseção recolhida; Personagem 3D, Corpo de movimento, Controle da câmera, Plataforma e os componentes 2D seguem o mesmo padrão. O painel não cresce mais sozinho, e um componente recém-adicionado abre o próprio bloco.
- **Fonte:** IBM Plex Sans e IBM Plex Mono embutidas no editor e no player, sob a licença OFL 1.1 (em `licenses/`).

## 0.4.0 — 2026-10-09

- **Nova estrutura da tela:** barra superior única (projeto, desfazer/refazer e salvamento; modos Cena · Estúdio · Lógica no centro; Jogar/Pausar/Parar à direita), painel inferior com abas Biblioteca, Console e Avisos, e barra de status. A aba Jogo deixa de existir: o teste aparece na área central.
- **Hierarquia:** seletor de cena e busca no topo, ícone por tipo de objeto e chevrons desenhados.
- **Propriedades:** cabeçalho do objeto e blocos recolhíveis com campos alinhados; interruptor de ativo no cabeçalho e Remover componente no menu ⋯.
- **Estúdio isolado:** o objeto selecionado e seus filhos aparecem sozinhos, com câmera própria enquadrada nele. A Hierarquia mostra só a peça em edição e **Voltar à cena**.
- **Biblioteca:** cartões compactos; Localizar na biblioteca filtra pelo nome do recurso.

## 0.3.4 — 2026-10-09

- **Aparência:** tema neutro com um único destaque azul dessaturado, aplicado ao editor e ao player. Barras e botões de ícone mais compactos (24 px), espaçamentos e fonte reduzidos, viewport com fundo e grade neutros. As cores da interface passam a vir de tokens em `oxy_render::theme`.
- **Repositório:** testes nativos e medições gravam capturas em `target/qa/` (ou `OXY_QA_DIR`), fora do Git. A pasta `qa/` guarda só as evidências da versão atual; as anteriores ficam nas tags.
- **Erros tipados:** `migration` e `persistence` devolvem `MigrationError` e `PersistenceError` (thiserror), com as mesmas mensagens de antes. Quem chama pode distinguir, por exemplo, versão incompatível, asset ausente e salvamento revertido; `?` continua convertendo para `String` onde a interface só exibe o texto.
- **Código do editor:** a struct `Editor` passou de 59 para 41 campos. Opções de visualização, sessão de jogo, hierarquia, biblioteca, transformação, console e tempos de quadro viraram sub-estados próprios, sem mudança de comportamento.
- **Documentação:** README curto; fluxo de trabalho, atalhos e domínio suportado movidos para o [guia do editor](docs/guia-do-editor.md).

## 0.3.3.1 — 2026-09-13

Corpo de movimento alinhável por deslocamento local X/Y/Z, com campos e gizmo, sem mover a origem nem a aparência. No viewport 3D, RMB + **E/C** sobe/desce no eixo global Y. [Relatório](docs/v0.3.3.1.md).

## 0.3.3 — 2026-09-12

Navegação livre no viewport 3D: **RMB + mouse + WASD**, Shift rápido, Ctrl preciso e roda para ajustar a velocidade. Soltar RMB devolve W/E/R às ferramentas. A vista não altera o projeto, o histórico nem a câmera de jogo. [Relatório](docs/v0.3.3.md).

## 0.3.2 — 2026-09-12

Corpo de movimento configurável (cápsula, caixa, esfera e convexo), guias editáveis de câmera e prévia nativa sem iniciar o jogo. Jogador e Câmera continuam separados; a cápsula da 0.3.1 é migrada para o novo corpo. [Relatório](docs/v0.3.2.md).

## 0.3.1 — 2026-09-11

Inspetor refinado e autoria por objetos explícitos: componentes compatíveis em **+ Adicionar componente**, seções recolhíveis e câmera independente com controle vinculado ao personagem. [Relatório](docs/v0.3.1.md).

## 0.3.0 — 2026-09-11

Movimento 3D: consultas de forma com Rapier/Parry, controlador em primeira pessoa com entrada relativa, motor persistente com superfícies, postura e plataformas, perfis de parkour (pulos encadeados, deslize, sensores varridos), terceira pessoa protegida, nós de movimento tipados e o Laboratório 3D editável. [Relatório](docs/v0.3.0.md).

## 0.2.1 — 2026-09-09

Modelagem direta: gestos que aplicam um único comando de histórico, ajuste da última operação, borda interna com preservação de UV, extrusão pela normal e overlays de componentes em buffers GPU reutilizáveis. [Relatório](docs/v0.2.1.md).

## 0.2.0 — 2026-09-09

Malhas poligonais editáveis com criação paramétrica, extrusão, criação de face/aresta, alinhamento de vértices, corte em loop, bisturi e arredondamento. Pintura em malhas modeladas, ações de entrada, guia offline com receitas, migração segura de schema, avisos, escala de interface e gerenciamento de cenas. [Relatório](docs/v0.2.0.md).

## 0.1.3 — 2026-09-08

Otimizações com harness determinístico: índices por fase, transformações e grafos reutilizados, filtros de colisão antecipados. Distribuição como aplicativo portátil para Windows. [Medições](benchmarks/README.md).

## 0.1.2 — 2026-09-07

Edição de colisores e pivôs preservando animações existentes.

## 0.1.1 — 2026-09-07

Refinamentos de UX e desempenho.

## 0.1.0 — 2026-09-07

Primeira versão: editor e player em Rust com cenas 2D/3D, pintura PNG, animação rígida e lógica visual.
