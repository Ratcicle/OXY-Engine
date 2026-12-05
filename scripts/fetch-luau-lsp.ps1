param(
    # The folder the executable is kept in; by default .tools/luau-lsp-<version> in the repository.
    [string]$Destination = ''
)
# luau-lsp, which the MCP server runs (`luau-lsp analyze`) to check the scripts' types: the
# official 1.70.1 release, Windows x64. It goes in the engine's package, next to oxy-mcp.exe, and
# never in an exported game; the CI points OXY_LUAU_LSP at it before the tests.
#
# Prints the executable's full path, and only that, on the output; messages go to the host.
# Idempotent: a file already there with the pinned SHA-256 is kept without touching the network.
# A file there with another SHA-256 is refused and left as it is (this script never deletes a file
# it did not write in this run); a download whose SHA-256 differs is refused and deleted.
# Runs on Windows PowerShell 5.1 (a local package) and pwsh (the CI). This file is UTF-8 with a
# BOM, so 5.1 reads the accents of the messages as pwsh does.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$version = '1.70.1'
$asset = 'luau-lsp-win64.zip'
$url = "https://github.com/JohnnyMorganz/luau-lsp/releases/download/$version/$asset"
# The asset's SHA-256, the same as the digest GitHub publishes for it.
$zipSha256 = '64225b9738102a30de6ee09fb28e5a3827edc402ecf2a6364af570312468159f'
# The only file in the ZIP; byte for byte the bin/server.exe of the VS Code extension 1.70.1.
$entry = 'luau-lsp.exe'
$exeSha256 = '3c834f9402c82681ef2b8cc171c769f239eb094028bb31469296e1f0f4c489a6'
$exeBytes = 17826816

$workspace = Split-Path $PSScriptRoot -Parent
if (!$Destination) { $Destination = Join-Path $workspace ".tools/luau-lsp-$version" }
$folder = [IO.Path]::GetFullPath($(if ([IO.Path]::IsPathRooted($Destination)) { $Destination } else { Join-Path $workspace $Destination }))
$exe = Join-Path $folder $entry

function Get-Sha256([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }

if (Test-Path -LiteralPath $exe) {
    if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { throw "$exe não é um arquivo. / $exe is not a file." }
    $found = Get-Sha256 $exe
    if ($found -ne $exeSha256) {
        throw "O $entry em $folder tem SHA-256 $found, e o do luau-lsp $version é $exeSha256. Ele não foi apagado: confira de onde veio e apague-o para baixar de novo. / The $entry in $folder has SHA-256 $found, and luau-lsp $version's is $exeSha256. It was not deleted: check where it came from and delete it to download again."
    }
    Write-Host "luau-lsp $version já está em $exe (SHA-256 conferido)."
    Write-Output $exe
    return
}

New-Item -ItemType Directory -Path $folder -Force | Out-Null
# Everything this run writes goes first into a folder of its own, deleted at the end.
$work = Join-Path $folder ('.baixando-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
try {
    $zip = Join-Path $work $asset
    # Windows PowerShell 5.1 may start without TLS 1.2, which GitHub requires.
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    Write-Host "Baixando $url"
    try { Invoke-WebRequest -Uri $url -OutFile $zip -UseBasicParsing }
    catch { throw "Não foi possível baixar $url : $($_.Exception.Message) / Could not download $url : $($_.Exception.Message)" }
    $got = Get-Sha256 $zip
    if ($got -ne $zipSha256) {
        throw "O ZIP baixado de $url tem SHA-256 $got, e o esperado é $zipSha256; ele foi apagado. / The ZIP downloaded from $url has SHA-256 $got, and $zipSha256 was expected; it was deleted."
    }
    # Only the one entry the release has is read out of the ZIP, never extracted as a tree.
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        $names = @($archive.Entries | ForEach-Object { $_.FullName })
        if ($names.Count -ne 1 -or $names[0] -ne $entry) { throw "O ZIP deveria ter só $entry, e tem: $($names -join ', '). / The ZIP should hold only $entry, and holds: $($names -join ', ')." }
        $extracted = Join-Path $work $entry
        $source = $archive.Entries[0].Open()
        try {
            $target = [IO.File]::Open($extracted, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
            try { $source.CopyTo($target) } finally { $target.Dispose() }
        } finally { $source.Dispose() }
    } finally { $archive.Dispose() }
    $length = (Get-Item -LiteralPath $extracted).Length
    $got = Get-Sha256 $extracted
    if ($got -ne $exeSha256 -or $length -ne $exeBytes) {
        throw "O $entry do ZIP tem SHA-256 $got ($length bytes), e o esperado é $exeSha256 ($exeBytes bytes); ele foi apagado. / The ZIP's $entry has SHA-256 $got ($length bytes), and $exeSha256 ($exeBytes bytes) was expected; it was deleted."
    }
    # File.Move never replaces: a file that appeared meanwhile (another run sharing .tools, such
    # as a second worktree through its junction) stays. With the pinned SHA-256 it is accepted;
    # with another, this run fails without deleting it.
    $stored = $true
    try { [IO.File]::Move($extracted, $exe) }
    catch [IO.IOException] {
        if (!(Test-Path -LiteralPath $exe -PathType Leaf)) {
            throw "Não foi possível guardar $entry em $folder : $($_.Exception.Message) / Could not store $entry in $folder : $($_.Exception.Message)"
        }
        $found = Get-Sha256 $exe
        if ($found -ne $exeSha256) {
            throw "Outro $entry apareceu em $folder durante o download, com SHA-256 $found, e o do luau-lsp $version é $exeSha256. Ele não foi apagado: confira de onde veio e apague-o para baixar de novo. / Another $entry appeared in $folder during the download, with SHA-256 $found, and luau-lsp $version's is $exeSha256. It was not deleted: check where it came from and delete it to download again."
        }
        $stored = $false
    }
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
if ($stored) { Write-Host "luau-lsp $version guardado em $exe (SHA-256 conferido)." }
else { Write-Host "luau-lsp $version já está em $exe, guardado por outra execução (SHA-256 conferido)." }
Write-Output $exe
