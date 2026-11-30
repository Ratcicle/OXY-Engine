//! Frictions an agent met in the acceptance of 0.7.2, building a pistol through the MCP only.
use glam::Mat4;
use oxy_core::{
    command,
    document::*,
    editing, geometry,
    script::ScriptSources,
    studio::{
        self,
        select::{Context, Spec},
    },
    texture_cache::TextureCache,
};
use serde_json::{Value as Json, json};

fn apply(project: &mut Project, commands: Json) -> Result<Json, String> {
    let scene = project.scenes[0].id.clone();
    let parsed = command::parse(&commands)?;
    command::apply_and_report_with_scripts(
        project,
        &mut TextureCache::default(),
        &scene,
        &parsed,
        &ScriptSources::default(),
    )
    .map_err(|error| error.to_string())
}

/// The pistol's slide as the acceptance rebuilt it: a box, a loop cut at 73.75 %, 19 cuts along
/// it and the rings moved to where the serrations were.
fn slide() -> Project {
    let mut project = editing::blank_project("Pistola", SceneKind::ThreeD).unwrap();
    let mut commands = vec![
        json!({"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Ferrolho"}),
        json!({"op": "update_entity", "entity": "Ferrolho", "patch": {"dimensions": [0.195, 0.032, 0.026]}}),
        json!({"op": "convert_to_mesh", "entity": "Ferrolho"}),
        json!({"op": "mesh_edit", "entity": "Ferrolho", "edit": {"type": "loop_cut", "edge": 17, "count": 1, "slide": 0.5}}),
        json!({"op": "mesh_edit", "entity": "Ferrolho", "edit": {"type": "loop_cut", "edge": 42, "count": 19}}),
    ];
    let moves: [([u32; 4], f32); 20] = [
        ([43, 62, 99, 118], 0.006441),
        ([44, 63, 98, 117], 0.006881),
        ([45, 64, 97, 116], 0.006322),
        ([46, 65, 96, 115], 0.005763),
        ([47, 66, 95, 114], 0.005203),
        ([48, 67, 94, 113], 0.004644),
        ([49, 68, 93, 112], 0.004084),
        ([50, 69, 92, 111], 0.003525),
        ([51, 70, 91, 110], 0.002966),
        ([52, 71, 90, 109], 0.002406),
        ([53, 72, 89, 108], 0.001847),
        ([54, 73, 88, 107], 0.001287),
        ([55, 74, 87, 106], 0.000728),
        ([56, 75, 86, 105], 0.000169),
        ([57, 76, 85, 104], -0.000391),
        ([58, 77, 84, 103], -0.00095),
        ([59, 78, 83, 102], 0.026491),
        ([60, 79, 82, 101], 0.063931),
        ([61, 80, 81, 100], 0.133372),
        ([27, 28, 29, 30], 0.136812),
    ];
    for (ids, x) in moves {
        commands.push(json!({
            "op": "mesh_edit", "entity": "Ferrolho",
            "select": {"mode": "vertex", "ids": ids},
            "edit": {"type": "transform", "move": [x, 0, 0], "about": "selection"},
        }));
    }
    apply(&mut project, Json::Array(commands)).unwrap();
    project
}

fn bevel(width: f32) -> Json {
    json!([{
        "op": "mesh_edit", "entity": "Ferrolho",
        "select": {"any": [{"loop": 17}, {"loop": 24}, {"mode": "edge", "ids": [16, 19, 20, 21]}]},
        "edit": {"type": "bevel", "width": width, "segments": 2},
    }])
}

