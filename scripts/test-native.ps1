# An unknown or misspelt option stops here, before any window opens.
[CmdletBinding(PositionalBinding = $false)]
param(
    # full: every native check, before a release. short: the rows marked 'short' below.
    [ValidateSet('full', 'short')][string]$Suite = 'full',
    # Only these checks: whole names or parts of them, separated by commas. A whole name picks that
    # check alone; a part picks every check whose name has it.
    [string[]]$Only = @(),
    # Starts at this check (whole name) and leaves out the ones before it.
    [string]$From = '',
    # Only the checks that draw with the GPU and open no window.
    [switch]$GraphicsOnly,
    # Shows what would run, without compiling or running anything.
    [switch]$List,
    # Compiles what the suite needs and stops: run it before asking for the computer.
    [switch]$BuildOnly,
    # Seconds each check may take before its process is ended.
    [ValidateRange(1, 86400)][int]$TimeLimit = 180,
    # The folder of resumo.txt and the logs; by default a new one in target/qa/nativo.
    [string]$Out = ''
)
# The native suite: real windows and the GPU. One release build for the four crates, then the test
# executables called directly. It goes on after a failure and ends with exit code 1 if any check
# did not pass.
#
#   ./scripts/test-native.ps1 -BuildOnly             compile beforehand
#   ./scripts/test-native.ps1 -Suite short           day to day
#   ./scripts/test-native.ps1                        everything
#   ./scripts/test-native.ps1 -Only scripts,native_export_workflow
#
# Runs on Windows PowerShell 5.1 and pwsh 7. This file is UTF-8 with a BOM, so 5.1 reads the
# accents as pwsh does.
$ErrorActionPreference = 'Stop'
$workspace = Split-Path $PSScriptRoot -Parent

# Crate, test and, for the day to day, 'short'. They run in this order: the player's authored mesh
# reads the project native_final_creation_workflow writes. A test of oxy_editor compares this list
# with the code (native_qa/suite.rs) and names the measurements left out on purpose.
$checks = @(
    @('oxy_editor','native_body_offset_v0331'),
    @('oxy_editor','native_navigation_v033'),
    @('oxy_editor','native_ux_m1_workflow'),
    @('oxy_editor','native_inspector_v031'),
    @('oxy_editor','native_camera_body_v032'),
    @('oxy_editor','native_physics_v030_authoring'),
    @('oxy_editor','native_first_person_v030','short'),
    @('oxy_editor','native_ground_posture_v030'),
    @('oxy_editor','native_cameras_v030'),
    @('oxy_editor','native_movement_lab_v030'),
    @('oxy_editor','native_movement_scale_v030'),
    @('oxy_player','native_player_movement_v030'),
    @('oxy_editor','native_input_guide_workflow'),
    @('oxy_editor','native_game_variables_workflow'),
    @('oxy_editor','native_game_pause_workflow','short'),
    @('oxy_editor','native_mesh_foundation_workflow'),
    @('oxy_editor','native_direct_modeling_v021_workflow'),
    @('oxy_editor','native_basic_modeling_workflow'),
    @('oxy_editor','native_cut_bevel_workflow'),
    @('oxy_editor','native_bevel_inner_workflow'),
    @('oxy_editor','native_mesh_painting_workflow'),
    @('oxy_editor','native_estudio_unlocked_workflow'),
    @('oxy_editor','native_estudio_modeling_workflow','short'),
    @('oxy_editor','native_estudio_display_workflow'),
    @('oxy_editor','native_estudio_pieces_workflow'),
    @('oxy_editor','native_estudio_painting_workflow'),
    @('oxy_editor','native_estudio_uv_workflow','short'),
    @('oxy_editor','native_estudio_animation_workflow','short'),
    @('oxy_editor','native_estudio_proportional_workflow'),
    @('oxy_editor','native_estudio_curves_workflow'),
    @('oxy_editor','native_guide_recipes_workflow'),
    @('oxy_editor','native_layout_matrix_workflow','short'),
    @('oxy_editor','native_final_creation_workflow'),
    @('oxy_editor','native_spatial_workflow'),
    @('oxy_editor','native_editor_workflow','short'),
    @('oxy_editor','native_portable_home_workflow'),
    @('oxy_editor','native_agents_live_channel'),
    @('oxy_editor','native_agents_studio_live'),
    @('oxy_editor','native_scripts_card','short'),
    @('oxy_editor','native_scripts_viewer'),
    @('oxy_editor','native_guide_scripts'),
    @('oxy_editor','native_test_unfocused'),
    @('oxy_editor','native_library_tree','short'),
    @('oxy_editor','native_library_dialogs'),
    @('oxy_editor','native_library_organize'),
    @('oxy_editor','native_export_workflow','short'),
    @('oxy_player','native_player_portable_workflow','short'),
    @('oxy_player','native_player_game_pause_workflow','short'),
    @('oxy_player','native_player_final_authored_mesh'),
    @('oxy_render','native_gpu_depth_texture_and_resize','short'),
    @('oxy_render','native_gpu_editable_mesh_equivalence','short'),
    @('oxy_render','native_gpu_component_overlay_depth_and_cache','short'),
    @('oxy_render','native_gpu_selected_face_on_the_surface_never_hatches','short'),
    @('oxy_render','native_gpu_components_behind_a_thin_wall_stay_hidden','short'),
    @('oxy_render','native_gpu_edges_on_an_oblique_face_stay_on_the_surface_under_the_edges','short'),
    @('oxy_render','native_gpu_a_face_split_another_way_still_sits_on_the_surface','short'),
    @('oxy_render','native_gpu_capture_collider_view_and_free_cameras','short'),
    @('oxy_render','native_gpu_display_modes_edges_and_reference','short'),
    @('oxy_render','native_gpu_a_piece_is_darker_past_the_marked_area','short'),
    @('oxy_render','native_gpu_scene_backgrounds','short'),
    @('oxy_mcp','native_screenshot_views_on_files','short')
)
# Exe, Path (the name with its module) and Order come from the executables, after the build.
$tests = @($checks | ForEach-Object { [pscustomobject]@{ Crate = $_[0]; Name = $_[1]; Short = $_[2] -eq 'short'; Exe = ''; Path = ''; Order = 0 } })

