//! The Estúdio's commands as agents give them to oxy_apply: planned with the project's images as
//! well as the project, all or nothing, each one the result of the core call the Estúdio makes.
use oxy_core::{
    command::{self, Applied, LeftSelection},
    document::*,
    edit_history::CommandHistory,
    editing,
    geometry::{
        primitives::{self, Parameters},
        selection::{Mode, Selection},
    },
    painting::PaintImage,
    persistence::{self, KnownFiles},
    script::ScriptSources,
    texture_cache::TextureCache,
};
use serde_json::{Value as Json, json};
use std::collections::HashSet;

/// A 3D project with nothing in it, and its scene.
fn blank() -> (Project, Id) {
    let project = editing::blank_project("Estúdio", SceneKind::ThreeD).unwrap();
    let scene = project.scenes[0].id.clone();
    (project, scene)
}

/// Applies `commands` as an agent's batch, with `images`, answering what the agent reads.
fn run(project: &mut Project, images: &mut TextureCache, commands: Json) -> Result<Json, String> {
    let scene = project.scenes[0].id.clone();
    let parsed = command::parse(&commands)?;
    command::apply_and_report_with_scripts(
        project,
        images,
        &scene,
        &parsed,
        &ScriptSources::default(),
    )
    .map_err(|error| error.to_string())
}

fn apply(project: &mut Project, commands: Json) -> Result<Json, String> {
    run(project, &mut TextureCache::default(), commands)
}

fn named<'a>(project: &'a Project, name: &str) -> &'a Entity {
    project.scenes[0]
        .entities
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("{name}"))
}

fn shape(kind: &str, name: &str) -> Json {
    json!({"op": "create_entity", "kind": {"type": "shape", "shape": kind}, "name": name})
}

#[test]
fn convert_to_mesh_makes_the_mesh_the_estudio_makes() {
    let (mut project, _) = blank();
    apply(
        &mut project,
        json!([
            shape("Cylinder", "Caneca"),
            {"op": "update_entity", "entity": "Caneca", "patch": {"dimensions": [0.8, 1.2, 0.8]}},
        ]),
    )
    .unwrap();
    let mut expected = named(&project, "Caneca").clone();
    primitives::convert(&mut expected).unwrap();
    let report = apply(
        &mut project,
        json!([{"op": "convert_to_mesh", "entity": "Caneca"}]),
    )
    .unwrap();
    assert!(report.get("notes").is_none(), "{report}");
    let caneca = named(&project, "Caneca");
    assert_eq!(caneca.mesh, expected.mesh);
    assert!(caneca.primitive.is_none() && caneca.primitive_parameters.is_none());
    assert_eq!(caneca.dimensions, [1.; 3]);
    // A mesh already: nothing changes, and the answer says so.
    let before = project.clone();
    let again = apply(
        &mut project,
        json!([{"op": "convert_to_mesh", "entity": "Caneca"}]),
    )
    .unwrap();
    assert_eq!(project, before);
    assert_eq!(
        again["notes"],
        json!({"0": ["Caneca já era uma malha editável; nada mudou"]})
    );
    let parsed = command::parse(&json!([{"op": "convert_to_mesh", "entity": "Caneca"}])).unwrap();
    assert_eq!(parsed[0].label(), "Converter em malha");
    assert_eq!(parsed[0].op(), "convert_to_mesh");
}

#[test]
fn a_batch_takes_up_to_500_estudio_commands() {
    assert_eq!(command::MAX_STUDIO_COMMANDS, 500);
    let (mut project, _) = blank();
    let convert = json!({"op": "convert_to_mesh", "entity": "Cubo"});
    let mut batch = vec![shape("Cube", "Cubo")];
    batch.extend(std::iter::repeat_n(convert.clone(), 501));
    let before = project.clone();
    let error = apply(&mut project, Json::Array(batch)).unwrap_err();
    assert_eq!(
        error,
        "Comando 501 (convert_to_mesh, o 502º do lote): Um lote aceita até 500 comandos do \
         Estúdio; divida-o em lotes menores. Nada foi alterado."
    );
    assert_eq!(project, before);
    // Other commands do not count: 500 of the Estúdio's and one more pass.
    let mut batch = vec![shape("Cube", "Cubo")];
    batch.extend(std::iter::repeat_n(convert, 500));
    let report = apply(&mut project, Json::Array(batch)).unwrap();
    assert_eq!(report["notes"].as_object().unwrap().len(), 499, "{report}");
    assert!(named(&project, "Cubo").primitive.is_none());
}

