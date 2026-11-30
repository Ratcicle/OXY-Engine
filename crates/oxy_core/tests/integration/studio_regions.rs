//! The frictions of the pistol an agent built only through the MCP (0.7.2): the mesh read
//! names the folded faces it counts, `{"folded": true}` selects them, and `where` takes
//! vertices and edges by a normal, so an agent edits a region without reading every id first.
use glam::Vec3;
use oxy_core::{
    command, document::*, editing, script::ScriptSources, studio::read, texture_cache::TextureCache,
};
use serde_json::{Value as Json, json};

/// A 3D project with a cube Ferrolho, 0.195 × 0.03 × 0.028 as the pistol's slide.
fn project() -> Project {
    let mut project = editing::blank_project("Pistola", SceneKind::ThreeD).unwrap();
    let mut slide = Entity::new("Ferrolho", Some(Primitive::Cube));
    slide.dimensions = [0.195, 0.03, 0.028];
    slide.transform.position = [-1.2, 1.0, 1.5];
    slide.transform.rotation = [0., 19.4f32.to_radians(), 0.];
    project.scenes[0].entities.push(slide);
    project
}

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

fn studio(project: &Project, args: Json) -> Result<Json, String> {
    read::answer(
        project,
        &TextureCache::default(),
        &project.scenes[0].id,
        &args,
    )
}

fn ids(value: &Json) -> Vec<u64> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("a list: {value}"))
        .iter()
        .map(|id| id["id"].as_u64().unwrap_or_else(|| id.as_u64().unwrap()))
        .collect()
}

/// The vertices of Ferrolho, by id, at their positions in the mesh.
fn vertices(project: &Project) -> Vec<(u64, Vec3)> {
    let read = studio(
        project,
        json!({"what": "components", "entity": "Ferrolho",
               "select": {"mode": "vertex", "all": true}}),
    )
    .unwrap();
    read["vertices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            let p: Vec<f32> = v["position"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_f64().unwrap() as f32)
                .collect();
            (v["id"].as_u64().unwrap(), Vec3::new(p[0], p[1], p[2]))
        })
        .collect()
}

#[test]
fn the_mesh_read_names_its_folded_faces_and_select_takes_them() {
    let mut project = project();
    // Flat at first: no list, a count of 0, and a refusal that says why.
    let flat = studio(&project, json!({"what": "mesh", "entity": "Ferrolho"})).unwrap();
    assert_eq!(flat["counts"]["folded_faces"], 0, "{flat}");
    assert!(flat.get("folded_faces").is_none(), "{flat}");
    let error = apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Ferrolho", "select": {"folded": true},
                "edit": {"type": "triangulate"}}]),
    )
    .unwrap_err();
    assert!(
        error.contains("A malha de Ferrolho não tem faces dobradas"),
        "{error}"
    );

    // One corner of the top raised a millimetre: the top no longer lies in one plane.
    let top = studio(
        &project,
        json!({"what": "components", "entity": "Ferrolho",
               "select": {"mode": "face", "where": {"normal": [0, 1, 0]}}}),
    )
    .unwrap();
    let top_face = ids(&top["faces"])[0];
    let corner = top["faces"][0]["vertices"][0].as_u64().unwrap();
    apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Ferrolho",
                "select": {"mode": "vertex", "ids": [corner]},
                "edit": {"type": "transform", "move": [0, 0.001, 0]}}]),
    )
    .unwrap();
    let bent = studio(&project, json!({"what": "mesh", "entity": "Ferrolho"})).unwrap();
    assert_eq!(bent["counts"]["folded_faces"], 1, "{bent}");
    assert_eq!(bent["folded_faces"], json!([top_face]), "{bent}");
    // The components read and a capture's highlight take the same spec.
    let listed = studio(
        &project,
        json!({"what": "components", "entity": "Ferrolho", "select": {"folded": true}}),
    )
    .unwrap();
    assert_eq!(ids(&listed["faces"]), vec![top_face]);

    // Triangulating them, as the agent did by hand with their ids, leaves none.
    apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Ferrolho", "select": {"folded": true},
                "edit": {"type": "triangulate"}}]),
    )
    .unwrap();
    let fixed = studio(&project, json!({"what": "mesh", "entity": "Ferrolho"})).unwrap();
    assert_eq!(fixed["counts"]["folded_faces"], 0, "{fixed}");
    assert!(fixed.get("folded_faces").is_none(), "{fixed}");
}

#[test]
fn where_moves_vertices_and_edges_of_a_region_by_its_normal() {
    let mut project = project();
    let before = vertices(&project);
    // The top of the slide's back half, in the scene's axes (the piece is turned 19.4°): the
    // vertices on faces facing up whose middle lies behind the slide's centre.
    let region = json!({"mode": "vertex", "where": {"normal": [0, 1, 0], "within": 1,
        "box": {"min": [-1, -1, -1], "max": [0, 1, 1]}}});
    let chosen = studio(
        &project,
        json!({"what": "components", "entity": "Ferrolho", "select": region}),
    )
    .unwrap();
    let picked = ids(&chosen["vertices"]);
    assert_eq!(picked.len(), 2, "{chosen}");
    for (id, position) in &before {
        let wanted = position.y > 0. && position.x < 0.;
        assert_eq!(picked.contains(id), wanted, "{id} at {position}");
    }
    apply(
        &mut project,
        json!([{"op": "mesh_edit", "entity": "Ferrolho", "select": region,
                "edit": {"type": "transform", "move": [0, -0.0045, 0]}}]),
    )
    .unwrap();
    for ((id, was), (_, now)) in before.iter().zip(vertices(&project)) {
        let lowered = if picked.contains(id) { 0.0045 } else { 0. };
        assert!(
            (was.y - lowered - now.y).abs() < 1e-6,
            "{id}: {was} -> {now}"
        );
    }

    // Edges too: the four sides of the bottom, in the scene, through the piece's turn.
    let bottom = studio(
        &project,
        json!({"what": "components", "entity": "Ferrolho", "space": "world",
               "select": {"mode": "edge", "where": {"normal": [0, -1, 0], "space": "world"}}}),
    )
    .unwrap();
    assert_eq!(bottom["total"], 4, "{bottom}");
    for edge in bottom["edges"].as_array().unwrap() {
        assert_eq!(edge["faces"].as_array().unwrap().len(), 2, "{edge}");
    }
}
