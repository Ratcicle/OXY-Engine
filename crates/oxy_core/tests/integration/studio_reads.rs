//! oxy_studio's reads (`studio::read::answer`): each one gives what the core of the Estúdio
//! holds or computes (the mesh a shape converts to, its islands, the pixels, the poses), with
//! every float as the f32 stored, page by page, and refuses what it cannot answer by name.
use glam::Vec3;
use oxy_core::{
    animation::{Clip, Interpolation, Keyframe, pose},
    document::*,
    editing,
    geometry::{MeshData, uv},
    painting::{PaintImage, mask::face_mask, palette},
    studio::{mesh as studio_mesh, read},
    texture_cache::TextureCache,
};
use serde_json::{Value as Json, json};
use std::f32::consts::TAU;

const SIZE: [u32; 2] = [64, 48];

/// A 3D project with a cube Caixa painted on Pele (each face its own colour, one white pixel
/// in its corner), a cube Outra without a texture, and Boneco with an animation Andar of its
/// piece Braço.
fn project() -> (Project, TextureCache) {
    let mut project = editing::blank_project("Leituras", SceneKind::ThreeD).unwrap();
    let texture = new_id();
    project.assets.push(Asset {
        id: texture.clone(),
        name: "Pele".into(),
        path: "Pele.png".into(),
        kind: AssetKind::Texture,
        model: None,
    });
    let mut caixa = Entity::new("Caixa", Some(Primitive::Cube));
    caixa.material.texture = Some(texture.clone());
    caixa.transform.position = [0.1, 2., -0.3];
    let mut outra = Entity::new("Outra", Some(Primitive::Cube));
    outra.mesh = Some(studio_mesh::source(&outra).unwrap());
    outra.primitive = None;
    let mut boneco = Entity::new("Boneco", None);
    boneco.id = "boneco".into();
    let mut braco = Entity::new("Braço", Some(Primitive::Cube));
    braco.id = "braco".into();
    braco.parent = Some(boneco.id.clone());
    braco.transform.position = [1., 1., 0.];
    let mut clip = Clip::new("Andar");
    clip.id = "andar".into();
    let key = |time: f32, y: f32, turn: f32| Keyframe {
        time,
        transform: Transform {
            position: [1., y, 0.],
            rotation: [0., turn, 0.],
            ..Transform::default()
        },
        interpolation: Interpolation::Linear,
    };
    clip.insert_key(&braco.id, key(0., 1., 0.));
    clip.insert_key(&braco.id, key(1. / 3., 1.1, 0.));
    clip.insert_key(&braco.id, key(1., 1.3, TAU));
    boneco.clips.push(clip);
    project.scenes[0]
        .entities
        .extend([caixa, outra, boneco, braco]);
    let mut images = TextureCache::default();
    images.configure(std::path::Path::new("."), &project);
    let mesh = studio_mesh::source(named(&project, "Caixa")).unwrap();
    let mut image = PaintImage::new(SIZE[0], SIZE[1], [0, 0, 0, 0]).unwrap();
    for (n, face) in mesh.data().faces.iter().enumerate() {
        image.fill_faces(&mesh, &[face.id], face_color(n)).unwrap();
        let [left, top, ..] = face_mask(&mesh, &[face.id], SIZE)
            .unwrap()
            .bounds()
            .unwrap();
        image.set_pixel(left, top, [255, 255, 255, 255]);
    }
    images.insert(texture, image);
    images.mark_saved();
    (project, images)
}

fn face_color(n: usize) -> [u8; 4] {
    [30 * n as u8, 200, 10, 255]
}

fn named<'a>(project: &'a Project, name: &str) -> &'a Entity {
    project.scenes[0]
        .entities
        .iter()
        .find(|e| e.name == name)
        .unwrap()
}

fn read(project: &Project, images: &TextureCache, args: Json) -> Result<Json, String> {
    read::answer(project, images, &project.scenes[0].id, &args)
}

fn floats(value: &Json) -> Vec<f32> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap() as f32)
        .collect()
}