/// Two loops and four edges of the slide meet three at a corner, so the clip rounds them, and
/// the loop's edge 17 goes on in line through vertex 100: its rounding reaches that vertex at
/// every width. The refusal said to reduce the width, down to 0.00001, and the first one offered
/// 0.0008, which that refusal stopped; now both say no width passes and what to do instead.
#[test]
fn a_bevel_no_width_passes_says_so_instead_of_reduce_the_width() {
    let project = slide();
    let expected = "Comando 0 (mesh_edit, o 1º do lote): Nenhuma largura passa nesta seleção: a \
                    quina segue reta além da ponta de uma aresta, e o arredondamento dela \
                    alcançaria o vértice seguinte com qualquer largura. Arredonde as arestas que \
                    seguem em linha numa operação, sem as que se cruzam nos cantos, e as outras \
                    em outra. Quem bloqueia é a aresta 17 da seleção, que alcançaria o vértice \
                    100. Nada foi alterado.";
    // 0.0025 went past the rule of 45 % of the shortest edge, which offered 0.0008.
    for width in [0.0025, 0.0008, 0.0005, 0.0002, 0.00005, 0.00001] {
        let mut copy = project.clone();
        let refusal = apply(&mut copy, bevel(width)).unwrap_err();
        assert_eq!(refusal, expected, "{width}");
    }
    // The core's refusal offers no width, so the Estúdio's card has no "Usar": the widest width
    // the plan estimates for the clip is one the card checks with the same bevel, which
    // refuses it.
    let entity = project.scenes[0]
        .entities
        .iter()
        .find(|e| e.name == "Ferrolho")
        .unwrap();
    let mesh = studio::mesh::source(entity).unwrap();
    let spec = &bevel(0.0025)[0]["select"];
    let selection = Spec::parse(spec)
        .unwrap()
        .resolve(&mesh, &Context::new(&entity.name, Mat4::IDENTITY))
        .unwrap();
    let refusal = geometry::bevel::apply_detailed(&mesh, &selection, 0.0025, 2, None)
        .err()
        .unwrap();
    assert_eq!(refusal.fits, None);
    assert_eq!(refusal.clears, None);
    assert_eq!((refusal.component, refusal.reached), (Some(17), Some(100)));
    let plan = geometry::bevel::plan(&mesh, &selection, 0.0025, 2, None).unwrap();
    let estimate = plan.max_width.unwrap();
    assert!(geometry::bevel::apply(&mesh, &selection, estimate, 2).is_err());
    // What the refusal says to do passes: the loops in one operation, the edges in another.
    for select in [
        json!({"any": [{"loop": 17}, {"loop": 24}]}),
        json!({"mode": "edge", "ids": [16, 19, 20, 21]}),
    ] {
        let mut copy = project.clone();
        apply(
            &mut copy,
            json!([{"op": "mesh_edit", "entity": "Ferrolho", "select": select,
                    "edit": {"type": "bevel", "width": 0.0025, "segments": 2}}]),
        )
        .unwrap();
    }
}

/// A loop cut or a knife that names a component the mesh lacks says which one, as the select
/// does, instead of the Estúdio's "point at or select the edge".
#[test]
fn an_edit_naming_a_component_the_mesh_lacks_says_which() {
    let mut project = editing::blank_project("Caixa", SceneKind::ThreeD).unwrap();
    apply(
        &mut project,
        json!([{"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Caixa"},
               {"op": "convert_to_mesh", "entity": "Caixa"}]),
    )
    .unwrap();
    let before = project.clone();
    let error = apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Caixa",
                "edit": {"type": "loop_cut", "edge": 42}}]),
    )
    .unwrap_err();
    assert_eq!(
        error,
        "Comando 0 (mesh_edit, o 1º do lote): A aresta 42 não existe na malha de Caixa. Nada \
         foi alterado."
    );
    let entity = &project.scenes[0].entities[0];
    let mesh = studio::mesh::source(entity).unwrap();
    let face = mesh.data().faces[0].id;
    let edge = mesh.data().edges[0].id;
    for (segment, expected) in [
        (
            json!({"face": 999, "from": {"edge": edge, "factor": 0.5},
                   "to": {"edge": edge, "factor": 0.5}}),
            "A face 999 não existe na malha de Caixa (segmento 0 do knife)",
        ),
        (
            json!({"face": face, "from": {"edge": edge, "factor": 0.5},
                   "to": {"edge": 4242, "factor": 0.5}}),
            "A aresta 4242 não existe na malha de Caixa (segmento 0 do knife)",
        ),
    ] {
        let error = apply(
            &mut project,
            json!([{"op": "mesh_edit", "entity": "Caixa",
                    "edit": {"type": "knife", "segments": [segment]}}]),
        )
        .unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
    assert_eq!(project, before);
}

