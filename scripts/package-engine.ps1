param(
    [string]$Destination = '',
    [string]$BinaryDirectory = '',
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
$workspace = Split-Path $PSScriptRoot -Parent
$version = [regex]::Match((Get-Content -LiteralPath (Join-Path $workspace 'Cargo.toml') -Raw), '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value.Replace("+patch.", ".")
if (!$Destination) { $Destination = "dist/OXY-Engine-$version-windows-x64" }
$destinationPath = [IO.Path]::GetFullPath($(if ([IO.Path]::IsPathRooted($Destination)) { $Destination } else { Join-Path $workspace $Destination }))
& (Join-Path $PSScriptRoot 'package.ps1') -Project 'examples/validacao' -Destination $destinationPath -IncludeEditor -SkipBuild:$SkipBuild -BinaryDirectory $BinaryDirectory
$editor = Join-Path $destinationPath 'OXY Engine.exe'
$metadata = [Diagnostics.FileVersionInfo]::GetVersionInfo($editor)
if ($metadata.ProductName -ne 'OXY Engine' -or $metadata.ProductVersion -ne $version) {
    throw "Executável incorreto ou antigo: $($metadata.ProductName) $($metadata.ProductVersion); esperado OXY Engine $version."
}
Copy-Item -LiteralPath (Join-Path $workspace 'LICENSE') -Destination $destinationPath
# MCP server for AI agents, next to the editor.
if (!$SkipBuild) {
    & (Join-Path $PSScriptRoot 'cargo.ps1') build -p oxy_mcp --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Build do oxy-mcp falhou.' }
}
$binaryRoot = if ($BinaryDirectory) { [IO.Path]::GetFullPath($(if ([IO.Path]::IsPathRooted($BinaryDirectory)) { $BinaryDirectory } else { Join-Path $workspace $BinaryDirectory })) } else { Join-Path $workspace 'target/release' }
$mcp = Join-Path $binaryRoot 'oxy-mcp.exe'
if (!(Test-Path -LiteralPath $mcp -PathType Leaf)) { throw "Servidor MCP não encontrado: $mcp" }
Copy-Item -LiteralPath $mcp -Destination (Join-Path $destinationPath 'oxy-mcp.exe') -Force
# luau-lsp, which the MCP server runs to check the scripts' types, goes next to oxy-mcp.exe, where
# script_types.rs looks for it: fetched once into .tools with its SHA-256 checked (with or without
# -SkipBuild; no network when it is there already). Its LEIA-ME and third-party notices go in
# ferramentas, which only this package carries: an exported game takes the player alone (and the
# texts of licenses), never luau-lsp.
$fetched = @(& (Join-Path $PSScriptRoot 'fetch-luau-lsp.ps1'))
if ($fetched.Count -ne 1 -or !(Test-Path -LiteralPath $fetched[0] -PathType Leaf)) { throw "A busca do luau-lsp não devolveu um executável: $($fetched -join ', ')" }
$luauLsp = $fetched[0]
Copy-Item -LiteralPath $luauLsp -Destination (Join-Path $destinationPath 'luau-lsp.exe') -Force
$tools = Join-Path $destinationPath 'ferramentas'
New-Item -ItemType Directory -Path $tools -Force | Out-Null
Get-ChildItem -LiteralPath (Join-Path $workspace 'ferramentas') -File | ForEach-Object {
    Copy-Item -LiteralPath $_.FullName -Destination $tools
}
$lab = Join-Path $destinationPath 'laboratorio-3d'
New-Item -ItemType Directory -Path $lab -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $workspace 'examples/laboratorio-3d/project.oxy.json') -Destination $lab
# OXY Parkour, which the home screen opens as a copy: the project's folder as the Library sees
# it (sounds, models and scripts in their folders), never what stays out of a project: entries
# starting with a dot (OXY's own .oxy, with the agent's copies and the backups, .vscode,
# .luaurc), backups next to the project file, links, another project or an exported game inside
# it and the files Windows and text editors leave.
$parkourSource = Join-Path $workspace 'examples/parkour'
$parkour = Join-Path $destinationPath 'parkour'
function Copy-ProjectTree([string]$From, [string]$To, [bool]$Root) {
    New-Item -ItemType Directory -Path $To -Force | Out-Null
    foreach ($item in Get-ChildItem -LiteralPath $From -Force) {
        $name = $item.Name
        if ($name.StartsWith('.') -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { continue }
        if ($item.PSIsContainer) {
            if (!(Test-Path -LiteralPath (Join-Path $item.FullName 'project.oxy.json')) -and !(Test-Path -LiteralPath (Join-Path $item.FullName 'data/export.oxy.json'))) { Copy-ProjectTree $item.FullName (Join-Path $To $name) $false }
            continue
        }
        if ($Root -and ($name -like 'project.oxy.json.*' -or $name -eq 'export.oxy.json')) { continue }
        if ($name -in @('Thumbs.db', 'desktop.ini') -or $name.StartsWith('~$') -or $name.EndsWith('~') -or $name -match '\.(tmp|swp|bak)$') { continue }
        Copy-Item -LiteralPath $item.FullName -Destination (Join-Path $To $name)
    }
}
Copy-ProjectTree $parkourSource $parkour $true
# This file is UTF-8 with a BOM, so Windows PowerShell 5.1 (a local package) reads the accents of
# the text below as pwsh (the CI package) does.
$instructions = @"
OXY Engine $version — Windows x64 portátil

Extraia o ZIP inteiro em uma pasta gravável e abra OXY Engine.exe.
Não é necessário instalar Rust, Cargo ou usar um arquivo .cmd.
Windows 10/11 x64 e um driver gráfico compatível com DirectX 12 ou Vulkan.

Novo projeto: escolha a primeira cena 2D/3D e use Salvar para escolher sua pasta.
Abrir projeto: escolha project.oxy.json de um projeto existente.
Projetos recentes: lista local em %LOCALAPPDATA%\OXY Engine.
Projeto de exemplo: sala 2D, oficina 3D e cartas; Salvar cria sua cópia.
Laboratório 3D · movimento: pista editável; WASD, mouse, Espaço, Shift e C.
V alterna primeira/terceira pessoa; Q muda ombro; R retorna ao checkpoint.
OXY Parkour: jogo completo em primeira pessoa (menu, pista, pausa, recorde e música),
aberto como cópia, em pastas (Pista, Menu e Comum) e com a lógica em scripts Luau;
R volta ao checkpoint e Esc abre o menu de pausa do jogo.
Jogador e Câmera principal são objetos separados, ligados pelo Alvo da câmera.
Personagem 3D > Corpo de movimento: escolha cápsula, caixa, esfera ou convexo.
Deslocamento local alinha a colisão sem mover a raiz ou a aparência.
Editar posição do corpo oferece alças X/Y/Z; Esc cancela, Ctrl+Z desfaz.
Selecione uma câmera e arraste olhos/distância/ombro. Visualização > Câmeras oferece
guias e prévia nativa, com Fixar, tamanho, enquadramento e postura agachada.
Na vista de edição 3D, segure RMB: mouse olha, WASD move, E sobe, C desce, Shift acelera,
Ctrl reduz a velocidade e a roda ajusta a base. Solte RMB para voltar a W/E/R.
Interface guarda velocidade e sensibilidade locais; a câmera de jogo não muda.
Propriedades mostra os componentes presentes; + Adicionar componente oferece
as opções compatíveis. Na Hierarquia, arraste para definir parentesco e use
o botão direito para duplicar, agrupar, excluir ou salvar hierarquia como modelo.
Scripts em Luau: a lógica do jogo fica em arquivos .luau nas pastas do projeto,
escritos no VS Code ou por um agente de IA (veja Agentes de IA, abaixo). O cartão
Scripts, nas Propriedades, anexa, liga e desliga os scripts do objeto; Ver código
mostra o script, só para leitura, e um erro de script no Console abre a linha que
falhou. Um script salvo durante o teste é recarregado sem parar o teste.
Biblioteca: as pastas reais do projeto; renomear, mover e excluir ali mudam os
arquivos no disco, e Ctrl+Z desfaz.
Lógica: os nós continuam funcionando, com o selo Nós (legado); selecione um objeto,
adicione nós pelo catálogo e ligue saídas a entradas.
Guia (ou Ajuda > Guia, F1): aprenda a escrever scripts, consulte a API e os nós e abra
cópias das receitas editáveis, sete em script e catorze em nós, disponíveis offline
dentro do executável.
Estúdio: em Modelagem, crie formas e edite faces/arestas/vértices; em Pintura e
Animação, pinte e anime peças rígidas. Soltar a alça aplica a edição; Esc
cancela o gesto inteiro. Última operação ajusta o mesmo comando. Shift+U cria
borda interna; Shift+E extruda. Ctrl+caixa soma componentes, inclusive ocultos.
F1 abre ajuda contextual.
Interface: ajuste a escala pendente e clique Aplicar; Cancelar mantém a atual.
Mantenha as pastas data e parkour ao lado dos executáveis.

Agentes de IA (MCP): oxy-mcp.exe é um servidor MCP que deixa agentes como o Claude
ler, editar, testar e capturar projetos da OXY. No Claude Code, registre com
  claude mcp add oxy -- "<pasta da OXY>\oxy-mcp.exe"
No editor, ligue Permitir agentes de IA em Preferências do editor (Interface: 100%,
na barra de status). Com o projeto aberto, as mudanças do agente aparecem na hora,
entram no histórico como "Agente: ..." e podem ser desfeitas com Ctrl+Z; quem salva
é você. Sem o editor aberto, o agente edita os arquivos do projeto e guarda o projeto
como estava antes da primeira mudança de cada sessão em .oxy\agente. O agente também
escreve, confere, anexa e testa scripts.
O luau-lsp.exe (luau-lsp 1.70.1, licença MIT), ao lado do oxy-mcp.exe, confere os
tipos dos scripts para o agente: o servidor MCP só roda o luau-lsp analyze, que não
usa a rede, e o luau-lsp nunca vai num jogo exportado. Veja ferramentas\LEIA-ME.txt,
com os avisos de terceiros.

oxy_player.exe é o runtime separado de jogos exportados. Neste pacote,
abre os dados de exemplo; os painéis de edição pertencem apenas ao editor.
Projetos antigos (schema 1 a 5) são convertidos em memória, sem alterar o original
ao abrir. O primeiro salvamento abre Organizar o projeto em pastas, que mostra o que
vai para onde e guarda antes uma cópia completa do projeto em .oxy\backup.
O schema 6 requer OXY Engine 0.7 ou mais recente: a 0.6.x e versões anteriores
não abrem projetos salvos pela 0.7.
Sem instalador, atualização automática ou assinatura digital.
"@
[IO.File]::WriteAllText((Join-Path $destinationPath 'LEIA-ME.txt'), $instructions, [Text.Encoding]::UTF8)
# Backups an agent leaves next to a project (project.oxy.json.agente.bak) stay out of the ZIP.
Get-ChildItem -LiteralPath $destinationPath -Recurse -File -Filter '*.agente.bak' | Remove-Item -Force
$zip = "$destinationPath.zip"
$temporaryZip = "$destinationPath.$([Guid]::NewGuid()).zip"
Compress-Archive -LiteralPath $destinationPath -DestinationPath $temporaryZip -CompressionLevel Optimal
# File replacement preserves the prior ZIP if compression or replacement fails.
if (Test-Path -LiteralPath $zip) { [IO.File]::Replace($temporaryZip, $zip, "$zip.previous", $true) }
else { [IO.File]::Move($temporaryZip, $zip) }
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText("$zip.sha256", "$hash  $([IO.Path]::GetFileName($zip))`n", [Text.Encoding]::ASCII)
Write-Host "ZIP portátil: $zip"