#[test]
fn a_shape_reads_as_the_mesh_converting_it_gives() {
    let (project, images) = project();
    let caixa = named(&project, "Caixa");
    let mesh = studio_mesh::source(caixa).unwrap();
    let answer = read(
        &project,
        &images,
        json!({"what": "mesh", "entity": "caixa"}),
    )
    .unwrap();
    assert_eq!(answer["from_shape"], "Cube");
    assert_eq!(answer["counts"]["vertices"], mesh.data().vertices.len());
    assert_eq!(answer["counts"]["faces"], 6);
    assert_eq!(answer["counts"]["triangles"], 12);
    assert_eq!(answer["counts"]["islands"], uv::islands(&mesh).len());
    assert_eq!(answer["next_id"], mesh.data().next_id);
    assert_eq!(answer["shading"], "flat");
    assert_eq!(answer["texture"]["name"], "Pele");
    assert_eq!(answer["texture"]["size"], json!(SIZE));
    let (min, max) = mesh.prepared().bounds.unwrap();
    assert_eq!(floats(&answer["bounds"]["min"]), min.to_array());
    let world = Vec3::from(caixa.transform.position);
    assert_eq!(
        floats(&answer["world_bounds"]["max"]),
        (max + world).to_array()
    );
    // A mesh of its own has no from_shape and no texture.
    let outra = read(
        &project,
        &images,
        json!({"what": "mesh", "entity": "Outra"}),
    )
    .unwrap();
    assert!(outra.get("from_shape").is_none(), "{outra}");
    assert_eq!(outra["texture"], Json::Null);
}

#[test]
fn components_give_each_face_edge_and_vertex_page_by_page() {
    let (project, images) = project();
    let caixa = named(&project, "Caixa");
    let mesh = studio_mesh::source(caixa).unwrap();
    let data = mesh.data();
    let prepared = mesh.prepared();
    let first = read(
        &project,
        &images,
        json!({"what": "components", "entity": "Caixa", "limit": 4}),
    )
    .unwrap();
    assert_eq!(first["mode"], "face");
    assert_eq!(first["total"], 6);
    assert_eq!(first["next_offset"], 4);
    let rest = read(
        &project,
        &images,
        json!({"what": "components", "entity": "Caixa", "offset": 4}),
    )
    .unwrap();
    assert!(rest.get("next_offset").is_none());
    // limit 0 counts: no page follows it, as data pages too.
    for args in [
        json!({"what": "components", "entity": "Caixa", "limit": 0}),
        json!({"what": "components", "entity": "Caixa", "limit": 0, "data": true}),
    ] {
        let count = read(&project, &images, args.clone()).unwrap();
        assert!(count.get("next_offset").is_none(), "{args}: {count}");
    }
    let count = read(
        &project,
        &images,
        json!({"what": "components", "entity": "Caixa", "limit": 0}),
    )
    .unwrap();
    assert_eq!((&count["total"], &count["faces"]), (&json!(6), &json!([])));
    let faces: Vec<&Json> = first["faces"]
        .as_array()
        .unwrap()
        .iter()
        .chain(rest["faces"].as_array().unwrap())
        .collect();
    assert_eq!(faces.len(), 6);
    for (index, (face, read)) in data.faces.iter().zip(faces).enumerate() {
        assert_eq!(read["id"], face.id);
        let vertices: Vec<u32> = face.corners.iter().map(|c| c.vertex).collect();
        assert_eq!(read["vertices"], json!(vertices));
        assert_eq!(read["edges"].as_array().unwrap().len(), 4);
        assert_eq!(
            floats(&read["normal"]),
            prepared.face_normals[index].to_array()
        );
        let center: Vec3 = vertices
            .iter()
            .map(|&v| mesh.position(v).unwrap())
            .sum::<Vec3>()
            / 4.;
        assert_eq!(floats(&read["center"]), center.to_array());
        assert!((read["area"].as_f64().unwrap() - 1.).abs() < 1e-6, "{read}");
    }
    // In the scene, centers move with the object; a selection by normal takes one face.
    let top = read(
        &project,
        &images,
        json!({"what": "components", "entity": "Caixa", "space": "world",
               "select": {"mode": "face", "where": {"normal": [0, 1, 0]}}}),
    )
    .unwrap();
    assert_eq!(top["total"], 1);
    assert_eq!(top["space"], "world");
    let center = floats(&top["faces"][0]["center"]);
    assert_eq!(center, [0.1, 2.5, -0.3]);
    assert_eq!(floats(&top["faces"][0]["normal"]), [0., 1., 0.]);
    // Edges and vertices.
    let edges = read(
        &project,
        &images,
        json!({"what": "components", "entity": "Caixa",
               "select": {"mode": "edge", "all": true}, "limit": 1}),
    )
    .unwrap();
    assert_eq!(edges["total"], data.edges.len());
    let edge = &data.edges[0];
    assert_eq!(edges["edges"][0]["vertices"], json!(edge.vertices));
    assert_eq!(edges["edges"][0]["faces"].as_array().unwrap().len(), 2);
    assert_eq!(edges["edges"][0]["length"], 1.0);
    let vertices = read(
        &project,
        &images,
        json!({"what": "components", "entity": "Caixa",
               "select": {"mode": "vertex", "ids": [data.vertices[2].id]}}),
    )
    .unwrap();
    assert_eq!(
        floats(&vertices["vertices"][0]["position"]),
        data.vertices[2].position
    );
}