/// set_material and paint take a texture by name or by the path of its file, as objects are
/// taken by name; a name two textures share is refused with both, and one no texture has says
/// what the field takes and the closest names.
#[test]
fn a_texture_is_taken_by_name_or_by_its_file() {
    let mut project = editing::blank_project("Pistola", SceneKind::ThreeD).unwrap();
    let texture = |name: &str, path: &str| Asset {
        id: new_id(),
        name: name.into(),
        path: path.into(),
        kind: AssetKind::Texture,
        model: None,
    };
    let frame = texture("Pistola - armação", "Pistola/Pistola - armação.png");
    let barrel = texture("Pistola - cano", "Pistola/Pistola - cano.png");
    let twins = [
        texture("Metal", "Pistola/Metal.png"),
        texture("Metal", "Cano/Metal.png"),
    ];
    project.assets.extend([
        frame.clone(),
        barrel.clone(),
        twins[0].clone(),
        twins[1].clone(),
    ]);
    apply(
        &mut project,
        json!([{"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                "name": "Armação"}]),
    )
    .unwrap();
    let shown = |project: &Project| {
        project.scenes[0].entities[0]
            .material
            .texture
            .clone()
            .unwrap_or_default()
    };
    for (given, wanted) in [
        ("Pistola - armação", &frame.id),
        ("pistola - CANO", &barrel.id),
        ("Pistola\\Pistola - armação.png", &frame.id),
        ("Cano/Metal.png", &twins[1].id),
        (barrel.id.as_str(), &barrel.id),
    ] {
        apply(
            &mut project,
            json!([{"op": "set_material", "entity": "Armação", "texture": given,
                    "color": [1, 1, 1, 1]}]),
        )
        .unwrap_or_else(|e| panic!("{given}: {e}"));
        assert_eq!(&shown(&project), wanted, "{given}");
    }
    let before = project.clone();
    let error = apply(
        &mut project,
        json!([{"op": "set_material", "entity": "Armação", "texture": "Metal"}]),
    )
    .unwrap_err();
    assert!(
        error.contains("\"Metal\" é o nome de 2 recursos")
            && error.contains("Pistola/Metal.png")
            && error.contains("Cano/Metal.png"),
        "{error}"
    );
    let error = apply(
        &mut project,
        json!([{"op": "set_material", "entity": "Armação", "texture": "Pistola - armacao"}]),
    )
    .unwrap_err();
    assert_eq!(
        error,
        "Comando 0 (set_material, o 1º do lote): A textura \"Pistola - armacao\" não existe no \
         projeto; texture aceita o nome, o caminho do arquivo ou o ID de uma textura. Texturas: \
         Pistola - armação, Pistola - cano, Metal. Nada foi alterado."
    );
    let error = apply(
        &mut project,
        json!([{"op": "paint", "texture": "Cano", "steps": [{"type": "fill", "at": [0, 0],
                "color": "#FFFFFF"}]}]),
    )
    .unwrap_err();
    assert!(
        error.contains("A textura \"Cano\" não existe no projeto; texture aceita o nome"),
        "{error}"
    );
    assert_eq!(project, before);
}

fn texture(name: &str, path: &str) -> Asset {
    Asset {
        id: new_id(),
        name: name.into(),
        path: path.into(),
        kind: AssetKind::Texture,
        model: None,
    }
}

/// The ready command of the tinted-texture warning names the object by name and, in a project
/// of several scenes, its scene: without it, pasted into a batch of another scene, the name
/// would find another object of that name there and whiten it instead of the tinted one.
#[test]
fn the_ready_command_of_a_tinted_texture_names_its_scene() {
    let mut project = editing::blank_project("Pistola", SceneKind::ThreeD).unwrap();
    project.scenes[0].name = "Pista".into();
    project.scenes.push(Scene::new("Menu", SceneKind::ThreeD));
    project.assets.push(texture(
        "Pistola - armação",
        "Pistola/Pistola - armação.png",
    ));
    apply(
        &mut project,
        json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Armação"},
            {"op": "create_entity", "scene": "Menu", "kind": {"type": "shape", "shape": "Cube"},
             "name": "Armação"},
            {"op": "set_material", "scene": "Menu", "entity": "Armação",
             "color": [0.45, 0.7, 0.8, 1]},
        ]),
    )
    .unwrap();
    let report = apply(
        &mut project,
        json!([{"op": "set_material", "scene": "Menu", "entity": "Armação",
                "texture": "Pistola - armação"}]),
    )
    .unwrap();
    let warning = report["warnings"][0].as_str().unwrap();
    assert!(
        warning.starts_with("Comando 0 (set_material, o 1º do lote): Armação mostra a textura"),
        "{warning}"
    );
    let (_, ready) = warning.split_once("use set_material ").unwrap();
    assert_eq!(
        ready,
        "{\"scene\": \"Menu\", \"entity\": \"Armação\", \"color\": [1, 1, 1, 1]}"
    );
    // Pasted as it is into a batch of the first scene, it whitens the tinted one.
    let mut command: Json = serde_json::from_str(ready).unwrap();
    command["op"] = json!("set_material");
    apply(&mut project, json!([command])).unwrap();
    let color = |scene: usize| project.scenes[scene].entities[0].material.color;
    assert_eq!(color(1), [1., 1., 1., 1.]);
    assert_ne!(
        color(0),
        color(1),
        "the object of the first scene keeps its colour"
    );
    // A scene two share a name with is named by its ID, the only exact reference left.
    project.scenes.push(Scene::new("Menu", SceneKind::ThreeD));
    let menu = project.scenes[1].id.clone();
    apply(
        &mut project,
        json!([{"op": "set_material", "scene": menu, "entity": "Armação",
                "color": [0.45, 0.7, 0.8, 1]}]),
    )
    .unwrap();
    let report = apply(
        &mut project,
        json!([{"op": "set_material", "scene": menu, "entity": "Armação",
                "texture": "Pistola - armação"}]),
    )
    .unwrap();
    let warning = report["warnings"][0].as_str().unwrap();
    assert!(
        warning.ends_with(&format!(
            "use set_material {{\"scene\": \"{}\", \"entity\": \"Armação\", \"color\": [1, 1, \
             1, 1]}}",
            menu
        )),
        "{warning}"
    );
}

/// update_entity's patch takes the textures of material.texture and ui.texture as set_material
/// does, by name or by the path of the file, and stores their IDs; null still clears.
#[test]
fn update_entity_takes_a_texture_by_name() {
    let mut project = editing::blank_project("Pistola", SceneKind::ThreeD).unwrap();
    let frame = texture("Pistola - armação", "Pistola/Pistola - armação.png");
    project.assets.push(frame.clone());
    apply(
        &mut project,
        json!([
            {"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"}, "name": "Armação"},
            {"op": "create_entity", "kind": {"type": "ui", "element": "Image"}, "name": "Mira"},
            {"op": "update_entity", "entity": "Armação",
             "patch": {"material": {"texture": "pistola - armação"}}},
            {"op": "update_entity", "entity": "Mira",
             "patch": {"ui": {"texture": "Pistola/Pistola - armação.png"}}},
        ]),
    )
    .unwrap();
    let named = |project: &Project, name: &str| {
        project.scenes[0]
            .entities
            .iter()
            .find(|e| e.name == name)
            .unwrap()
            .clone()
    };
    assert_eq!(
        named(&project, "Armação").material.texture,
        Some(frame.id.clone())
    );
    let mira = named(&project, "Mira");
    assert_eq!(mira.ui.unwrap().texture, Some(frame.id.clone()));
    let before = project.clone();
    let error = apply(
        &mut project,
        json!([{"op": "update_entity", "entity": "Mira",
                "patch": {"ui": {"texture": "Pistola - armacao"}}}]),
    )
    .unwrap_err();
    assert_eq!(
        error,
        "Comando 0 (update_entity, o 1º do lote): A textura \"Pistola - armacao\" não existe no \
         projeto; ui.texture aceita o nome, o caminho do arquivo ou o ID de uma textura. \
         Texturas: Pistola - armação. Nada foi alterado."
    );
    assert_eq!(project, before);
    apply(
        &mut project,
        json!([{"op": "update_entity", "entity": "Mira", "patch": {"ui": {"texture": null}}}]),
    )
    .unwrap();
    assert_eq!(named(&project, "Mira").ui.unwrap().texture, None);
}

