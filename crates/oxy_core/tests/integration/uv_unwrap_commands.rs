//! uv_edit unwrap as agents give it to oxy_apply, and the seams oxy_studio uv reads: the
//! command is the core unfold, its answer tells the islands and the density, the seams come
//! from an edge select (`{"from": N}` too) or from the splits the UVs have now, the paint goes
//! along or stays, one undo step takes the UVs and the pixels back, and every refusal names its
//! field. Auto UV stays as it was (see `uv_unfold::auto_layout_lays_out_bit_for_bit_as_before_the_unfold`).
use oxy_core::{
    command::{self, CommandError},
    document::*,
    edit_history::CommandHistory,
    editing,
    geometry::{ComponentId, EditableMesh, uv},
    painting::{PaintImage, uv_move::move_pixels},
    script::ScriptSources,
    studio::{
        mesh as studio_mesh, read,
        uv::{LIVE_MAX_SIDE, NOTHING_TO_JOIN, SEAMS_ELSEWHERE, UvEdit},
    },
    texture_cache::TextureCache,
};
use serde_json::{Value as Json, json};

const SIZE: [u32; 2] = [256, 256];
const BASE: [u8; 4] = [235, 231, 218, 255];

/// A 3D project with an 8-sided Cylinder "Cano" painted on "Pele" (256 × 256, each face its own
/// colour) and a Cube "Caixa" without a texture; the images as the editor keeps them.
fn tube() -> (Project, TextureCache, Id) {
    let mut project = editing::blank_project("Desdobrar", SceneKind::ThreeD).unwrap();
    let texture = new_id();
    project.assets.push(Asset {
        id: texture.clone(),
        name: "Pele".into(),
        path: "Pele.png".into(),
        kind: AssetKind::Texture,
        model: None,
    });
    let mut cano = Entity::new("Cano", Some(Primitive::Cylinder));
    cano.material.texture = Some(texture.clone());
    cano.segments = 8;
    project.scenes[0].entities.push(cano);
    project.scenes[0]
        .entities
        .push(Entity::new("Caixa", Some(Primitive::Cube)));
    let mut images = TextureCache::default();
    images.configure(std::path::Path::new("."), &project);
    let mut image = PaintImage::new(SIZE[0], SIZE[1], BASE).unwrap();
    let mesh = mesh_of(&project, "Cano");
    for (n, face) in mesh.data().faces.iter().enumerate() {
        image
            .fill_faces(&mesh, &[face.id], [(n * 37 % 256) as u8, 200, 30, 255])
            .unwrap();
    }
    images.insert(texture.clone(), image);
    images.mark_saved();
    (project, images, texture)
}

fn named<'a>(project: &'a Project, name: &str) -> &'a Entity {
    project.scenes[0]
        .entities
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("{name}"))
}

/// The mesh the Estúdio edits `name` from: its own, or its shape's.
fn mesh_of(project: &Project, name: &str) -> EditableMesh {
    studio_mesh::source(named(project, name)).unwrap()
}

fn all_faces(mesh: &EditableMesh) -> Vec<ComponentId> {
    mesh.data().faces.iter().map(|face| face.id).collect()
}

/// The batch `commands` on files or, with `live`, as the editor runs it.
fn run(
    project: &mut Project,
    images: &mut TextureCache,
    commands: Json,
    live: bool,
) -> Result<Json, String> {
    let scene = project.scenes[0].id.clone();
    let parsed = command::parse(&commands)?;
    let ran = if live {
        command::apply_and_report_live(project, images, &scene, &parsed, &ScriptSources::default())
    } else {
        command::apply_and_report_with_scripts(
            project,
            images,
            &scene,
            &parsed,
            &ScriptSources::default(),
        )
    };
    ran.map_err(|error: CommandError| error.to_string())
}

/// The UVs of every corner, face after face.
fn uvs(mesh: &EditableMesh) -> Vec<[f32; 2]> {
    mesh.data()
        .faces
        .iter()
        .flat_map(|face| face.corners.iter().map(|corner| corner.uv))
        .collect()
}