#[test]
fn data_pages_put_back_together_the_mesh_as_stored() {
    let (project, images) = project();
    let mesh = studio_mesh::source(named(&project, "Caixa")).unwrap();
    let mut whole = json!({"vertices": [], "edges": [], "faces": []});
    let mut offset = 0;
    let mut pages = 0;
    loop {
        let page = read(
            &project,
            &images,
            json!({"what": "components", "entity": "Caixa", "data": true,
                   "limit": 5, "offset": offset}),
        )
        .unwrap();
        pages += 1;
        assert_eq!(page["totals"]["edges"], mesh.data().edges.len());
        for key in ["vertices", "edges", "faces"] {
            let items = page["data"][key].as_array().unwrap().clone();
            whole[key].as_array_mut().unwrap().extend(items);
        }
        whole["next_id"] = page["data"]["next_id"].clone();
        whole["shading"] = page["data"]["shading"].clone();
        match page["next_offset"].as_u64() {
            Some(next) => offset = next as usize,
            None => break,
        }
    }
    assert_eq!(pages, mesh.data().edges.len().div_ceil(5));
    let back: MeshData = serde_json::from_value(whole).unwrap();
    assert_eq!(&back, mesh.data(), "every float reads back as stored");
}

#[test]
fn uv_reads_islands_overlaps_density_and_corners_in_pixels() {
    let (project, images) = project();
    let mesh = studio_mesh::source(named(&project, "Caixa")).unwrap();
    let answer = read(&project, &images, json!({"what": "uv", "entity": "Caixa"})).unwrap();
    let islands = uv::islands(&mesh);
    assert_eq!(answer["size"], json!(SIZE));
    assert_eq!(answer["total"], islands.len());
    assert_eq!(answer["overlaps_total"], 0);
    let all: Vec<u32> = mesh.data().faces.iter().map(|f| f.id).collect();
    assert_eq!(
        answer["texel_density"].as_f64().unwrap() as f32,
        uv::texel_density(&mesh, &all, SIZE).unwrap()
    );
    let first = &answer["islands"][0];
    assert_eq!(first["faces"], json!(islands[0].faces));
    assert_eq!(
        floats(&first["bounds_px"]["min"]),
        [
            islands[0].bounds.min.x * SIZE[0] as f32,
            islands[0].bounds.min.y * SIZE[1] as f32
        ]
    );
    assert!(first["area"].as_f64().unwrap() > 0.);
    // The corners of one face, in UV and in pixels.
    let face = &mesh.data().faces[1];
    let corners = read(
        &project,
        &images,
        json!({"what": "uv", "entity": "Caixa", "select": {"mode": "face", "ids": [face.id]}}),
    )
    .unwrap();
    assert_eq!(corners["total"], 1);
    let listed = &corners["faces"][0]["corners"];
    for (corner, read) in face.corners.iter().zip(listed.as_array().unwrap()) {
        assert_eq!(read["vertex"], corner.vertex);
        assert_eq!(floats(&read["uv"]), corner.uv);
        assert_eq!(
            floats(&read["px"]),
            [corner.uv[0] * SIZE[0] as f32, corner.uv[1] * SIZE[1] as f32]
        );
    }
    // Two faces on one another are told, without a texture on the plain atlas.
    let mut stacked = project.clone();
    let outra = stacked.scenes[0]
        .entities
        .iter_mut()
        .find(|e| e.name == "Outra")
        .unwrap();
    let mut data = outra.mesh.as_ref().unwrap().data().clone();
    let first_uvs: Vec<[f32; 2]> = data.faces[0].corners.iter().map(|c| c.uv).collect();
    for (corner, uv) in data.faces[1].corners.iter_mut().zip(first_uvs) {
        corner.uv = uv;
    }
    let (a, b) = (data.faces[0].id, data.faces[1].id);
    outra.mesh = Some(oxy_core::geometry::EditableMesh::new(data).unwrap());
    let answer = read(&stacked, &images, json!({"what": "uv", "entity": "Outra"})).unwrap();
    assert_eq!(answer["size"], json!(studio_mesh::PLAIN_ATLAS));
    assert_eq!(answer["texture"], Json::Null);
    assert_eq!(answer["overlaps_total"], 1, "{answer}");
    assert_eq!(answer["overlaps"][0]["faces"], json!([a, b]));
    assert_eq!(answer["overlapping_faces"], json!([a, b]));
}