#[test]
fn convert_to_mesh_refuses_what_has_no_3d_shape() {
    let (mut project, _) = blank();
    apply(
        &mut project,
        json!([{"op": "create_entity", "kind": {"type": "group"}, "name": "Grupo"}]),
    )
    .unwrap();
    let error = apply(
        &mut project,
        json!([{"op": "convert_to_mesh", "entity": "Grupo"}]),
    )
    .unwrap_err();
    assert!(
        error.contains("Grupo não tem forma própria para virar malha")
            && error.contains("Nada foi alterado"),
        "{error}"
    );
    let mut flat = editing::blank_project("Plano", SceneKind::TwoD).unwrap();
    apply(&mut flat, json!([shape("Rectangle", "Placa")])).unwrap();
    let error = apply(
        &mut flat,
        json!([{"op": "convert_to_mesh", "entity": "Placa"}]),
    )
    .unwrap_err();
    assert!(
        error.contains("Placa é uma forma 2D, Retângulo (Rectangle)"),
        "{error}"
    );
}

#[test]
fn set_shape_changes_sides_and_parameters_as_the_estudio_card_does() {
    let (mut project, _) = blank();
    apply(&mut project, json!([shape("Cylinder", "Pilar")])).unwrap();
    let before = Parameters::for_entity(named(&project, "Pilar"));
    let report = apply(
        &mut project,
        json!([{"op": "set_shape", "entity": "Pilar", "segments": 12,
                "parameters": {"height_divisions": 3}}]),
    )
    .unwrap();
    assert!(report.get("notes").is_none(), "{report}");
    let pilar = named(&project, "Pilar");
    assert_eq!(pilar.segments, 12);
    assert_eq!(
        pilar.primitive_parameters,
        Some(Parameters {
            height_divisions: 3,
            ..before
        })
    );
    assert_eq!(
        primitives::for_entity(pilar).unwrap(),
        primitives::generate(
            Primitive::Cylinder,
            12,
            Parameters {
                height_divisions: 3,
                ..before
            }
        )
        .unwrap()
    );
    // Another kind starts from its own sides and parameters, with those given.
    apply(
        &mut project,
        json!([{"op": "set_shape", "entity": "Pilar", "shape": "Sphere",
                "parameters": {"latitude": 6}}]),
    )
    .unwrap();
    let pilar = named(&project, "Pilar");
    assert_eq!(pilar.primitive, Some(Primitive::Sphere));
    assert_eq!(
        pilar.segments,
        primitives::default_segments(Primitive::Sphere)
    );
    assert_eq!(
        pilar.primitive_parameters,
        Some(Parameters {
            latitude: 6,
            ..Parameters::for_primitive(Primitive::Sphere)
        })
    );
    let parsed =
        command::parse(&json!([{"op": "set_shape", "entity": "Pilar", "segments": 8}])).unwrap();
    assert_eq!(parsed[0].label(), "Mudar forma");
}