/// The edges of the tube's wall that run up its side: both ends at the same x and z.
fn upright_edges(mesh: &EditableMesh) -> Vec<ComponentId> {
    let at = |vertex: ComponentId| mesh.position(vertex).unwrap().to_array();
    mesh.data()
        .edges
        .iter()
        .filter(|edge| {
            let [a, b] = edge.vertices.map(at);
            (a[0] - b[0]).abs() < 1e-6 && (a[2] - b[2]).abs() < 1e-6 && (a[1] - b[1]).abs() > 0.1
        })
        .map(|edge| edge.id)
        .collect()
}

/// What `uv_edit` told, as the batch's notes give it for command `index`.
fn notes(report: &Json, index: usize) -> Vec<String> {
    report["notes"][index.to_string()]
        .as_array()
        .map(|notes| {
            notes
                .iter()
                .map(|note| note.as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The note an unwrap gives for `islands` at `density`.
fn told(islands: usize, density: f32) -> String {
    let islands = match islands {
        1 => "1 ilha".to_owned(),
        n => format!("{n} ilhas"),
    };
    format!(
        "O desdobrar deu {islands}, a {} pixels por unidade da peça",
        density.to_string().replace('.', ",")
    )
}

fn studio(project: &Project, images: &TextureCache, args: Json) -> Result<Json, String> {
    read::answer(project, images, &project.scenes[0].id, &args)
}

#[test]
fn an_unwrap_is_the_core_unfold_and_tells_its_islands_and_density() {
    let (mut project, mut images, _) = tube();
    let mesh = mesh_of(&project, "Cano");
    let faces = all_faces(&mesh);
    // The default 8-sided cylinder bends 45° at each upright edge: at 50° its walls unroll
    // into one island, the two lids stay apart (they bend 90°).
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Cano",
                "edit": {"type": "unwrap", "angle": 50}, "carry_paint": false}]),
        false,
    )
    .unwrap();
    let core = uv::unfold_layout(&mesh, &faces, SIZE, None, 50., &[]).unwrap();
    let after = mesh_of(&project, "Cano");
    assert_eq!(uvs(&after), uvs(&core.layout.mesh));
    assert_eq!(core.islands, 3);
    assert_eq!(uv::islands(&after).len(), 3);
    assert!(
        uv::overlaps_within_islands(&after, SIZE)
            .unwrap()
            .is_empty()
    );
    assert_eq!(notes(&report, 0), [told(3, core.layout.density)]);
    // Every face is what the command took, for {"from": 0}.
    assert_eq!(report["selections"]["0"]["ids"], json!(faces), "{report}");

    // Without an angle, the default: at 36° each wall is an island of its own.
    let (mut project, mut images, _) = tube();
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Cano", "edit": {"type": "unwrap", "density": 40}}]),
        false,
    )
    .unwrap();
    let core = uv::unfold_layout(&mesh, &faces, SIZE, Some(40.), uv::UNFOLD_ANGLE, &[]).unwrap();
    assert_eq!(uvs(&mesh_of(&project, "Cano")), uvs(&core.layout.mesh));
    assert_eq!(core.islands, 10);
    assert_eq!(notes(&report, 0), [told(10, 40.)]);

    // The same batch on the same piece gives the same UVs, to the bit.
    let (mut again, mut again_images, _) = tube();
    run(
        &mut again,
        &mut again_images,
        json!([{"op": "uv_edit", "entity": "Cano", "edit": {"type": "unwrap", "density": 40}}]),
        false,
    )
    .unwrap();
    let bits = |mesh: &EditableMesh| -> Vec<[u32; 2]> {
        uvs(mesh).iter().map(|uv| uv.map(f32::to_bits)).collect()
    };
    assert_eq!(
        bits(&mesh_of(&again, "Cano")),
        bits(&mesh_of(&project, "Cano"))
    );

    // Auto answers as before: no word of islands.
    let (mut project, mut images, _) = tube();
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Cano", "edit": {"type": "auto"}}]),
        false,
    )
    .unwrap();
    assert!(report.get("notes").is_none(), "{report}");
    assert_eq!(
        uvs(&mesh_of(&project, "Cano")),
        uvs(&uv::auto_layout(&mesh, &faces, SIZE, None).unwrap().mesh)
    );

    // On a piece without a texture, on the plain atlas, and through select with islands.
    let (mut project, mut images, _) = tube();
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Caixa", "edit": {"type": "unwrap", "angle": 90}}]),
        false,
    )
    .unwrap();
    // The cube at 90°: a cross of six faces, one island.
    assert_eq!(uv::islands(&mesh_of(&project, "Caixa")).len(), 1);
    assert!(notes(&report, 0)[0].starts_with("O desdobrar deu 1 ilha, a "));
}