#[test]
fn texture_reads_pixels_boxes_palettes_and_the_colour_of_each_face() {
    let (project, images) = project();
    let id = named(&project, "Caixa").material.texture.clone().unwrap();
    let image = images.get(&id).unwrap().clone();
    let answer = read(
        &project,
        &images,
        json!({"what": "texture", "entity": "Caixa", "at": [[0, 0], [63, 47], [10, 20]],
               "box": {"min": [0, 0], "max": [3, 1]}, "palette": 4, "top": 2}),
    )
    .unwrap();
    assert_eq!(answer["size"], json!(SIZE));
    for (sample, [x, y]) in
        answer["samples"]
            .as_array()
            .unwrap()
            .iter()
            .zip([[0, 0], [63, 47], [10, 20]])
    {
        assert_eq!(sample["color"], palette::to_hex(image.pixel(x, y)));
    }
    let boxed = &answer["box"];
    assert_eq!(boxed["pixels"], 8);
    assert!(boxed["colors"].as_array().unwrap().len() <= 2);
    let covered: f64 = boxed["colors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["coverage"].as_f64().unwrap())
        .sum();
    assert!(covered <= 1. + 1e-6);
    let expected: Vec<String> = palette::from_image(&image, 4)
        .unwrap()
        .into_iter()
        .map(palette::to_hex)
        .collect();
    assert_eq!(answer["palette"], json!(expected));
    // Each face shows its own colour most, its white corner aside.
    let faces = read(
        &project,
        &images,
        json!({"what": "texture", "entity": "Caixa", "faces": true, "limit": 4}),
    )
    .unwrap();
    assert_eq!(faces["faces"]["total"], 6);
    assert_eq!(faces["faces"]["next_offset"], 4);
    let mesh = studio_mesh::source(named(&project, "Caixa")).unwrap();
    for (n, item) in faces["faces"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        assert_eq!(item["face"], mesh.data().faces[n].id);
        assert_eq!(item["color"], palette::to_hex(face_color(n)), "{item}");
        let pixels = face_mask(&mesh, &[mesh.data().faces[n].id], SIZE)
            .unwrap()
            .count();
        assert_eq!(item["pixels"], pixels);
    }
    // By the texture's name, the whole image's colours when nothing is asked.
    let whole = read(
        &project,
        &images,
        json!({"what": "texture", "texture": "pele"}),
    )
    .unwrap();
    assert_eq!(whole["image"]["pixels"], SIZE[0] * SIZE[1]);
    assert!(whole.get("entity").is_none());
    // By the path of its file, as set_material and paint take it; a text no texture has says
    // what the field takes and the textures there are.
    let by_path = read(
        &project,
        &images,
        json!({"what": "texture", "texture": "Pele.png"}),
    )
    .unwrap();
    assert_eq!(by_path, whole);
    assert_eq!(
        read(
            &project,
            &images,
            json!({"what": "texture", "texture": "Pelle"})
        )
        .unwrap_err(),
        "A textura \"Pelle\" não existe no projeto; texture aceita o nome, o caminho do arquivo \
         ou o ID de uma textura. Texturas: Pele"
    );
}

#[test]
fn clip_reads_keys_exactly_poses_at_times_and_long_turns() {
    let (project, images) = project();
    let scene = &project.scenes[0];
    let boneco = named(&project, "Boneco");
    let clip = &boneco.clips[0];
    let answer = read(
        &project,
        &images,
        json!({"what": "clip", "entity": "Boneco", "clip": "andar", "times": [0.25, 1.0],
               "world": true, "limit": 2}),
    )
    .unwrap();
    assert_eq!(answer["clip"]["name"], "Andar");
    assert_eq!(answer["keys"]["total"], 3);
    assert_eq!(answer["keys"]["next_offset"], 2);
    let second = &answer["keys"]["items"][1];
    assert_eq!(second["target"], "braco");
    assert_eq!(second["name"], "Braço");
    assert_eq!(second["time"].as_f64().unwrap() as f32, 1. / 3.);
    assert_eq!(second["interpolation"], "linear");
    assert_eq!(floats(&second["position"]), [1., 1.1, 0.]);
    // The pose is pose_at's, and the world position the pivot through the posed parents.
    let expected = pose::pose_at(scene, clip, &["braco".to_owned()], 0.25);
    let posed = &answer["poses"][0]["pieces"][0];
    assert_eq!(answer["poses"][0]["time"], 0.25);
    assert_eq!(
        floats(&posed["position"]),
        expected.pieces[0].transform.position
    );
    assert_eq!(
        floats(&posed["rotation"]),
        expected.pieces[0].transform.rotation
    );
    // Boneco sits at the origin unturned, so here the world position is the local one.
    assert_eq!(
        floats(&posed["world_position"]),
        expected.pieces[0].transform.position
    );
    // Moved, turned a quarter about Y and doubled, Boneco carries the posed Braço; a pivot of
    // Braço's own does not move where its pivot lands. At 0.25 s Braço is at [1, 1.075, 0]
    // (a quarter of the way from y 1 to 1.1 is three quarters of 0.1), so in the world it is
    // [2, 0, -1] + turn([2, 2.15, 0]) = [2, 2.15, -3].
    let mut carried = project.clone();
    for e in &mut carried.scenes[0].entities {
        match e.id.as_str() {
            "boneco" => {
                e.transform.position = [2., 0., -1.];
                e.transform.rotation = [0., std::f32::consts::FRAC_PI_2, 0.];
                e.transform.scale = [2.; 3];
            }
            "braco" => e.transform.pivot = [0.5, 0., 0.],
            _ => {}
        }
    }
    let answer = read(
        &carried,
        &images,
        json!({"what": "clip", "entity": "Boneco", "clip": "andar", "times": [0.25],
               "world": true}),
    )
    .unwrap();
    let posed = &answer["poses"][0]["pieces"][0];
    let local = floats(&posed["position"]);
    assert_eq!(local, expected.pieces[0].transform.position);
    let world = floats(&posed["world_position"]);
    assert_ne!(world, local);
    for (read, hand) in world.iter().zip([2., 2.15, -3.]) {
        assert!((read - hand).abs() < 1e-5, "{world:?}");
    }
    // The turn of a whole turn plays the short way.
    assert_eq!(answer["long_turns"][0]["target"], "braco");
    let turns = &answer["long_turns"][0]["turns"][0];
    assert_eq!(floats(turns), [1. / 3., 1.]);
    // targets names the pieces; an instant outside the clip is refused.
    let only = read(
        &project,
        &images,
        json!({"what": "clip", "entity": "Boneco", "clip": "Andar", "times": [0],
               "targets": ["self"]}),
    )
    .unwrap();
    assert_eq!(only["poses"][0]["pieces"][0]["target"], "boneco");
    let error = read(
        &project,
        &images,
        json!({"what": "clip", "entity": "Boneco", "clip": "Andar", "times": [1.5]}),
    )
    .unwrap_err();
    assert_eq!(
        error,
        "times: 1,5 s fica fora da animação Andar (de 0 a 1 s)"
    );
}

#[test]
fn every_refusal_names_what_is_wrong() {
    let (project, images) = project();
    let refused = |args: Json| read(&project, &images, args).unwrap_err();
    assert!(refused(json!({})).starts_with("Informe what"));
    assert_eq!(
        refused(json!({"what": "malha"})),
        "what inválido: `malha`; use mesh, components, uv, texture, clip"
    );
    assert_eq!(
        refused(json!({"what": "mesh", "entity": "Caixa", "times": [0]})),
        "times só vale com what clip; what mesh não o usa"
    );
    assert_eq!(
        refused(json!({"what": "components", "entity": "Caixa", "selct": {}})),
        "selct: opção desconhecida do oxy_studio com what components; quis dizer select?"
    );
    assert!(refused(json!({"what": "uv"})).starts_with("Informe entity"));
    assert!(refused(json!({"what": "clip", "entity": "Boneco"})).starts_with("Informe clip"));
    assert!(
        refused(json!({"what": "components", "entity": "Caixa", "select": {"from": 0}}))
            .contains("from só vale dentro de um lote")
    );
    assert!(
        refused(
            json!({"what": "components", "entity": "Caixa", "data": true,
                       "select": {"mode": "face", "all": true}})
        )
        .contains("tire select")
    );
    assert_eq!(
        refused(json!({"what": "components", "entity": "Caixa",
                       "select": {"mode": "face", "ids": [999]}})),
        "A face 999 não existe na malha de Caixa"
    );
    assert_eq!(
        refused(json!({"what": "texture", "entity": "Caixa", "at": [[64, 0]]})),
        "at: o pixel [64, 0] fica fora da textura (64×48)"
    );
    assert!(
        refused(json!({"what": "texture", "entity": "Outra"})).starts_with("Outra não tem textura")
    );
    assert!(
        refused(json!({"what": "texture", "texture": "Pele", "faces": true}))
            .starts_with("faces precisa de entity")
    );
    assert!(refused(json!({"what": "mesh", "entity": "Ninguém"})).contains("Ninguém"));
    assert!(
        refused(json!({"what": "clip", "entity": "Boneco", "clip": "Correr"}))
            .contains("não tem a animação Correr")
    );
    // A texture whose pixels the cache cannot read says so by its name.
    let error = read(
        &project,
        &TextureCache::default(),
        json!({"what": "uv", "entity": "Caixa"}),
    )
    .unwrap_err();
    assert_eq!(error, "Os pixels da textura Pele não estão disponíveis");
}

#[test]
fn null_options_count_as_left_out() {
    let (project, images) = project();
    // A client that sends every option it leaves unset as null, those of other reads too.
    let answer = read(
        &project,
        &images,
        json!({"what": "mesh", "entity": "Caixa", "scene": null, "select": null,
               "times": null, "clip": null, "box": null, "data": null}),
    )
    .unwrap();
    assert_eq!(answer["counts"]["faces"], 6);
    let page = read(
        &project,
        &images,
        json!({"what": "components", "entity": "Caixa", "select": null, "space": null,
               "limit": null, "at": null, "world": null}),
    )
    .unwrap();
    assert_eq!(page["total"], 6);
    // A value given to another read's option is still refused.
    assert_eq!(
        read(
            &project,
            &images,
            json!({"what": "mesh", "entity": "Caixa", "select": {"mode": "face", "all": true}}),
        )
        .unwrap_err(),
        "select só vale com what components ou uv ou texture; what mesh não o usa"
    );
}

#[test]
fn a_flat_shape_and_a_group_have_no_mesh_to_read() {
    let mut project = editing::blank_project("Plano", SceneKind::TwoD).unwrap();
    let texture = new_id();
    project.assets.push(Asset {
        id: texture.clone(),
        name: "Pele".into(),
        path: "Pele.png".into(),
        kind: AssetKind::Texture,
        model: None,
    });
    let mut placa = Entity::new("Placa", Some(Primitive::Rectangle));
    placa.material.texture = Some(texture.clone());
    project.scenes[0]
        .entities
        .extend([placa, Entity::new("Grupo", None)]);
    let mut images = TextureCache::default();
    images.configure(std::path::Path::new("."), &project);
    images.insert(texture, PaintImage::new(8, 8, [0, 0, 0, 255]).unwrap());
    let flat = "Placa é uma forma 2D, Retângulo (Rectangle): só as formas 3D viram malha editável";
    for args in [
        json!({"what": "mesh", "entity": "Placa"}),
        json!({"what": "components", "entity": "Placa"}),
        json!({"what": "uv", "entity": "Placa"}),
        json!({"what": "texture", "entity": "Placa", "faces": true}),
    ] {
        assert_eq!(
            read(&project, &images, args.clone()).unwrap_err(),
            flat,
            "{args}"
        );
    }
    // Its pixels still read: only the faces need a mesh.
    let pixels = read(
        &project,
        &images,
        json!({"what": "texture", "entity": "Placa", "at": [[0, 0]]}),
    )
    .unwrap();
    assert_eq!(pixels["samples"][0]["color"], "#000000");
    for what in ["mesh", "components", "uv"] {
        assert_eq!(
            read(&project, &images, json!({"what": what, "entity": "Grupo"})).unwrap_err(),
            "Grupo não tem forma própria para ler a malha (é um grupo, uma câmera ou um \
             elemento de interface)"
        );
    }
}