#[test]
fn set_shape_refuses_what_the_shape_does_not_read() {
    let (mut project, _) = blank();
    apply(
        &mut project,
        json!([
            shape("Cylinder", "Pilar"),
            shape("Cube", "Caixa"),
            shape("BeveledCube", "Dado")
        ]),
    )
    .unwrap();
    let before = project.clone();
    let refused = |project: &mut Project, command: Json| {
        let error = apply(project, json!([command])).unwrap_err();
        assert!(error.contains("Nada foi alterado"), "{error}");
        error
    };
    let error = refused(
        &mut project,
        json!({"op": "set_shape", "entity": "Pilar", "parameters": {"latitude": 4}}),
    );
    assert!(
        error.contains(
            "latitude não vale para Cilindro (Cylinder), que usa só segments, height_divisions"
        ),
        "{error}"
    );
    let error = refused(
        &mut project,
        json!({"op": "set_shape", "entity": "Caixa", "segments": 12}),
    );
    assert!(
        error.contains("segments não vale para Cubo (Cube): essa forma não tem lados"),
        "{error}"
    );
    let error = refused(
        &mut project,
        json!({"op": "set_shape", "entity": "Pilar", "shape": "Rectangle"}),
    );
    assert!(
        error.contains("A forma Retângulo (Rectangle) não pertence a uma cena 3D"),
        "{error}"
    );
    let error = refused(&mut project, json!({"op": "set_shape", "entity": "Pilar"}));
    assert!(
        error.contains("Informe shape, segments ou parameters"),
        "{error}"
    );
    let error = refused(
        &mut project,
        json!({"op": "set_shape", "entity": "Dado", "parameters": {"bevel_segments": 40}}),
    );
    assert!(error.contains("chanfro de 1–16 segmentos"), "{error}");
    let error = refused(
        &mut project,
        json!({"op": "set_shape", "entity": "Pilar", "segments": 2}),
    );
    assert!(error.contains("Use de 3 a 256 lados"), "{error}");
    // A field no shape has is a wrong batch, as any other.
    let error = command::parse(&json!([
        {"op": "set_shape", "entity": "Pilar", "parameters": {"lados": 3}},
    ]))
    .unwrap_err();
    assert!(error.contains("lados"), "{error}");
    // A mesh has no ready-made shape left to change.
    apply(
        &mut project,
        json!([{"op": "convert_to_mesh", "entity": "Caixa"}]),
    )
    .unwrap();
    let converted = project.clone();
    let error = refused(
        &mut project,
        json!({"op": "set_shape", "entity": "Caixa", "shape": "Sphere"}),
    );
    assert!(error.contains("Caixa já é uma malha editável"), "{error}");
    assert_eq!(project, converted);
    assert_ne!(project, before);
}

#[test]
fn a_torus_keeps_its_tube_round_and_painted_shapes_are_told_of_their_paint() {
    let (mut project, _) = blank();
    apply(&mut project, json!([shape("Torus", "Anel")])).unwrap();
    let report = apply(
        &mut project,
        json!([{"op": "set_shape", "entity": "Anel", "parameters": {"wall_fraction": 0.4}}]),
    )
    .unwrap();
    let anel = named(&project, "Anel");
    assert_eq!(anel.dimensions, [1., 0.2, 1.]);
    let notes = report["notes"]["0"].to_string();
    assert!(
        notes.contains("A altura de Anel (dimensions y) passou a 0.2"),
        "{report}"
    );
    // A painted shape whose topology changes may show its paint elsewhere.
    let texture = new_id();
    project.assets.push(Asset {
        id: texture.clone(),
        name: "Pele".into(),
        path: "Pele.png".into(),
        kind: AssetKind::Texture,
        model: None,
    });
    let id = named(&project, "Anel").id.clone();
    project.scenes[0].entity_mut(&id).unwrap().material.texture = Some(texture);
    let report = apply(
        &mut project,
        json!([{"op": "set_shape", "entity": "Anel", "parameters": {"tube_segments": 6}}]),
    )
    .unwrap();
    assert_eq!(
        report["notes"]["0"],
        json!([
            "A nova topologia de Anel pode mudar onde a pintura aparece; os pixels do PNG \
             ficaram como estavam"
        ])
    );
}