/// A texture no asset has, in a project without textures, gets the command that creates one;
/// in a project of many, the closest five names and how many more there are.
#[test]
fn a_texture_that_does_not_exist_says_what_there_is() {
    let mut project = editing::blank_project("Pistola", SceneKind::ThreeD).unwrap();
    apply(
        &mut project,
        json!([{"op": "create_entity", "kind": {"type": "shape", "shape": "Cube"},
                "name": "Armação"}]),
    )
    .unwrap();
    let error = apply(
        &mut project,
        json!([{"op": "set_material", "entity": "Armação", "texture": "Metal"}]),
    )
    .unwrap_err();
    assert_eq!(
        error,
        "Comando 0 (set_material, o 1º do lote): A textura \"Metal\" não existe: o projeto não \
         tem texturas; crie uma com {\"op\": \"texture\", \"edit\": {\"type\": \"create\", \
         \"size\": [256, 256]}}, ou importe um PNG com oxy_import. Nada foi alterado."
    );
    for name in [
        "Metal 1", "Metal 2", "Metal 3", "Metal 4", "Metal 5", "Madeira", "Pedra",
    ] {
        project
            .assets
            .push(texture(name, &format!("Texturas/{name}.png")));
    }
    let error = apply(
        &mut project,
        json!([{"op": "set_material", "entity": "Armação", "texture": "Metal"}]),
    )
    .unwrap_err();
    assert!(
        error.contains(
            "texture aceita o nome, o caminho do arquivo ou o ID de uma textura. As de nome mais \
             parecido: Metal 1, Metal 2, Metal 3, Metal 4, Metal 5 (e mais 2)."
        ),
        "{error}"
    );
}