#[test]
fn the_paint_goes_along_or_stays_and_one_undo_step_takes_both_back() {
    for live in [false, true] {
        for carry in [true, false] {
            let (mut project, mut images, texture) = tube();
            let before_project = project.clone();
            let before_pixels = images.get(&texture).unwrap().clone();
            let before_mesh = mesh_of(&project, "Cano");
            let mut history = CommandHistory::new();
            history.begin("Agente: 1 comando", &project, &images);
            run(
                &mut project,
                &mut images,
                json!([{"op": "uv_edit", "entity": "Cano", "carry_paint": carry,
                        "edit": {"type": "unwrap", "angle": 50}}]),
                live,
            )
            .unwrap();
            assert_eq!(history.commit(&project, &mut images), Ok(true));
            assert_eq!(history.undo_len(), 1, "live {live}, carry {carry}");
            let after_mesh = mesh_of(&project, "Cano");
            let after_pixels = images.get(&texture).unwrap().clone();
            if carry {
                let moved = uv::changed_faces(&before_mesh, &after_mesh);
                assert!(!moved.is_empty());
                assert_eq!(
                    after_pixels,
                    move_pixels(&before_pixels, &before_mesh, &after_mesh, &moved).unwrap()
                );
                assert_ne!(after_pixels, before_pixels);
            } else {
                assert_eq!(after_pixels, before_pixels);
            }
            let after_project = project.clone();
            history.undo(&mut project, &mut images).unwrap();
            assert_eq!(project, before_project, "live {live}, carry {carry}");
            assert_eq!(images.get(&texture).unwrap(), &before_pixels);
            history.redo(&mut project, &mut images).unwrap();
            assert_eq!(project, after_project);
            assert_eq!(images.get(&texture).unwrap(), &after_pixels);
        }
    }
}