#[test]
fn a_shape_without_parameters_keeps_its_latitude_following_its_sides() {
    // As Entity::new and older projects leave a sphere: no parameters of its own, the latitude
    // derived from the sides.
    let (mut project, _) = blank();
    let mut bola = Entity::new("Bola", Some(Primitive::Sphere));
    bola.segments = 24;
    bola.primitive_parameters = None;
    project.scenes[0].entities.push(bola);
    assert_eq!(Parameters::for_entity(named(&project, "Bola")).latitude, 12);
    apply(
        &mut project,
        json!([{"op": "set_shape", "entity": "Bola", "segments": 32}]),
    )
    .unwrap();
    let bola = named(&project, "Bola");
    assert_eq!(bola.segments, 32);
    assert_eq!(bola.primitive_parameters, None);
    assert_eq!(Parameters::for_entity(bola).latitude, 16);
    // A latitude of its own is kept as given.
    apply(
        &mut project,
        json!([{"op": "set_shape", "entity": "Bola", "parameters": {"latitude": 10}}]),
    )
    .unwrap();
    let bola = named(&project, "Bola");
    assert_eq!(
        bola.primitive_parameters
            .map(|parameters| parameters.latitude),
        Some(10)
    );
    assert_eq!(bola.segments, 32);
}

#[test]
fn a_shape_that_becomes_a_torus_takes_its_width_as_its_depth() {
    let (mut project, _) = blank();
    apply(
        &mut project,
        json!([
            shape("Cube", "Caixa"),
            {"op": "update_entity", "entity": "Caixa", "patch": {"dimensions": [2, 1, 3]}},
        ]),
    )
    .unwrap();
    let report = apply(
        &mut project,
        json!([{"op": "set_shape", "entity": "Caixa", "shape": "Torus"}]),
    )
    .unwrap();
    assert_eq!(named(&project, "Caixa").dimensions, [2., 0.5, 2.]);
    let notes = report["notes"]["0"].to_string();
    assert!(
        notes.contains("A profundidade de Caixa (dimensions z) passou a 2, igual à largura")
            && notes.contains("A altura de Caixa (dimensions y) passou a 0.5"),
        "{report}"
    );
    // A torus of its own keeps the depth the person gave it when only its wall changes.
    apply(
        &mut project,
        json!([{"op": "update_entity", "entity": "Caixa", "patch": {"dimensions": [2, 0.5, 3]}}]),
    )
    .unwrap();
    apply(
        &mut project,
        json!([{"op": "set_shape", "entity": "Caixa", "parameters": {"wall_fraction": 0.4}}]),
    )
    .unwrap();
    assert_eq!(named(&project, "Caixa").dimensions, [2., 0.4, 3.]);
}

#[test]
fn create_entity_takes_the_sides_and_parameters_set_shape_takes() {
    let (mut project, _) = blank();
    apply(
        &mut project,
        json!([{"op": "create_entity", "name": "Anel", "kind": {"type": "shape",
                "shape": "Torus", "segments": 24,
                "parameters": {"wall_fraction": 0.3, "tube_segments": 12}}}]),
    )
    .unwrap();
    let anel = named(&project, "Anel");
    assert_eq!(anel.segments, 24);
    assert_eq!(
        anel.primitive_parameters,
        Some(Parameters {
            wall_fraction: 0.3,
            tube_segments: 12,
            ..Parameters::for_primitive(Primitive::Torus)
        })
    );
    assert!(
        (anel.dimensions[1] - 0.15).abs() < 1e-6,
        "{:?}",
        anel.dimensions
    );
    let error = apply(
        &mut project,
        json!([{"op": "create_entity", "kind": {"type": "shape", "shape": "Cube",
                "parameters": {"latitude": 4}}}]),
    )
    .unwrap_err();
    assert!(
        error.contains("latitude não vale para Cubo (Cube)"),
        "{error}"
    );
}

