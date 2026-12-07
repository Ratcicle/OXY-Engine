# OXY Engine

Editor e runtime de jogos desktop escritos em Rust, sem outra engine como núcleo. Um mesmo projeto reúne cenas 2D/3D, modelagem por peças e polígonos, pintura de texturas PNG, animação rígida, física de personagem e scripts em Luau. O editor e o player compartilham egui/eframe 0.33.3 e wgpu 27.0.1.

![Editor da OXY Engine com o Laboratório 3D aberto](assets/screenshots/editor.png)

**Versão atual: 0.7.2.** Veja as novidades no [CHANGELOG](CHANGELOG.md), o uso detalhado no [guia do editor](docs/guia-do-editor.md) e os próximos passos no [roadmap](docs/roadmap.md).

## O que ela faz

- **Cenas 2D e 3D** com hierarquia, grupos, câmeras, fundo com o céu da OXY ou uma cor, interface de jogo (texto, imagem, botão, barra) e importação de PNG/WAV.
- **Modelagem** no Estúdio, com vistas ortográficas e imagem de referência: primitivas paramétricas e malhas poligonais, com extrusão, borda interna, corte em loop, bisturi, arredondamento que segue curvas e quinas côncavas, encaixe, seleção em loop, mesclar, dissolver, espelhar, dar espessura, edição proporcional, separar e unir peças e curvas desenhadas que viram placas ou peças de torno.
- **Pintura** direto na imagem ou na superfície da peça: pincel e borracha com opacidade, suavidade e forma, Preencher por vizinhos, face, peça ou cor, carimbo, gradiente, formas e seleção de área para mover, copiar e colar pixels, paleta salva no projeto, zoom e tamanho livre da textura.
- **Editor de UV** com ilhas, faces e pontos, caixa de transformação, Auto UV, Desdobrar por ângulo, projeção da vista e a pintura que acompanha as faces.
- **Animação** rígida por peças, com timeline, quadros-chave e eventos: edição de vários quadros, zoom no tempo, curva Suave, copiar, colar e espelhar a pose, gravar ao mover, espelhar ao vivo, fantasmas e rastro.
- **Scripts em Luau**, o jeito principal de fazer a lógica: arquivos `.luau` nas pastas do projeto, escritos por você no VS Code (com a extensão luau-lsp e os tipos da API que a OXY prepara) ou por um agente de IA pelo MCP. A OXY anexa os scripts aos objetos, mostra o código e os erros com o arquivo e a linha e recarrega o script no meio do teste. Ações de entrada, variáveis do jogo, progresso salvo e menu de pausa valem para os scripts; a lógica por nós das versões anteriores continua rodando, como legado.
- **Guia** offline: como escrever scripts, a referência das 175 funções da API e receitas prontas, em script e em nós.
- **Biblioteca** em lista ou em ícones, com as pastas reais do projeto: imagens, sons, modelos e scripts juntos como você quiser, cada arquivo com o nome que você vê; renomear e mover na OXY muda o disco, com Ctrl+Z. Uma cópia de um modelo, mudada na cena, pode atualizar o modelo.
- **Som** com mixador próprio: música e efeitos em canais, loops com transição e volumes pela lógica.
- **Personagem 3D** com corpo de movimento configurável, câmeras em primeira/terceira pessoa, plataformas móveis que levam o personagem também quando giram e um laboratório de movimento editável.
- **Jogos exportados** pelo editor: uma pasta com o executável do jogo (o player, `oxy_player.exe`, com o nome do jogo), os dados e as licenças, para distribuir só o jogo, sem o editor.
- **OXY Parkour**, um jogo completo em primeira pessoa (menu, pista, cronômetro, pausa, recorde salvo e música) feito com os componentes da engine e 16 scripts em Luau, organizado nas pastas `Pista/`, `Menu/` e `Comum/`, que abre como exemplo na tela inicial.
- **Agentes de IA** pelo servidor MCP (`oxy-mcp.exe`): leem, editam, escrevem os scripts e conferem os tipos deles, trazem modelos de outro projeto, modelam, pintam e animam com as ferramentas do Estúdio, testam (com um bot que percorre a fase) e capturam o projeto (também nas vistas do Estúdio e sobre as UVs, sem rodar o jogo), ao vivo no editor e com as edições desfazíveis, e criam projetos e exportam o jogo quando você pede. Veja [Agentes de IA (MCP)](docs/agentes-mcp.md).

## Baixar e abrir

Requisitos: Windows 10/11 x64, driver gráfico atualizado e GPU compatível com DirectX 12 ou Vulkan.