#[test]
fn seams_cut_where_an_earlier_command_or_a_list_of_edges_says() {
    let (project, ..) = tube();
    let upright = upright_edges(&mesh_of(&project, "Cano"));
    assert_eq!(upright.len(), 8);
    // A loop cut around the tube leaves its new ring of edges selected: as seams, the walls
    // open in two bands.
    let cut_and_unwrap = |seams: Json| {
        let (mut project, mut images, _) = tube();
        let report = run(
            &mut project,
            &mut images,
            json!([
                {"op": "mesh_edit", "entity": "Cano",
                 "edit": {"type": "loop_cut", "edge": upright[0]}},
                {"op": "uv_edit", "entity": "Cano",
                 "edit": {"type": "unwrap", "angle": 50, "seams": seams}}]),
            false,
        )
        .unwrap();
        (project, images, report)
    };
    let (project, images, report) = cut_and_unwrap(json!({"from": 0}));
    assert_eq!(report["selections"]["0"]["mode"], "edge", "{report}");
    let ring: Vec<u64> = report["selections"]["0"]["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_u64().unwrap())
        .collect();
    assert_eq!(ring.len(), 8);
    let after = mesh_of(&project, "Cano");
    assert_eq!(uv::islands(&after).len(), 4, "two bands and two lids");
    assert!(
        uv::overlaps_within_islands(&after, SIZE)
            .unwrap()
            .is_empty()
    );
    let density = |report: &Json| {
        let note = &notes(report, 1)[0];
        assert!(note.starts_with("O desdobrar deu 4 ilhas"), "{note}");
        note.clone()
    };
    let first = density(&report);
    // Each ring edge is now a seam, and oxy_studio uv lists it.
    let read = studio(
        &project,
        &images,
        json!({"what": "uv", "entity": "Cano", "seams": true, "limit": 1000}),
    )
    .unwrap();
    let listed: Vec<u64> = read["seams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|seam| seam["edge"].as_u64().unwrap())
        .collect();
    assert!(ring.iter().all(|edge| listed.contains(edge)), "{read}");
    // The numbers docs/agentes-mcp.md gives for this example: the edge cut, the ring, the
    // note and the first seam listed (the density to four digits: the cylinder is built with
    // the platform's sine and cosine, whose last bit may differ).
    assert_eq!(upright[0], 28);
    assert_eq!(ring, (68..=75).collect::<Vec<u64>>());
    assert!(
        first.starts_with("O desdobrar deu 4 ilhas, a 82,95")
            && first.ends_with(" pixels por unidade da peça"),
        "{first}"
    );
    assert_eq!(read["seams_total"], 26, "{read}");
    assert_eq!(
        read["seams"][0],
        json!({"edge": 27, "vertices": [2, 1], "faces": [25, 59]})
    );
    // The same ring named by its ids, and by its vertex pairs, cuts the same.
    let (by_ids, _, report) = cut_and_unwrap(json!({"mode": "edge", "ids": ring}));
    assert_eq!(uvs(&mesh_of(&by_ids, "Cano")), uvs(&after));
    assert_eq!(density(&report), first);
    let pairs: Vec<[ComponentId; 2]> = ring
        .iter()
        .map(|id| after.edge(*id as ComponentId).unwrap().vertices)
        .collect();
    let (by_pairs, ..) = cut_and_unwrap(json!({"vertex_pairs": pairs}));
    assert_eq!(uvs(&mesh_of(&by_pairs, "Cano")), uvs(&after));
    // Without seams, the two bands unroll as one.
    let (mut whole, mut whole_images, _) = tube();
    run(
        &mut whole,
        &mut whole_images,
        json!([
            {"op": "mesh_edit", "entity": "Cano", "edit": {"type": "loop_cut", "edge": upright[0]}},
            {"op": "uv_edit", "entity": "Cano", "edit": {"type": "unwrap", "angle": 50}}]),
        false,
    )
    .unwrap();
    assert_eq!(uv::islands(&mesh_of(&whole, "Cano")).len(), 3);

    // Seams that run between no two of the faces unwrapped change nothing, and a note says so.
    let (mut project, mut images, _) = tube();
    let lid = json!({"mode": "face", "where": {"normal": [0, 1, 0]}});
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Cano", "select": lid,
                "edit": {"type": "unwrap", "seams": {"mode": "edge", "ids": [upright[0]]}}}]),
        false,
    )
    .unwrap();
    let told = notes(&report, 0);
    assert_eq!(told[0], SEAMS_ELSEWHERE, "{told:?}");
    assert!(told[1].starts_with("O desdobrar deu 1 ilha"), "{told:?}");
}