#[test]
fn a_batch_that_fails_leaves_the_project_and_its_images_as_they_were() {
    let (mut project, _) = blank();
    apply(&mut project, json!([shape("Cylinder", "Caneca")])).unwrap();
    let texture = new_id();
    project.assets.push(Asset {
        id: texture.clone(),
        name: "Pele".into(),
        path: "Pele.png".into(),
        kind: AssetKind::Texture,
        model: None,
    });
    let mut images = TextureCache::default();
    images.insert(
        texture.clone(),
        PaintImage::new(4, 4, [200, 40, 40, 255]).unwrap(),
    );
    let pixels = images.buffer_identity(&texture);
    let (before, images_before) = (project.clone(), images.clone());
    // The second command fails once the first converted the shape: nothing stays.
    let error = run(
        &mut project,
        &mut images,
        json!([
            {"op": "convert_to_mesh", "entity": "Caneca"},
            {"op": "set_shape", "entity": "Caneca", "segments": 12},
        ]),
    )
    .unwrap_err();
    assert!(
        error.starts_with("Comando 1 (set_shape, o 2º do lote)")
            && error.contains("já é uma malha"),
        "{error}"
    );
    assert_eq!(project, before);
    assert!(images == images_before);
    assert_eq!(images.buffer_identity(&texture), pixels);
    // A batch that applies keeps the pixels nobody painted, shared, not copied.
    run(
        &mut project,
        &mut images,
        json!([{"op": "convert_to_mesh", "entity": "Caneca"}]),
    )
    .unwrap();
    assert!(named(&project, "Caneca").mesh.is_some());
    assert_eq!(images.buffer_identity(&texture), pixels);
    assert!(!command::needs_images(
        &command::parse(&json!([
            {"op": "convert_to_mesh", "entity": "Caneca"},
            {"op": "set_shape", "entity": "Caneca", "segments": 12},
        ]))
        .unwrap()
    ));
}

#[test]
fn one_undo_step_takes_a_batch_of_the_estudio_back() {
    let (mut project, scene) = blank();
    apply(
        &mut project,
        json!([shape("Cylinder", "Caneca"), shape("Torus", "Anel")]),
    )
    .unwrap();
    let before = project.clone();
    let mut images = TextureCache::default();
    let mut history = CommandHistory::new();
    let commands = command::parse(&json!([
        {"op": "convert_to_mesh", "entity": "Caneca"},
        {"op": "set_shape", "entity": "Anel", "segments": 10},
    ]))
    .unwrap();
    history.begin("Agente: 2 comandos", &project, &images);
    command::apply_with_images(
        &mut project,
        &mut images,
        &scene,
        &commands,
        &ScriptSources::default(),
    )
    .unwrap();
    assert!(history.commit(&project, &mut images).unwrap());
    let after = project.clone();
    assert_ne!(after, before);
    history.undo(&mut project, &mut images).unwrap();
    assert_eq!(project, before);
    history.redo(&mut project, &mut images).unwrap();
    assert_eq!(project, after);
}

#[test]
fn a_new_shape_tells_of_the_collider_it_leaves_behind() {
    let (mut project, _) = blank();
    apply(
        &mut project,
        json!([
            shape("Cylinder", "Pilar"),
            {"op": "add_component", "entity": "Pilar", "component": "collider3d"},
            {"op": "fit_collider", "entity": "Pilar", "shape": "convex"},
        ]),
    )
    .unwrap();
    let report = apply(
        &mut project,
        json!([{"op": "set_shape", "entity": "Pilar", "segments": 5}]),
    )
    .unwrap();
    let warnings = report["warnings"].to_string();
    assert!(
        warnings.contains("o colisor 3D continua com o convexo da forma antiga"),
        "{report}"
    );
}