1. Baixe o ZIP da [última Release](https://github.com/Ratcicle/OXY-Engine/releases/latest) e extraia tudo em uma pasta gravável.
2. Abra **`OXY Engine.exe`**. Mantenha as pastas `data` e `parkour` junto dos executáveis.
3. Na tela inicial, escolha **Novo projeto**, **Abrir projeto**, **OXY Parkour**, **Projeto de exemplo** ou **Laboratório 3D · movimento**.

Os exemplos abrem como cópias seguras. Projetos recentes e preferências ficam em `%LOCALAPPDATA%/OXY Engine`, fora do projeto.

## Compilar

Instale Rust **1.92.0** com rustfmt e Clippy, e as ferramentas C++/Windows SDK para MSVC (ou MinGW-w64 completo). O Luau, que roda os scripts, é C++: no MSVC, defina `LUAU_CXXFLAGS=/EHsc` antes de compilar; no MinGW, o `.cargo/config.toml` do repositório já liga a `libstdc++` estática, desde que o cargo rode de dentro do repositório. As demais notas de build estão em [AGENTS.md](AGENTS.md). Na raiz do repositório:

```powershell
cargo run --locked -p oxy_editor
cargo run --locked -p oxy_editor -- examples/validacao/project.oxy.json
cargo run --locked -p oxy_player -- examples/validacao/project.oxy.json
cargo build --workspace --release --locked
```

Nesta máquina, `scripts/cargo.ps1` configura o compilador GNU preparado; passe os argumentos como vetor:

```powershell
./scripts/cargo.ps1 @('run','--locked','-p','oxy_editor','--','examples/validacao/project.oxy.json')
```

## Estrutura

| Crate | Papel |
|---|---|
| `oxy_core` | Documentos, persistência, migração, geometria, física, runtime, scripts em Luau (pelo `mlua`) e grafo de lógica. Sem GPU nem interface. |
| `oxy_render` | Renderer wgpu, seleção, interface de jogo e tema visual compartilhado. |
| `oxy_audio` | Som do editor e do player: o dispositivo de saída (cpal) e um mixador próprio. |
| `oxy_editor` | O editor (`OXY Engine.exe`). |
| `oxy_player` | O runtime dos jogos (`oxy_player.exe`). |
| `oxy_mcp` | O servidor MCP para agentes de IA (`oxy-mcp.exe`). |

## Verificar e distribuir

```powershell
cargo fmt --all --check
cargo build --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
# Testes nativos (Windows e GPU): abrem janelas. Capturas e resumo vão para target/qa/.
# -BuildOnly só compila, -List só mostra a lista e -Suite short roda a suíte curta.
./scripts/test-native.ps1
# Engine portátil: editor + player + exemplos. -SkipBuild reutiliza o release já compilado.
# Baixa uma vez o luau-lsp 1.70.1 (scripts/fetch-luau-lsp.ps1, SHA-256 conferido) para .tools/.
./scripts/package-engine.ps1
./scripts/test-portable.ps1 -Zip './dist/OXY-Engine-0.7.2-windows-x64.zip'
```

Para exportar um jogo, use o editor: **Projeto → Exportar jogo…** cria `<Destino>\<Nome do jogo>` com `<Nome do jogo>.exe`, a pasta `data`, as licenças e um `LEIA-ME.txt`, e confere o jogo (que ele abre e roda) antes de pôr a pasta no lugar; uma exportação anterior do mesmo jogo só é substituída depois disso. O título, a janela e a tela cheia do jogo ficam no projeto. `scripts/package.ps1` continua sendo o empacotador da engine, usado pelo `package-engine.ps1`, e o `test-portable.ps1` roda `oxy_player.exe --verificar` nos dados do pacote.

Os testes nativos e as medições gravam capturas e relatórios em `target/qa/` (ou na pasta de `OXY_QA_DIR`). Benchmarks e comparações estão descritos em [`benchmarks/README.md`](benchmarks/README.md).

O ZIP da engine leva também o `luau-lsp.exe` (luau-lsp 1.70.1), ao lado do `oxy-mcp.exe`, com que o servidor MCP confere os tipos dos scripts do agente; o LEIA-ME e os avisos de terceiros dele ficam na pasta `ferramentas/`, que só o pacote da engine leva: um jogo exportado nunca leva o luau-lsp.

O CI (`ci.yml`) verifica formatação, build (com o Luau compilado com `/EHsc`), testes (com o luau-lsp baixado e conferido, para os testes de tipos) e Clippy. `portable-windows.yml` gera o ZIP x64 com SHA-256: artifact em pushes para `main` e anexo de Release em tags `v*` que correspondem à versão do workspace. Não há instalador, atualizador automático ou assinatura digital.

## Compatibilidade

O formato atual dos projetos é **schema_version 6**, da 0.7, que acrescenta a lista de scripts de cada objeto e organiza o projeto em pastas, com cada modelo num arquivo `.modelo.json`. Documentos de versões anteriores são migrados em memória sem mudar IDs; o primeiro salvamento organiza o projeto em pastas, depois de guardar uma cópia completa dele em `.oxy/backup/`. Versões futuras ou inválidas são recusadas, e a 0.6.x e versões anteriores não abrem projetos salvos pela 0.7. A 0.7.1 continua no formato 6, mas a 0.7.0 não abre um projeto que use o que veio depois dela: as formas Toro, Disco, Icosfera ou Cubo chanfrado ainda paramétricas, um quadro-chave Suave, uma paleta do projeto com cores, que impede o projeto inteiro de abrir, ou uma face dobrada, como as que ficam ao mover pontos ou, às vezes, na ponta de um degrau estreito do Arredondar (uma forma, um quadro Suave ou uma face dobrada num modelo deixam indisponível só esse modelo). Os limites de cada ferramenta estão no [guia do editor](docs/guia-do-editor.md#compatibilidade-e-domínio-suportado).

## Licença

[MIT](LICENSE). As licenças de terceiros estão em [`licenses/`](licenses/); as do luau-lsp, que vai só no pacote da engine, em [`ferramentas/`](ferramentas/).