#[test]
fn keep_seams_keeps_the_splits_the_uvs_have_now() {
    let (project, ..) = tube();
    let upright = upright_edges(&mesh_of(&project, "Cano"));
    let (mut project, mut images, _) = tube();
    run(
        &mut project,
        &mut images,
        json!([
            {"op": "mesh_edit", "entity": "Cano", "edit": {"type": "loop_cut", "edge": upright[0]}},
            {"op": "uv_edit", "entity": "Cano",
             "edit": {"type": "unwrap", "angle": 50, "seams": {"from": 0}}}]),
        false,
    )
    .unwrap();
    let banded = mesh_of(&project, "Cano");
    assert_eq!(uv::islands(&banded).len(), 4);
    // Unwrapped again keeping the seams: the bands stay apart, at the same place.
    let mut kept = project.clone();
    let mut kept_images = images.clone();
    let report = run(
        &mut kept,
        &mut kept_images,
        json!([{"op": "uv_edit", "entity": "Cano",
                "edit": {"type": "unwrap", "angle": 50, "keep_seams": true}}]),
        false,
    )
    .unwrap();
    assert_eq!(uv::islands(&mesh_of(&kept, "Cano")).len(), 4);
    assert!(notes(&report, 0)[0].starts_with("O desdobrar deu 4 ilhas"));
    // keep_seams is the seams oxy_studio uv lists, passed by hand.
    let read = studio(
        &project,
        &images,
        json!({"what": "uv", "entity": "Cano", "seams": true, "limit": 1000}),
    )
    .unwrap();
    let listed: Vec<u64> = read["seams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|seam| seam["edge"].as_u64().unwrap())
        .collect();
    assert_eq!(listed.len() as u64, read["seams_total"].as_u64().unwrap());
    let mut by_hand = project.clone();
    let mut by_hand_images = images.clone();
    run(
        &mut by_hand,
        &mut by_hand_images,
        json!([{"op": "uv_edit", "entity": "Cano",
                "edit": {"type": "unwrap", "angle": 50,
                         "seams": {"mode": "edge", "ids": listed}}}]),
        false,
    )
    .unwrap();
    assert_eq!(
        uvs(&mesh_of(&by_hand, "Cano")),
        uvs(&mesh_of(&kept, "Cano"))
    );
    // Without keep_seams the bands join again.
    let mut joined = project.clone();
    let mut joined_images = images.clone();
    run(
        &mut joined,
        &mut joined_images,
        json!([{"op": "uv_edit", "entity": "Cano", "edit": {"type": "unwrap", "angle": 50}}]),
        false,
    )
    .unwrap();
    assert_eq!(uv::islands(&mesh_of(&joined, "Cano")).len(), 3);

    // After Auto UV every face is alone, every shared edge a split: keep_seams leaves nothing
    // to join, and the note says so. A lone face is laid as Auto lays it, so no UV moved.
    let (mut project, mut images, _) = tube();
    let report = run(
        &mut project,
        &mut images,
        json!([
            {"op": "uv_edit", "entity": "Cano", "edit": {"type": "auto"}},
            {"op": "uv_edit", "entity": "Cano",
             "edit": {"type": "unwrap", "angle": 180, "keep_seams": true}}]),
        false,
    )
    .unwrap();
    let told = notes(&report, 1);
    assert_eq!(told.len(), 3, "{told:?}");
    assert!(told[0].starts_with("O desdobrar deu 10 ilhas"), "{told:?}");
    assert_eq!(told[1], NOTHING_TO_JOIN);
    assert_eq!(told[2], "Nenhuma UV mudou");
    assert_eq!(uv::islands(&mesh_of(&project, "Cano")).len(), 10);

    // The converted tube's wall is one strip with one cut. With its upright edges as seams and
    // keep_seams (the lids' rims and that cut), nothing joins either, but the UV of today does
    // not part every edge: the note does not blame it.
    let (mut project, mut images, _) = tube();
    let mesh = mesh_of(&project, "Cano");
    let upright = upright_edges(&mesh);
    let today = uv::seams(&mesh, &all_faces(&mesh));
    assert_eq!(upright.len(), 8);
    assert_eq!(
        today.iter().filter(|edge| upright.contains(edge)).count(),
        1
    );
    assert_eq!(today.len(), 17, "{today:?}");
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Cano",
                "edit": {"type": "unwrap", "angle": 180, "keep_seams": true,
                         "seams": {"mode": "edge", "ids": upright}}}]),
        false,
    )
    .unwrap();
    let told = notes(&report, 0);
    assert!(told[0].starts_with("O desdobrar deu 10 ilhas"), "{told:?}");
    assert!(!told.iter().any(|note| note == NOTHING_TO_JOIN), "{told:?}");
}