#[test]
fn the_answer_tells_what_each_command_left_selected_and_its_notes() {
    let (project, _) = blank();
    let applied = vec![
        Applied {
            op: "create_entity".into(),
            ..Default::default()
        },
        Applied {
            op: "mesh_edit".into(),
            selection: Some(LeftSelection {
                piece: "caneca".into(),
                owner: "Caneca".into(),
                selection: Selection {
                    mode: Mode::Face,
                    ids: vec![3, 7],
                    through: true,
                },
            }),
            notes: vec!["2 faces novas".into()],
            ..Default::default()
        },
        Applied {
            op: "mesh_edit".into(),
            selection: Some(LeftSelection {
                piece: "caneca".into(),
                owner: "Caneca".into(),
                selection: Selection {
                    mode: Mode::Edge,
                    ids: vec![1],
                    through: false,
                },
            }),
            ..Default::default()
        },
    ];
    let report = command::report(&project, &applied, &[]);
    assert_eq!(
        report["selections"],
        json!({
            "1": {"entity": "caneca", "mode": "face", "ids": [3, 7], "through": true},
            "2": {"entity": "caneca", "mode": "edge", "ids": [1]},
        })
    );
    assert_eq!(report["notes"], json!({"1": ["2 faces novas"]}));
    // Nothing selected and nothing to tell: neither key.
    let plain = command::report(&project, &applied[..1], &[]);
    assert!(
        plain.get("selections").is_none() && plain.get("notes").is_none(),
        "{plain}"
    );
}

#[test]
fn an_agent_keeps_each_png_it_paints_over_once_per_session() {
    let dir = std::env::temp_dir().join(format!("oxy-estudio-pngs-{}", new_id()));
    std::fs::create_dir_all(dir.join("Imagens")).unwrap();
    let original = PaintImage::new(4, 4, [10, 20, 30, 255])
        .unwrap()
        .to_png()
        .unwrap();
    std::fs::write(dir.join("Imagens/Pele.png"), &original).unwrap();
    std::fs::write(dir.join("Imagens/Outra.png"), &original).unwrap();
    let (mut project, _) = blank();
    project.layout = Layout::Tree;
    let [pele, outra] = [new_id(), new_id()];
    for (id, name) in [(&pele, "Pele"), (&outra, "Outra")] {
        project.assets.push(Asset {
            id: id.clone(),
            name: name.into(),
            path: format!("Imagens/{name}.png"),
            kind: AssetKind::Texture,
            model: None,
        });
    }
    let file = dir.join(persistence::PROJECT_FILE);
    persistence::save_project(&file, &project).unwrap();
    let mut images = TextureCache::default();
    images.configure(&dir, &project);
    images.ensure(&pele).unwrap();
    images.ensure(&outra).unwrap();
    // Only the one painted: the other was read, not changed.
    images
        .get_mut(&pele)
        .unwrap()
        .set_pixel(0, 0, [255, 0, 0, 255]);
    let mut kept = HashSet::new();
    let copies = persistence::keep_agent_copies_with(&file, &project, &images, &mut kept).unwrap();
    assert_eq!(copies.files, [".oxy/agente/project.oxy.json.bak"]);
    assert_eq!(copies.textures, [".oxy/agente/Imagens/Pele.png.bak"]);
    let backup = dir.join(".oxy/agente/Imagens/Pele.png.bak");
    assert_eq!(std::fs::read(&backup).unwrap(), original);
    assert!(!dir.join(".oxy/agente/Imagens/Outra.png.bak").exists());
    // The save writes the painted pixels; later copies of the session keep the PNG as it was.
    persistence::save_cached_bundle_with(&file, &project, &mut images, &mut KnownFiles::default())
        .unwrap();
    let saved = PaintImage::load(&dir.join("Imagens/Pele.png")).unwrap();
    assert_eq!(saved.pixel(0, 0), [255, 0, 0, 255]);
    images.ensure(&pele).unwrap();
    images
        .get_mut(&pele)
        .unwrap()
        .set_pixel(1, 1, [0, 255, 0, 255]);
    let again = persistence::keep_agent_copies_with(&file, &project, &images, &mut kept).unwrap();
    assert_eq!(again.textures, [".oxy/agente/Imagens/Pele.png.bak"]);
    assert_eq!(std::fs::read(&backup).unwrap(), original);
    // Nothing painted: no PNG is kept.
    let clean = TextureCache::default();
    let none = persistence::keep_agent_copies_with(&file, &project, &clean, &mut kept).unwrap();
    assert!(none.textures.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}
