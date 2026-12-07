param([switch]$GraphicsOnly, [string]$From = '')
$ErrorActionPreference = 'Stop'
$workspace = Split-Path $PSScriptRoot -Parent
Set-Location -LiteralPath $workspace
New-Item -ItemType Directory -Force -Path (Join-Path $workspace 'artifacts') | Out-Null
# Winit allows one event loop per process. Each test needs its own executable run.
$checks = @()
if (!$GraphicsOnly) {
    $checks += @(
        @('oxy_editor','native_body_offset_v0331'),
        @('oxy_editor','native_navigation_v033'),
        @('oxy_editor','native_ux_m1_workflow'),
        @('oxy_editor','native_inspector_v031'),
        @('oxy_editor','native_camera_body_v032'),
        @('oxy_editor','native_physics_v030_authoring'),
        @('oxy_editor','native_first_person_v030'),
        @('oxy_editor','native_ground_posture_v030'),
        @('oxy_editor','native_cameras_v030'),
        @('oxy_editor','native_movement_lab_v030'),
        @('oxy_editor','native_movement_scale_v030'),
        @('oxy_player','native_player_movement_v030'),
        @('oxy_editor','native_input_guide_workflow'),
        @('oxy_editor','native_game_variables_workflow'),
        @('oxy_editor','native_game_pause_workflow'),
        @('oxy_editor','native_mesh_foundation_workflow'),
        @('oxy_editor','native_direct_modeling_v021_workflow'),
        @('oxy_editor','native_basic_modeling_workflow'),
        @('oxy_editor','native_cut_bevel_workflow'),
        @('oxy_editor','native_bevel_inner_workflow'),
        @('oxy_editor','native_mesh_painting_workflow'),
        @('oxy_editor','native_estudio_unlocked_workflow'),
        @('oxy_editor','native_estudio_modeling_workflow'),
        @('oxy_editor','native_estudio_display_workflow'),
        @('oxy_editor','native_estudio_pieces_workflow'),
        @('oxy_editor','native_estudio_painting_workflow'),
        @('oxy_editor','native_estudio_uv_workflow'),
        @('oxy_editor','native_estudio_animation_workflow'),
        @('oxy_editor','native_estudio_proportional_workflow'),
        @('oxy_editor','native_estudio_curves_workflow'),
        @('oxy_editor','native_guide_recipes_workflow'),
        @('oxy_editor','native_layout_matrix_workflow'),
        @('oxy_editor','native_final_creation_workflow'),
        @('oxy_editor','native_spatial_workflow'),
        @('oxy_editor','native_editor_workflow'),
        @('oxy_editor','native_portable_home_workflow'),
        @('oxy_editor','native_agents_live_channel'),
        @('oxy_editor','native_agents_studio_live'),
        @('oxy_editor','native_scripts_card'),
        @('oxy_editor','native_scripts_viewer'),
        @('oxy_editor','native_guide_scripts'),
        @('oxy_editor','native_test_unfocused'),
        @('oxy_editor','native_library_tree'),
        @('oxy_editor','native_library_dialogs'),
        @('oxy_editor','native_library_organize'),
        @('oxy_editor','native_export_workflow'),
        @('oxy_player','native_player_portable_workflow'),
        @('oxy_player','native_player_game_pause_workflow'),
        @('oxy_player','native_player_final_authored_mesh')
    )
}
$checks += @(
    @('oxy_render','native_gpu_depth_texture_and_resize'),
    @('oxy_render','native_gpu_editable_mesh_equivalence'),
    @('oxy_render','native_gpu_component_overlay_depth_and_cache'),
    @('oxy_render','native_gpu_capture_collider_view_and_free_cameras'),
    @('oxy_render','native_gpu_display_modes_edges_and_reference'),
    @('oxy_render','native_gpu_a_piece_is_darker_past_the_marked_area'),
    @('oxy_mcp','native_screenshot_views_on_files')
)
$started = !$From
$completed = 0
foreach ($check in $checks) {
    $crate = $check[0]
    $test = $check[1]
    if ($test -eq $From) { $started = $true }
    if (!$started) { continue }
    if ($test -eq 'native_export_workflow') {
        # The editor exports with the player next to it: target/release/oxy_player.exe, current.
        & (Join-Path $PSScriptRoot 'cargo.ps1') build --release --locked -p oxy_player
        if ($LASTEXITCODE -ne 0) { throw "Falhou: build do oxy_player para $test" }
    }
    $arguments = @('test','--release','--locked','-p',$crate,$test,'--','--ignored','--nocapture')
    & (Join-Path $PSScriptRoot 'cargo.ps1') @arguments 2>&1 | Tee-Object -FilePath (Join-Path $workspace "artifacts/v021-final-$test.log")
    if ($LASTEXITCODE -ne 0) { throw "Falhou: $crate / $test" }
    $completed++
}
if (!$started) { throw "Teste inicial desconhecido: $From" }
Write-Host "QA nativo concluído: $completed testes em processos separados."