#[test]
fn every_refusal_of_an_unwrap_names_its_field_and_changes_nothing() {
    let (project, images, texture) = tube();
    let upright = upright_edges(&mesh_of(&project, "Cano"));
    let refused = |edit: Json| {
        let mut tried = project.clone();
        let mut tried_images = images.clone();
        let error = run(
            &mut tried,
            &mut tried_images,
            json!([{"op": "uv_edit", "entity": "Cano", "edit": edit}]),
            false,
        )
        .unwrap_err();
        assert_eq!(tried, project);
        assert_eq!(tried_images.get(&texture), images.get(&texture));
        error
    };
    for angle in [json!(-1), json!(180.5), json!(1000)] {
        let error = refused(json!({"type": "unwrap", "angle": angle}));
        assert!(
            error.contains("uv_edit unwrap: angle precisa ser um número de 0 a 180 graus"),
            "{error}"
        );
    }
    let error = refused(json!({"type": "unwrap", "density": 0}));
    assert!(
        error.contains("A densidade precisa ser um número maior que zero"),
        "{error}"
    );
    let error = refused(json!({"type": "unwrap", "density": 100000}));
    assert!(error.contains("Não há espaço livre na textura"), "{error}");
    let error = refused(json!({"type": "unwrap",
        "seams": {"mode": "face", "where": {"normal": [0, 1, 0]}}}));
    assert!(
        error.contains("uv_edit unwrap: seams são arestas, e esta seleção é de faces"),
        "{error}"
    );
    let error = refused(json!({"type": "unwrap", "seams": {"mode": "vertex", "all": true}}));
    assert!(error.contains("esta seleção é de vértices"), "{error}");
    let error = refused(json!({"type": "unwrap", "seams": {"mode": "edge", "ids": [9999]}}));
    assert!(
        error.contains("uv_edit unwrap: seams: A aresta 9999 não existe na malha de Cano"),
        "{error}"
    );
    let error = refused(json!({"type": "unwrap", "seams": {"from": 0}}));
    assert!(error.contains("uv_edit unwrap: seams:"), "{error}");
    let error = refused(json!({"type": "unwrap", "seams": "todas"}));
    assert!(
        error.contains("uv_edit unwrap: seams: A seleção precisa ser um objeto"),
        "{error}"
    );
    let error = refused(json!({"type": "unwrap", "angel": 30}));
    assert!(error.contains("angel"), "{error}");
    // The seams of another piece, and faces an earlier command left, are not edges of this one.
    let mut tried = project.clone();
    let mut tried_images = images.clone();
    let error = run(
        &mut tried,
        &mut tried_images,
        json!([
            {"op": "uv_edit", "entity": "Cano", "edit": {"type": "snap"}},
            {"op": "uv_edit", "entity": "Cano",
             "edit": {"type": "unwrap", "seams": {"from": 0}}}]),
        false,
    )
    .unwrap_err();
    assert!(error.contains("seleção é de faces"), "{error}");
    assert_eq!(tried, project);
    let cube_edge = mesh_of(&project, "Caixa").data().edges[0].id;
    let error = run(
        &mut tried,
        &mut tried_images,
        json!([
            {"op": "mesh_edit", "entity": "Caixa",
             "edit": {"type": "loop_cut", "edge": cube_edge}},
            {"op": "uv_edit", "entity": "Cano",
             "edit": {"type": "unwrap", "seams": {"from": 0}}}]),
        false,
    )
    .unwrap_err();
    assert!(error.contains("uv_edit unwrap: seams: "), "{error}");
    assert!(error.contains("Caixa"), "{error}");
    assert_eq!(tried, project);
    // The upright edges were the Cano's own, and named by number they are seams.
    assert_eq!(upright.len(), 8);
    // A batch that fails after an unwrap leaves the UVs and the pixels as they were.
    let mut tried = project.clone();
    let mut tried_images = images.clone();
    run(
        &mut tried,
        &mut tried_images,
        json!([
            {"op": "uv_edit", "entity": "Cano", "edit": {"type": "unwrap", "angle": 50}},
            {"op": "uv_edit", "entity": "Ausente", "edit": {"type": "snap"}}]),
        false,
    )
    .unwrap_err();
    assert_eq!(tried, project);
    assert_eq!(tried_images.get(&texture), images.get(&texture));
}