# ---- What to run ----

if ($Suite -eq 'short') { $tests = @($tests | Where-Object { $_.Short }) }
if ($GraphicsOnly) { $tests = @($tests | Where-Object { $_.Crate -in 'oxy_render', 'oxy_mcp' }) }
# "powershell -File" gives a,b as one text.
$wanted = @($Only | ForEach-Object { $_ -split ',' } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
if ($PSBoundParameters.ContainsKey('Only') -and !$wanted) { throw 'O -Only veio sem nenhum nome.' }
if ($wanted) {
    $picked = @()
    foreach ($part in $wanted) {
        $found = @($tests | Where-Object { $_.Name -eq $part })
        if (!$found) { $found = @($tests | Where-Object { $_.Name.IndexOf($part, [StringComparison]::OrdinalIgnoreCase) -ge 0 }) }
        if (!$found) { throw "Nenhum teste desta escolha tem '$part' no nome. Use -List para ver os nomes." }
        $picked += $found.Name
    }
    $tests = @($tests | Where-Object { $_.Name -in $picked })
}
if ($From) {
    $first = [Array]::IndexOf([string[]]$tests.Name, $From)
    if ($first -lt 0) { throw "Teste inicial desconhecido: $From. Use -List para ver os nomes." }
    $tests = @($tests | Select-Object -Skip $first)
}
# A check with a window has a process of its own: winit allows one event loop per process, and some
# flows set environment variables. The GPU proofs open no window and share one.
$runs = @()
foreach ($test in $tests) {
    $name = if ($test.Crate -eq 'oxy_render') { 'native_gpu' } else { $test.Name }
    $run = $runs | Where-Object { $_.Name -eq $name }
    if ($run) { $run.Tests += $test } else { $runs += [pscustomobject]@{ Name = $name; Tests = @($test) } }
}
$suiteName = if ($Suite -eq 'short') { 'curta' } else { 'completa' }
$count = "$($tests.Count) teste(s) em $($runs.Count) processo(s)"
if ($List) {
    foreach ($run in $runs) {
        if ($run.Name -eq 'native_gpu') { 'native_gpu (oxy_render, um processo só, sem janela)'; $run.Tests | ForEach-Object { "    $($_.Name)" } }
        else { "$($run.Name) ($($run.Tests[0].Crate))" }
    }
    "Suíte ${suiteName}: $count. Nada foi compilado nem aberto."
    exit 0
}

# ---- Running one executable ----

# How libtest ends a test: on its line ("test x ... ok"), or alone after what the test printed.
$finished = '(?:^|^test .*\.\.\. )(ok|FAILED)$'

# The test's process and the ones it opened, such as the exported game.
function Stop-Tree($Process) {
    $ErrorActionPreference = 'Continue'
    & taskkill.exe /T /F /PID $Process.Id *> $null
    if (!$Process.WaitForExit(5000)) { try { $Process.Kill() } catch { } }
}
# Runs it to the end, writing both outputs to $Log as they come. The time limit starts again at each
# test the executable finishes. Returns the lines of the standard output, each with its second.
function Invoke-TestExe([string]$Exe, [string]$Arguments, [string]$Folder, [string]$Log, [int]$Limit) {
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $Exe
    $info.Arguments = $Arguments
    $info.WorkingDirectory = $Folder
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardOutputEncoding = [Text.Encoding]::UTF8
    $info.StandardErrorEncoding = [Text.Encoding]::UTF8
    $lines = New-Object Collections.Generic.List[object]
    $timedOut = $false
    $process = $null
    $writer = if ($Log) { New-Object IO.StreamWriter($Log, $false, (New-Object Text.UTF8Encoding($true))) }
    try {
        if ($writer) { $writer.AutoFlush = $true }
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $process = [Diagnostics.Process]::Start($info)
        $readers = @($process.StandardOutput, $process.StandardError)
        $reads = @($readers[0].ReadLineAsync(), $readers[1].ReadLineAsync())
        $deadline = [double]$Limit
        $closing = $null
        while ($true) {
            # Short waits, so Ctrl+C reaches this script. (.Count: an array with only a 0 is false.)
            $open = @(0, 1 | Where-Object { $reads[$_] })
            if ($open.Count) { $ready = [Threading.Tasks.Task]::WaitAny([Threading.Tasks.Task[]]@($open | ForEach-Object { $reads[$_] }), 200) }
            else { $ready = -1; $null = $process.WaitForExit(200) }
            $now = $clock.Elapsed.TotalSeconds
            if ($ready -ge 0) {
                $at = $open[$ready]
                $text = if ($reads[$at].Status -eq 'RanToCompletion') { $reads[$at].Result }
                if ($null -eq $text) { $reads[$at] = $null }
                else {
                    if ($writer) { $writer.WriteLine($text) }
                    if ($at -eq 0) {
                        $lines.Add([pscustomobject]@{ Text = $text; Second = $now })
                        if (!$timedOut -and $text -cmatch $finished) { $deadline = $now + $Limit }
                    }
                    $reads[$at] = $readers[$at].ReadLineAsync()
                }
            }
            if ($process.HasExited) {
                if (!$open.Count) { break }
                # A program the test opened may keep the outputs open: what is left has 3 seconds.
                if ($null -eq $closing) { $closing = $now + 3 } elseif ($now -gt $closing) { break }
            } elseif (!$timedOut -and $now -gt $deadline) {
                $timedOut = $true
                if ($writer) { $writer.WriteLine("[test-native.ps1] Passou do limite de $Limit s: processo encerrado.") }
                Stop-Tree $process
            } elseif ($timedOut -and $now -gt $deadline + 30) { break }
        }
        [pscustomobject]@{ Lines = $lines; Seconds = $clock.Elapsed.TotalSeconds; ExitCode = $(if ($process.HasExited) { $process.ExitCode } else { -1 }); TimedOut = $timedOut }
    } finally {
        if ($process -and !$process.HasExited) { Stop-Tree $process }
        if ($writer) { $writer.Dispose() }
    }
}
# The state and the seconds of each test of a run, in the order they ran.
function Get-Results($Run, $Outcome) {
    $states = @{}
    $current = ''
    $before = 0.0
    foreach ($line in $Outcome.Lines) {
        if ($line.Text -cmatch '^test (\S+) \.\.\. ') { $current = $Matches[1] }
        if ($current -and $line.Text -cmatch $finished) {
            $states[$current] = @($(if ($Matches[1] -ceq 'ok') { 'ok' } else { 'FALHOU' }), ($line.Second - $before))
            $before = $line.Second
            $current = ''
        }
    }
    $total = $Run.Tests.Count
    $passed = $Outcome.ExitCode -eq 0 -and !$Outcome.TimedOut -and @($Outcome.Lines | Where-Object { $_.Text -cmatch "^test result: ok\. $total passed" }).Count -eq 1
    # What stopped the process goes to the first test without a result; the ones after it never ran.
    $stopped = if ($Outcome.TimedOut) { 'TEMPO ESGOTADO' } elseif ($Outcome.ExitCode -ne 0) { "FALHOU (código $($Outcome.ExitCode))" } else { 'NÃO RODOU' }
    $results = @()
    foreach ($test in $Run.Tests) {
        $state, $seconds = $states[$test.Path]
        if ($passed) { $state = 'ok' }
        elseif (!$state) {
            $state = $stopped
            $seconds = $Outcome.Seconds - $before
            $before = $Outcome.Seconds
            $stopped = 'NÃO RODOU'
        }
        if ($total -eq 1) { $seconds = $Outcome.Seconds }
        $results += [pscustomobject]@{ Name = $test.Name; State = $state; Seconds = [double]$seconds; Run = $Run.Name }
    }
    # Every test passed and the process still ended badly.
    if (!$passed -and !($results | Where-Object { $_.State -ne 'ok' })) { $results[-1].State = $stopped }
    $results
}

Push-Location -LiteralPath $workspace
try {
    # ---- One build ----

    # The four crates together, so oxy_render and the core compile once. --tests also makes
    # target/release/oxy_player.exe, which the export check needs next to the editor; without
    # --lib --bins --tests Cargo would link the examples too. cargo.ps1 leaves MinGW in the PATH of
    # this process, so the executables have it as well.
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $arguments = @('test', '--release', '--locked', '-p', 'oxy_editor', '-p', 'oxy_player', '-p', 'oxy_render', '-p', 'oxy_mcp', '--lib', '--bins', '--tests', '--no-run', '--message-format=json-render-diagnostics')
    $build = & (Join-Path $PSScriptRoot 'cargo.ps1') @arguments
    if ($LASTEXITCODE -ne 0) { throw 'Falha no build da suíte nativa.' }
    $executables = @{}
    $player = ''
    foreach ($line in $build) {
        if ($line -notlike '*"executable":"*') { continue }
        $record = $line | ConvertFrom-Json
        if ($record.profile.test) { $executables[(Split-Path (Split-Path $record.manifest_path -Parent) -Leaf)] += @($record.executable) }
        elseif ($record.target.name -eq 'oxy_player') { $player = $record.executable }
    }
    if (!$player -or !(Test-Path -LiteralPath $player)) { throw 'O build não deixou o oxy_player.exe, que o teste de exportação usa.' }
    # Each name with its module, from the executables' own lists: --list runs no test.
    foreach ($crate in @($tests.Crate | Select-Object -Unique)) {
        foreach ($exe in $executables[$crate]) {
            $listed = Invoke-TestExe $exe '--list --ignored' (Join-Path $workspace "crates/$crate") '' 60
            if ($listed.TimedOut -or $listed.ExitCode -ne 0) { throw "$exe não listou os testes." }
            $order = 0
            foreach ($line in $listed.Lines) {
                if ($line.Text -notmatch '^((?:\S+::)?(\w+)): test$') { continue }
                $path, $name = $Matches[1], $Matches[2]
                $order++
                $tests | Where-Object { $_.Crate -eq $crate -and $_.Name -eq $name } | ForEach-Object { $_.Exe = $exe; $_.Path = $path; $_.Order = $order }
            }
        }
    }
    $missing = @($tests | Where-Object { !$_.Exe })
    if ($missing) { throw "Fora dos testes compilados: $($missing.Name -join ', ')." }
    $buildTime = 'build em {0:N0} s' -f $clock.Elapsed.TotalSeconds
    if ($BuildOnly) {
        Write-Host "Suíte $suiteName pronta ($buildTime): $count. Nenhum teste rodou."
        exit 0
    }

    # ---- The run ----

    if (!$Out) { $Out = "target/qa/nativo/$(Get-Date -Format yyyyMMdd-HHmmss)" }
    $logs = [IO.Path]::GetFullPath($(if ([IO.Path]::IsPathRooted($Out)) { $Out } else { Join-Path $workspace $Out }))
    New-Item -ItemType Directory -Force -Path $logs | Out-Null
    $summary = Join-Path $logs 'resumo.txt'
    function Write-Summary([string]$Text) {
        Write-Host $Text
        Add-Content -LiteralPath $summary -Value $Text -Encoding utf8
    }
    Set-Content -LiteralPath $summary -Value '' -NoNewline -Encoding utf8
    Write-Summary "Suíte ${suiteName}: $count ($buildTime). Início $(Get-Date -Format HH:mm:ss)."
    $clock.Restart()
    $results = @()
    foreach ($run in $runs) {
        $run.Tests = @($run.Tests | Sort-Object Order)
        $test = $run.Tests[0]
        $arguments = "$($run.Tests.Path -join ' ') --exact --ignored --nocapture"
        if ($run.Name -eq 'native_gpu') { $arguments += ' --test-threads=1' }
        $outcome = Invoke-TestExe $test.Exe $arguments (Join-Path $workspace "crates/$($test.Crate)") (Join-Path $logs "$($run.Name).log") $TimeLimit
        foreach ($result in @(Get-Results $run $outcome)) {
            $results += $result
            Write-Summary ('{0}  {1}  {2:N1} s' -f $result.State, $result.Name, $result.Seconds)
        }
    }
    $failed = @($results | Where-Object { $_.State -ne 'ok' })
    Write-Summary ('Fim {0}: {1} de {2} passaram em {3:N0} s.' -f (Get-Date -Format HH:mm:ss), ($results.Count - $failed.Count), $results.Count, $clock.Elapsed.TotalSeconds)
    foreach ($result in $failed) { Write-Summary "$($result.State)  $($result.Name)  $(Join-Path $logs "$($result.Run).log")" }
    Write-Host "Resumo em $summary"
    if ($failed) { exit 1 }
    exit 0
} finally { Pop-Location }