#[test]
fn live_unwraps_wait_for_files_on_a_large_texture() {
    assert!(
        UvEdit::Unwrap {
            angle: None,
            density: None,
            seams: None,
            keep_seams: false
        }
        .lays_out()
    );
    let (mut project, mut images, texture) = tube();
    *images.get_mut(&texture).unwrap() = PaintImage::new(LIVE_MAX_SIDE * 2, 8, BASE).unwrap();
    let error = run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Cano", "edit": {"type": "unwrap"}}]),
        true,
    )
    .unwrap_err();
    assert!(
        error.contains("uv_edit unwrap refaz as ilhas só em texturas de até 2048 pixels de lado")
            && error.contains("4096×8"),
        "{error}"
    );
    // At the limit it runs live.
    *images.get_mut(&texture).unwrap() =
        PaintImage::new(LIVE_MAX_SIDE, LIVE_MAX_SIDE, BASE).unwrap();
    run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Cano", "edit": {"type": "unwrap"},
                "carry_paint": false}]),
        true,
    )
    .unwrap();
}

#[test]
fn oxy_studio_uv_counts_the_seams_and_pages_them_on_request() {
    let (mut project, mut images, _) = tube();
    run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Cano", "edit": {"type": "unwrap", "angle": 50}}]),
        false,
    )
    .unwrap();
    let mesh = mesh_of(&project, "Cano");
    let every = uv::seams(&mesh, &all_faces(&mesh));
    // One cut up the wall, and the 16 edges around the lids.
    assert_eq!(every.len(), 17);
    let plain = studio(&project, &images, json!({"what": "uv", "entity": "Cano"})).unwrap();
    assert_eq!(plain["seams_total"], 17, "{plain}");
    assert!(plain.get("seams").is_none());
    assert!(plain["islands"].is_array());
    // Paged, in edge order, with the vertices and the two faces of each.
    let page = |offset: usize, limit: usize| {
        studio(
            &project,
            &images,
            json!({"what": "uv", "entity": "Cano", "seams": true,
                   "offset": offset, "limit": limit}),
        )
        .unwrap()
    };
    let first = page(0, 10);
    assert_eq!(first["total"], 17);
    assert_eq!(first["next_offset"], 10);
    assert_eq!(first["seams_total"], 17);
    assert!(first.get("islands").is_none(), "{first}");
    let items = first["seams"].as_array().unwrap();
    assert_eq!(items.len(), 10);
    for (item, id) in items.iter().zip(&every) {
        let edge = mesh.edge(*id).unwrap();
        assert_eq!(item["edge"], json!(id));
        assert_eq!(item["vertices"], json!(edge.vertices));
        assert_eq!(item["faces"].as_array().unwrap().len(), 2, "{item}");
    }
    let rest = page(10, 10);
    assert_eq!(rest["seams"].as_array().unwrap().len(), 7);
    assert!(rest.get("next_offset").is_none(), "{rest}");
    let counted = page(0, 0);
    assert_eq!(counted["seams"], json!([]));
    assert_eq!(counted["total"], 17);
    assert!(counted.get("next_offset").is_none());
    // With select, the seams between those faces; without seams, the corners as before.
    let walls = studio(
        &project,
        &images,
        json!({"what": "uv", "entity": "Cano",
               "select": {"mode": "face", "where": {"normal": [1, 0, 0], "within": 89}}}),
    )
    .unwrap();
    assert_eq!(walls["seams_total"], 0, "{walls}");
    assert!(walls["faces"].is_array(), "{walls}");
    let lid_and_walls = studio(
        &project,
        &images,
        json!({"what": "uv", "entity": "Cano", "seams": true,
               "select": {"mode": "face", "where": {"normal": [0, 1, 0], "within": 90}}}),
    )
    .unwrap();
    // The top lid and the eight walls: one cut up the wall and the eight edges of the lid.
    assert_eq!(lid_and_walls["seams_total"], 9, "{lid_and_walls}");
    assert_eq!(lid_and_walls["total"], 9);
    // seams belongs to uv alone.
    let error = studio(
        &project,
        &images,
        json!({"what": "mesh", "entity": "Cano", "seams": true}),
    )
    .unwrap_err();
    assert!(error.contains("seams só vale com what uv"), "{error}");
    let error = studio(
        &project,
        &images,
        json!({"what": "uv", "entity": "Cano", "seams": 3}),
    )
    .unwrap_err();
    assert!(error.contains("seams inválido"), "{error}");
}
