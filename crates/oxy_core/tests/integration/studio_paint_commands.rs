//! uv_edit, texture and paint as agents give them to oxy_apply: each one leaves the UVs, the
//! texture and the pixels the core call of the Estúdio makes; a batch is all or nothing (the
//! pixels too), `{"from": N}` reads the faces an earlier command took, and one undo step takes
//! the UVs and the pixels back.
use glam::Vec2;
use oxy_core::{
    command,
    document::*,
    edit_history::CommandHistory,
    editing,
    geometry::{
        ComponentId, EditableMesh,
        uv::{self, Flip, UvSelection},
    },
    painting::{
        Brush, BrushShape, PaintImage, StrokeMask,
        mask::{face_mask, piece_mask},
        resize::{self, Anchor},
        uv_move::move_pixels,
    },
    script::ScriptSources,
    studio::{
        mesh as studio_mesh,
        paint::faces_mask,
        select::{Context, Spec},
        uv::{LIVE_MAX_SIDE, ProjectView},
    },
    texture_cache::TextureCache,
};
use serde_json::{Value as Json, json};

const SIZE: [u32; 2] = [96, 64];
const BASE: [u8; 4] = [40, 90, 200, 255];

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

fn named<'a>(project: &'a Project, name: &str) -> &'a Entity {
    project.scenes[0]
        .entities
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("{name}"))
}

/// A 3D project with a cube Caixa painted on Pele (96×64, one mark at (1, 2)) and a cube Outra
/// without a texture; the images as the editor keeps them, read from their PNGs.
fn painted() -> (Project, TextureCache, Id) {
    let mut project = editing::blank_project("Estúdio", SceneKind::ThreeD).unwrap();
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
    project.scenes[0].entities.push(caixa);
    project.scenes[0]
        .entities
        .push(Entity::new("Outra", Some(Primitive::Cube)));
    let mut images = TextureCache::default();
    images.configure(std::path::Path::new("."), &project);
    let mut image = PaintImage::new(SIZE[0], SIZE[1], BASE).unwrap();
    // The faces of the cube show something of their own, with a mark in a corner, so turning
    // one moves pixels.
    let mesh = studio_mesh::source(named(&project, "Caixa")).unwrap();
    for (n, face) in mesh.data().faces.iter().enumerate() {
        image
            .fill_faces(&mesh, &[face.id], [20 * n as u8, 200, 30, 255])
            .unwrap();
        let [left, top, ..] = face_mask(&mesh, &[face.id], SIZE)
            .unwrap()
            .bounds()
            .unwrap();
        image.set_pixel(left, top, [255, 255, 255, 255]);
    }
    image.set_pixel(1, 2, [250, 10, 10, 255]);
    images.insert(texture.clone(), image);
    images.mark_saved();
    (project, images, texture)
}

fn top() -> Json {
    json!({"mode": "face", "where": {"normal": [0, 1, 0]}})
}

/// The mesh the Estúdio edits `name` from and the faces `select` names on it.
fn source(project: &Project, name: &str, select: &Json) -> (EditableMesh, Vec<ComponentId>) {
    let e = named(project, name);
    let mesh = studio_mesh::source(e).unwrap();
    let world = project.scenes[0].world_matrix(&e.id).unwrap();
    let faces = Spec::parse(select)
        .unwrap()
        .resolve(&mesh, &Context::new(&e.name, world))
        .unwrap()
        .ids;
    (mesh, faces)
}

fn pixels(images: &TextureCache, id: &str) -> PaintImage {
    images.get(id).unwrap().clone()
}

#[test]
fn every_uv_edit_is_the_core_call_of_the_uv_tab_in_pixels() {
    type Core = fn(&EditableMesh, &[ComponentId], &UvSelection) -> Result<EditableMesh, String>;
    let cases: Vec<(Json, bool, Core)> = vec![
        (json!({"type": "quarter", "turns": 1}), false, |m, _, s| {
            uv::rotate_quarter(m, s, 1, SIZE)
        }),
        (json!({"type": "quarter", "turns": -3}), true, |m, _, s| {
            uv::rotate_quarter(m, s, -3, SIZE)
        }),
        (json!({"type": "mirror", "axis": "u"}), false, |m, _, s| {
            uv::mirror(m, s, Flip::Horizontal, None, SIZE)
        }),
        (json!({"type": "mirror", "axis": "v"}), false, |m, _, s| {
            uv::mirror(m, s, Flip::Vertical, None, SIZE)
        }),
        (json!({"type": "scale", "by": 0.5}), false, |m, _, s| {
            uv::scale(m, s, Vec2::splat(0.5), None, SIZE)
        }),
        (
            json!({"type": "scale", "by": [0.5, 0.25], "about": [10, 8]}),
            false,
            |m, _, s| {
                uv::scale(
                    m,
                    s,
                    Vec2::new(0.5, 0.25),
                    Some(Vec2::new(10. / 96., 8. / 64.)),
                    SIZE,
                )
            },
        ),
        (
            json!({"type": "rotate", "degrees": 180}),
            false,
            |m, _, s| uv::rotate(m, s, 180f32.to_radians(), None, SIZE),
        ),
        (json!({"type": "move", "by": [2, 3]}), false, |m, _, s| {
            uv::translate(m, s, Vec2::new(2. / 96., 3. / 64.), SIZE)
        }),
        (json!({"type": "move", "by": [-2, -3]}), false, |m, _, s| {
            uv::translate(m, s, Vec2::new(-2. / 96., -3. / 64.), SIZE)
        }),
        (
            json!({"type": "move", "by": [-500, 0]}),
            false,
            |m, _, s| uv::translate(m, s, Vec2::new(-500. / 96., 0.), SIZE),
        ),
        (json!({"type": "snap"}), false, |m, _, s| {
            uv::snap_to_pixels(m, s, SIZE).map(|snapped| snapped.mesh)
        }),
        (json!({"type": "auto"}), false, |m, f, _| {
            uv::auto_layout(m, f, SIZE, None).map(|layout| layout.mesh)
        }),
        (json!({"type": "auto", "density": 4}), false, |m, f, _| {
            uv::auto_layout(m, f, SIZE, Some(4.)).map(|layout| layout.mesh)
        }),
        (
            json!({"type": "project", "view": "top"}),
            false,
            |m, f, _| {
                let view = ProjectView::Ready(oxy_core::studio::curve::PlaneView::Top);
                let target = uv::projection_target(m, f);
                uv::project_from_view(m, f, view.matrix().unwrap(), target, SIZE)
            },
        ),
        (
            json!({"type": "project", "view": {"eye": [0, 3, 0.01], "target": [0, 0, 0]},
                   "target": {"min": [0, 0], "max": [48, 32]}}),
            false,
            |m, f, _| {
                let view = ProjectView::Look {
                    eye: glam::Vec3::new(0., 3., 0.01),
                    target: glam::Vec3::ZERO,
                };
                let target = uv::UvRect::new(Vec2::ZERO, Vec2::new(0.5, 0.5));
                uv::project_from_view(m, f, view.matrix().unwrap(), target, SIZE)
            },
        ),
    ];
    let mut refused_edits = Vec::new();
    for (edit, islands, core) in cases {
        let (mut project, mut images, texture) = painted();
        let (mesh, faces) = source(&project, "Caixa", &top());
        let selection = if islands {
            UvSelection::from_islands(&mesh, &faces)
        } else {
            UvSelection::from_faces(&mesh, &faces)
        };
        let expected = core(&mesh, &faces, &selection);
        let before = pixels(&images, &texture);
        let answer = run(
            &mut project,
            &mut images,
            json!([{"op": "uv_edit", "entity": "Caixa", "select": top(), "islands": islands,
                    "edit": edit.clone(), "carry_paint": false}]),
        );
        match expected {
            Ok(after) => {
                let report = answer.unwrap_or_else(|e| panic!("{edit}: {e}"));
                let e = named(&project, "Caixa");
                if uv::changed_faces(&mesh, &after).is_empty() {
                    // An edit that moves no UV leaves the ready-made shape, as the editor does.
                    assert!(e.mesh.is_none() && e.primitive.is_some(), "{edit}");
                } else {
                    assert_eq!(e.mesh.as_ref().unwrap().data(), after.data(), "{edit}");
                    assert!(e.primitive.is_none(), "{edit}");
                }
                // Without carry_paint the pixels stay, and the batch left the faces it took.
                assert_eq!(pixels(&images, &texture), before, "{edit}");
                assert!(!images.is_dirty(&texture), "{edit}");
                assert_eq!(report["selections"]["0"]["mode"], "face", "{edit}");
            }
            Err(error) => {
                let refused = answer.unwrap_err();
                assert!(
                    refused.contains(error.trim_end_matches('.')),
                    "{edit}: {refused}"
                );
                assert!(named(&project, "Caixa").primitive.is_some(), "{edit}");
                refused_edits.push(edit["type"].clone());
            }
        }
    }
    // Only a move off the image is refused, by the core's own words: one of the two small ones
    // takes the face away from the border it touches.
    assert_eq!(refused_edits, [json!("move"), json!("move")]);
}

#[test]
fn the_paint_goes_with_the_faces_unless_told_not_to() {
    let (mut project, mut images, texture) = painted();
    let (mesh, faces) = source(&project, "Caixa", &top());
    let selection = UvSelection::from_faces(&mesh, &faces);
    let after = uv::rotate_quarter(&mesh, &selection, 1, SIZE).unwrap();
    let before = pixels(&images, &texture);
    let moved = move_pixels(&before, &mesh, &after, &uv::changed_faces(&mesh, &after)).unwrap();
    assert_ne!(moved, before);
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Caixa", "select": top(),
                "edit": {"type": "quarter", "turns": 1}}]),
    )
    .unwrap();
    assert_eq!(pixels(&images, &texture), moved);
    assert!(images.is_dirty(&texture));
    assert!(report.get("notes").is_none(), "{report}");
    // Separar ilhas takes the whole piece, and refuses a select.
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Caixa", "select": top(),
                "edit": {"type": "separate_overlaps"}}]),
    )
    .unwrap_err();
    assert!(refused.contains("tire o select"), "{refused}");
    let core = uv::separate_overlaps(named(&project, "Caixa").mesh.as_ref().unwrap(), SIZE);
    let answer = run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Caixa", "edit": {"type": "separate_overlaps"}}]),
    );
    assert_eq!(answer.is_ok(), core.is_ok(), "{answer:?}");
    // A piece without a texture lays out on 512 pixels, and a 2D scene has no UVs to edit.
    let (outra, faces) = source(&project, "Outra", &top());
    let expected = uv::auto_layout(&outra, &faces, [512, 512], None).unwrap();
    run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Outra", "select": top(), "edit": {"type": "auto"}}]),
    )
    .unwrap();
    assert_eq!(
        named(&project, "Outra").mesh.as_ref().unwrap().data(),
        expected.mesh.data()
    );
    let mut flat = editing::blank_project("Plano", SceneKind::TwoD).unwrap();
    flat.scenes[0]
        .entities
        .push(Entity::new("Quadro", Some(Primitive::Rectangle)));
    let refused = run(
        &mut flat,
        &mut TextureCache::default(),
        json!([{"op": "uv_edit", "entity": "Quadro", "edit": {"type": "snap"}}]),
    )
    .unwrap_err();
    assert!(refused.contains("só nas cenas 3D"), "{refused}");
    // Edges are not faces.
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "uv_edit", "entity": "Caixa", "select": {"mode": "edge", "all": true},
                "edit": {"type": "snap"}}]),
    )
    .unwrap_err();
    assert!(
        refused.contains("mode \\\"face\\\"") || refused.contains("mode \"face\""),
        "{refused}"
    );
}

#[test]
fn the_steps_of_a_paint_are_the_tools_of_pintura() {
    let (mut project, mut images, texture) = painted();
    let (mesh, faces) = source(&project, "Caixa", &top());
    let mut expected = pixels(&images, &texture);
    let red = [198, 82, 63, 255];
    let brush = Brush {
        radius: 2.5,
        shape: BrushShape::Square,
        opacity: 0.75,
        softness: 0.5,
    };
    // A stroke through pixel centres, as the panel paints it.
    let mut coats = StrokeMask::new(&expected);
    for (from, to) in [([3.5, 3.5], [40.5, 10.5]), ([40.5, 10.5], [60.5, 50.5])] {
        expected
            .stroke_part_with(&mut coats, from, to, &brush, red, None)
            .unwrap();
    }
    expected
        .line([5, 60], [90, 60], &Brush::new(1.), [0, 0, 0, 255], None)
        .unwrap();
    expected
        .fill_connected([1, 2], [255, 255, 0, 255], 0, None)
        .unwrap();
    expected
        .fill_color([0, 0], [10, 10, 10, 255], 5, None)
        .unwrap();
    let top_mask = faces_mask(&mesh, &faces, SIZE, true).unwrap();
    expected.fill_mask(&top_mask, [1, 2, 3, 255]).unwrap();
    expected.set_pixel(95, 63, [9, 9, 9, 128]);
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "steps": [
            {"type": "stroke", "points": [[3, 3], [40, 10], [60, 50]],
             "brush": {"radius": 2.5, "shape": "square", "opacity": 0.75, "softness": 0.5},
             "color": "#C6523F"},
            {"type": "line", "from": [5, 60], "to": [90, 60], "brush": {"radius": 1},
             "color": "#000000"},
            {"type": "fill", "at": [1, 2], "color": "#FFFF00"},
            {"type": "fill", "mode": "color", "at": [0, 0], "tolerance": 5, "color": "#0A0A0A"},
            {"type": "fill_faces", "select": top(), "color": "#010203"},
            {"type": "pixels", "at": [[95, 63]], "color": "#09090980"},
        ]}]),
    )
    .unwrap();
    assert_eq!(pixels(&images, &texture), expected);
    assert!(report.get("notes").is_none(), "{report}");
    // The piece stays a ready-made shape: painting changes pixels only.
    assert!(named(&project, "Caixa").primitive.is_some());

    // only_faces holds every step to the pixels those faces show; the eraser erases.
    let erasing = Brush::new(40.);
    let mut lock = piece_mask(&mesh, SIZE).unwrap();
    lock.intersect(&top_mask).unwrap();
    let mut wanted = pixels(&images, &texture);
    let mut coats = StrokeMask::new(&wanted);
    wanted
        .stroke_part_with(
            &mut coats,
            [48.5, 32.5],
            [48.5, 32.5],
            &erasing,
            [0; 4],
            Some(&top_mask),
        )
        .unwrap();
    wanted.fill_mask(&lock, [7, 7, 7, 255]).unwrap();
    run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "only_faces": top(), "steps": [
            {"type": "stroke", "points": [[48, 32]], "brush": {"radius": 40}, "erase": true},
            {"type": "fill_faces", "piece": true, "color": "#070707"},
        ]}]),
    )
    .unwrap();
    assert_eq!(pixels(&images, &texture), wanted);

    // By the texture's name, in UV: no piece, so no faces.
    let mut by_uv = pixels(&images, &texture);
    let mut coats = StrokeMask::new(&by_uv);
    by_uv
        .stroke_part_with(
            &mut coats,
            [48., 32.],
            [48., 32.],
            &Brush::new(3.),
            [255, 255, 255, 255],
            None,
        )
        .unwrap();
    run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "texture": "pele", "steps": [
            {"type": "stroke", "space": "uv", "points": [[0.5, 0.5]], "brush": {"radius": 3},
             "color": "#FFFFFF"},
        ]}]),
    )
    .unwrap();
    assert_eq!(pixels(&images, &texture), by_uv);
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "texture": "Pele", "steps": [
            {"type": "fill_faces", "piece": true, "color": "#FFFFFF"},
        ]}]),
    )
    .unwrap_err();
    assert!(refused.contains("Passo 0 (fill_faces)") && refused.contains("use entity"));
    // Painting what is already there changes nothing, and says so.
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "texture": "Pele", "steps": [
            {"type": "pixels", "at": [[95, 63]], "color": "#09090980"},
        ]}]),
    )
    .unwrap();
    assert_eq!(
        report["notes"]["0"],
        json!(["Nenhum pixel da textura Pele mudou"])
    );
}

#[test]
fn a_paint_reads_the_faces_an_earlier_command_took() {
    let (mut project, mut images, texture) = painted();
    let (mesh, faces) = source(&project, "Caixa", &top());
    let selection = UvSelection::from_faces(&mesh, &faces);
    let after = uv::rotate_quarter(&mesh, &selection, 2, SIZE).unwrap();
    let mut expected = move_pixels(
        &pixels(&images, &texture),
        &mesh,
        &after,
        &uv::changed_faces(&mesh, &after),
    )
    .unwrap();
    expected
        .fill_mask(
            &face_mask(&after, &faces, SIZE).unwrap(),
            [255, 0, 255, 255],
        )
        .unwrap();
    let report = run(
        &mut project,
        &mut images,
        json!([
            {"op": "uv_edit", "entity": "Caixa", "select": top(),
             "edit": {"type": "quarter", "turns": 2}},
            {"op": "paint", "entity": "Caixa", "steps": [
                {"type": "fill_faces", "select": {"from": 0}, "color": "#FF00FF"}]},
        ]),
    )
    .unwrap();
    assert_eq!(report["selections"]["0"]["ids"], json!(faces));
    assert_eq!(pixels(&images, &texture), expected);
}

#[test]
fn a_new_texture_takes_its_name_anywhere_and_its_folder_with_the_projects_folder() {
    for layout in [Layout::Legacy, Layout::Tree] {
        let (mut project, mut images, _) = painted();
        project.layout = layout;
        let create = |extra: Json| {
            let mut edit = json!({"type": "create", "size": [4, 4]});
            edit.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            json!([{"op": "texture", "entity": "Outra", "edit": edit}])
        };
        let report = run(
            &mut project,
            &mut images,
            create(json!({"name": " Outra pele "})),
        )
        .unwrap();
        assert_eq!(
            report["created"]["0"][0]["name"], "Outra pele",
            "{layout:?}"
        );
        let id = report["created"]["0"][0]["id"].as_str().unwrap();
        let path = &project.asset(id).unwrap().path;
        match layout {
            Layout::Legacy => assert_eq!(path, &format!("assets/{id}.png")),
            Layout::Tree => assert_eq!(path, "Outra pele.png"),
        }
        let refused = run(&mut project, &mut images, create(json!({"name": "pele"}))).unwrap_err();
        assert!(
            refused.contains(
                "Já existe uma textura chamada \"Pele\"; escolha outro nome com name \
                              (\"pele 2\" está livre)"
            ),
            "{refused}"
        );
        // A folder needs the project's folder: the old layout has none, and a batch without
        // the folder cannot make one.
        let refused = run(
            &mut project,
            &mut images,
            create(json!({"folder": "Pistola"})),
        )
        .unwrap_err();
        let why = match layout {
            Layout::Legacy => "ainda está no formato antigo, sem pastas",
            Layout::Tree => "precisa da pasta dele",
        };
        assert!(refused.contains(why), "{layout:?}: {refused}");
        // An empty folder is the root.
        run(&mut project, &mut images, create(json!({"folder": " / "}))).unwrap();
        // A name of the longest taken again: the free one is cut before its number, as the
        // file's would be, instead of searching forever for one longer than a name may be.
        let longest = "Ç".repeat(80);
        run(&mut project, &mut images, create(json!({"name": longest}))).unwrap();
        let refused = run(&mut project, &mut images, create(json!({"name": longest}))).unwrap_err();
        assert!(
            refused.contains(&format!("(\"{} 2\" está livre)", "Ç".repeat(78))),
            "{layout:?}: {refused}"
        );
        // Spaces the file's name would join are refused in folders only; the old layout keeps
        // the name apart from the file.
        let spaced = run(
            &mut project,
            &mut images,
            create(json!({"name": "Pele  dupla"})),
        );
        match layout {
            Layout::Legacy => assert!(spaced.is_ok()),
            Layout::Tree => assert!(spaced.unwrap_err().contains("use \"Pele dupla\"")),
        }
    }
    // The default name's whole path is checked: a piece called long enough makes it pass 180
    // bytes, in folders.
    let (mut project, mut images, _) = painted();
    project.layout = Layout::Tree;
    let scene = &mut project.scenes[0];
    let outra = scene
        .entities
        .iter()
        .position(|e| e.name == "Outra")
        .unwrap();
    scene.entities[outra].name = "\u{1F642}".repeat(70);
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "texture", "entity": "\u{1F642}".repeat(70),
                "edit": {"type": "create", "size": [4, 4]}}]),
    )
    .unwrap_err();
    assert!(
        refused.contains("Não dá para criar a textura: o caminho")
            && refused.contains("é longo demais"),
        "{refused}"
    );
    let parsed = command::parse(&json!([{"op": "texture", "entity": "Outra", "edit": {
        "type": "create", "size": [4, 4], "name": "Pele nova", "folder": "Pistola/Texturas"}}]))
    .unwrap();
    assert!(command::needs_files(&Project::new("P"), &parsed));
    assert!(command::needs_tree_layout(&parsed));
    let again = command::parse(&json!([serde_json::to_value(&parsed[0]).unwrap()])).unwrap();
    assert_eq!(again, parsed);
}

#[test]
fn textures_are_made_copied_and_resized_as_the_textura_menu_does() {
    let (mut project, mut images, texture) = painted();
    let report = run(
        &mut project,
        &mut images,
        json!([
            {"op": "texture", "entity": "Outra", "edit": {"type": "create", "size": [32, 16],
             "color": "#102030"}},
            {"op": "paint", "entity": "Outra", "steps": [
                {"type": "pixels", "at": [[0, 0]], "color": "#FFFFFF"}]},
        ]),
    )
    .unwrap();
    let made = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(report["created"]["0"][0]["name"], "Pintura 32×16 · Outra");
    let outra = named(&project, "Outra");
    assert_eq!(outra.material.texture.as_deref(), Some(made.as_str()));
    assert_eq!(outra.material.color, [1.; 4]);
    let image = pixels(&images, &made);
    assert_eq!([image.width, image.height], [32, 16]);
    assert_eq!(image.pixel(0, 0), [255; 4]);
    assert_eq!(image.pixel(1, 0), [16, 32, 48, 255]);

    // Shared, then a copy of its own for one of them.
    let outra = named(&project, "Outra").id.clone();
    project.scenes[0]
        .entity_mut(&outra)
        .unwrap()
        .material
        .texture = Some(texture.clone());
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "steps": [
            {"type": "pixels", "at": [[5, 5]], "color": "#FFFFFF"}]}]),
    )
    .unwrap();
    assert!(
        report["notes"]["0"][0]
            .as_str()
            .unwrap()
            .contains("usada por 2 peças"),
        "{report}"
    );
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "texture", "entity": "Outra", "edit": {"type": "copy"}}]),
    )
    .unwrap();
    let copy = report["created"]["0"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(report["created"]["0"][0]["name"], "Pele (cópia)");
    assert_eq!(pixels(&images, &copy), pixels(&images, &texture));
    assert_eq!(
        named(&project, "Outra").material.texture.as_deref(),
        Some(copy.as_str())
    );

    // Stretched: the core's scaled image, the UVs as they were.
    let original = pixels(&images, &texture);
    let uvs = named(&project, "Caixa").clone();
    run(
        &mut project,
        &mut images,
        json!([{"op": "texture", "entity": "Caixa",
                "edit": {"type": "resize", "size": [192, 128]}}]),
    )
    .unwrap();
    assert_eq!(
        pixels(&images, &texture),
        original.scaled([192, 128]).unwrap()
    );
    assert_eq!(named(&project, "Caixa"), &uvs);

    // A new area: the core's canvas, and the pieces that show it keep their pixels.
    let mut expected = project.clone();
    let stretched = pixels(&images, &texture);
    let change = resize::change_texture_canvas(
        &mut expected,
        &texture,
        &stretched,
        [256, 256],
        Anchor::Center,
        false,
    )
    .unwrap();
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "texture", "entity": "Caixa",
                "edit": {"type": "resize", "size": [256, 256], "mode": "canvas",
                         "anchor": "center"}}]),
    )
    .unwrap();
    assert_eq!(pixels(&images, &texture), change.image);
    assert_eq!(project, expected);
    assert!(
        report["notes"]["0"]
            .as_array()
            .unwrap()
            .iter()
            .any(|note| note.as_str().unwrap().contains("virou malha editável")),
        "{report}"
    );
    // Cutting what a face shows asks for allow_loss, as the dialog asks for a yes.
    let core = resize::change_texture_canvas(
        &mut project.clone(),
        &texture,
        &change.image,
        [16, 16],
        Anchor::TopLeft,
        false,
    )
    .unwrap_err();
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "texture", "entity": "Caixa",
                "edit": {"type": "resize", "size": [16, 16], "mode": "canvas"}}]),
    )
    .unwrap_err();
    assert!(refused.contains(core.trim_end_matches('.')), "{refused}");
    run(
        &mut project,
        &mut images,
        json!([{"op": "texture", "entity": "Caixa",
                "edit": {"type": "resize", "size": [16, 16], "mode": "canvas",
                         "allow_loss": true}}]),
    )
    .unwrap();
    assert_eq!(pixels(&images, &texture).width, 16);
}

#[test]
fn a_batch_that_fails_leaves_the_uvs_and_the_pixels_as_they_were() {
    let (mut project, mut images, texture) = painted();
    let (before, images_before) = (project.clone(), images.clone());
    let refused = run(
        &mut project,
        &mut images,
        json!([
            {"op": "uv_edit", "entity": "Caixa", "select": top(),
             "edit": {"type": "quarter", "turns": 1}},
            {"op": "texture", "entity": "Outra", "edit": {"type": "create", "size": [8, 8]}},
            {"op": "paint", "entity": "Caixa", "steps": [
                {"type": "pixels", "at": [[0, 0]], "color": "#FFFFFF"},
                {"type": "pixels", "at": [[0, 0]], "color": "vermelho"}]},
        ]),
    )
    .unwrap_err();
    assert!(
        refused.starts_with("Comando 2 (paint, o 3º do lote): Passo 1 (pixels): \"vermelho\""),
        "{refused}"
    );
    assert_eq!(project, before);
    assert!(images == images_before);
    assert!(!images.is_dirty(&texture));
    assert_eq!(images.len(), images_before.len());
}

#[test]
fn one_undo_step_takes_the_uvs_and_the_pixels_back() {
    let (mut project, mut images, texture) = painted();
    let scene = project.scenes[0].id.clone();
    let (before, pixels_before) = (project.clone(), pixels(&images, &texture));
    let commands = command::parse(&json!([
        {"op": "uv_edit", "entity": "Caixa", "select": top(),
         "edit": {"type": "quarter", "turns": 1}},
        {"op": "paint", "entity": "Caixa", "steps": [
            {"type": "fill_faces", "select": {"from": 0}, "color": "#FFFFFF"}]},
        {"op": "texture", "entity": "Outra", "edit": {"type": "create", "size": [8, 8]}},
    ]))
    .unwrap();
    let mut history = CommandHistory::new();
    history.begin("Agente: 3 comandos", &project, &images);
    let applied = command::apply_with_images(
        &mut project,
        &mut images,
        &scene,
        &commands,
        &ScriptSources::default(),
    )
    .unwrap();
    let made = applied[2].created[0].clone();
    assert!(history.commit(&project, &mut images).unwrap());
    assert_eq!(history.undo_len(), 1);
    assert!(history.last_texture_changes().contains(&texture));
    let (after, pixels_after) = (project.clone(), pixels(&images, &texture));
    assert_ne!(pixels_after, pixels_before);
    history.undo(&mut project, &mut images).unwrap();
    assert_eq!(project, before);
    assert_eq!(pixels(&images, &texture), pixels_before);
    assert!(images.get(&made).is_none());
    history.redo(&mut project, &mut images).unwrap();
    assert_eq!(project, after);
    assert_eq!(pixels(&images, &texture), pixels_after);
    assert!(images.get(&made).is_some());
}

#[test]
fn the_limits_are_told_by_name() {
    let (mut project, mut images, _) = painted();
    let pixel = json!({"type": "pixels", "at": [[0, 0]], "color": "#FFFFFF"});
    let many: Vec<Json> = (0..65).map(|_| pixel.clone()).collect();
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "steps": many}]),
    )
    .unwrap_err();
    assert!(refused.contains("até 64 passos"), "{refused}");
    let points: Vec<Json> = (0..4097).map(|n| json!([n % 96, 0])).collect();
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "steps": [
            {"type": "stroke", "points": points, "brush": {"radius": 1}, "color": "#FFFFFF"}]}]),
    )
    .unwrap_err();
    assert!(refused.contains("até 4096 pontos"), "{refused}");
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "texture", "entity": "Caixa",
                "edit": {"type": "create", "size": [5000, 8]}}]),
    )
    .unwrap_err();
    assert!(
        refused.ends_with(
            ": Uma textura nova tem de 1 a 4096 pixels de largura e de altura; recebeu 5000×8. \
             Nada foi alterado."
        ),
        "{refused}"
    );
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Outra", "steps": [pixel.clone()]}]),
    )
    .unwrap_err();
    assert!(
        refused.contains("Outra não tem textura para pintar"),
        "{refused}"
    );
    // Without the project's images a pixel command names the texture it cannot read.
    let refused = run(
        &mut project,
        &mut TextureCache::default(),
        json!([{"op": "paint", "entity": "Caixa", "steps": [pixel]}]),
    )
    .unwrap_err();
    assert!(
        refused.contains("Os pixels da textura Pele não estão disponíveis"),
        "{refused}"
    );
}

#[test]
fn live_layouts_wait_for_files_on_a_large_texture() {
    let (mut project, mut images, texture) = painted();
    let scene = project.scenes[0].id.clone();
    *images.get_mut(&texture).unwrap() = PaintImage::new(LIVE_MAX_SIDE * 2, 4, BASE).unwrap();
    let commands =
        command::parse(&json!([{"op": "uv_edit", "entity": "Caixa", "edit": {"type": "auto"}}]))
            .unwrap();
    let refused = command::apply_and_report_live(
        &mut project,
        &mut images,
        &scene,
        &commands,
        &ScriptSources::default(),
    )
    .unwrap_err()
    .to_string();
    assert!(
        refused.contains("até 2048 pixels de lado") && refused.contains("4096×4"),
        "{refused}"
    );
    // A move is quick on any texture, and on files the layout runs.
    let moved = command::parse(&json!([{"op": "uv_edit", "entity": "Caixa",
        "select": top(), "edit": {"type": "snap"}}]))
    .unwrap();
    command::apply_and_report_live(
        &mut project,
        &mut images,
        &scene,
        &moved,
        &ScriptSources::default(),
    )
    .unwrap();
}

#[test]
fn a_test_setup_does_not_paint() {
    use oxy_core::headless::{self, SimulationRequest};
    let (project, _, _) = painted();
    for setup in [
        json!([{"op": "paint", "entity": "Caixa", "steps": [
            {"type": "pixels", "at": [[0, 0]], "color": "#FFFFFF"}]}]),
        json!([{"op": "set_visible", "entity": "Outra", "visible": false},
               {"op": "uv_edit", "entity": "Caixa", "edit": {"type": "snap"}}]),
    ] {
        let request: SimulationRequest =
            serde_json::from_value(json!({"seconds": 0.1, "setup": setup})).unwrap();
        let refused = headless::simulate(&project, &request).unwrap_err();
        assert!(
            refused.contains("setup não pinta; use oxy_apply"),
            "{refused}"
        );
    }
    // A UV edit that leaves the paint, on a piece without a texture, is a setup like another.
    let request: SimulationRequest = serde_json::from_value(json!({"seconds": 0.1, "setup": [
        {"op": "uv_edit", "entity": "Outra", "edit": {"type": "snap"}, "carry_paint": false}]}))
    .unwrap();
    headless::simulate(&project, &request).unwrap();
}

#[test]
fn a_test_setup_lays_uvs_out_by_the_texture_it_is_given() {
    use oxy_core::headless::{self, SimulationRequest};
    let (project, images, texture) = painted();
    let request: SimulationRequest = serde_json::from_value(json!({"seconds": 0.1, "setup": [
        {"op": "uv_edit", "entity": "Caixa", "select": top(),
         "edit": {"type": "quarter", "turns": 1}, "carry_paint": false}]}))
    .unwrap();
    // Without the project's images, the setup names the texture it cannot measure by.
    let refused = headless::simulate(&project, &request).unwrap_err();
    assert!(
        refused.starts_with("Preparação (setup)")
            && refused.contains("Os pixels da textura Pele não estão disponíveis"),
        "{refused}"
    );
    // With them it lays the faces out in the texture's pixels, on the cache it is given.
    let mut run_images = images.clone();
    let (report, runtime) =
        headless::run_with_images(&project, Default::default(), &mut run_images, &request).unwrap();
    assert_eq!(report.setup.len(), 1);
    let (mesh, faces) = source(&project, "Caixa", &top());
    let expected =
        uv::rotate_quarter(&mesh, &UvSelection::from_faces(&mesh, &faces), 1, SIZE).unwrap();
    let caixa = runtime
        .scene()
        .entities
        .iter()
        .find(|e| e.name == "Caixa")
        .unwrap();
    assert_eq!(caixa.mesh.as_ref().unwrap().data(), expected.data());
    assert!(named(&project, "Caixa").mesh.is_none());
    assert!(!images.is_dirty(&texture));
}

#[test]
fn a_uv_edit_that_moves_nothing_leaves_the_shape_as_it_was() {
    let (mut project, mut images, texture) = painted();
    for name in ["Caixa", "Outra"] {
        let report = run(
            &mut project,
            &mut images,
            json!([{"op": "uv_edit", "entity": name, "edit": {"type": "move", "by": [0, 0]}}]),
        )
        .unwrap();
        assert_eq!(
            report["notes"]["0"],
            json!(["Nenhuma UV mudou"]),
            "{report}"
        );
        let e = named(&project, name);
        assert_eq!(e.primitive, Some(Primitive::Cube), "{name}");
        assert!(e.mesh.is_none(), "{name}");
    }
    assert!(!images.is_dirty(&texture));
}

#[test]
fn a_uv_edit_without_select_leaves_every_face_for_from() {
    let (mut project, mut images, texture) = painted();
    let mesh = studio_mesh::source(named(&project, "Caixa")).unwrap();
    let every: Vec<ComponentId> = mesh.data().faces.iter().map(|face| face.id).collect();
    let report = run(
        &mut project,
        &mut images,
        json!([
            {"op": "uv_edit", "entity": "Caixa", "edit": {"type": "auto"}},
            {"op": "paint", "entity": "Caixa", "steps": [
                {"type": "fill_faces", "select": {"from": 0}, "color": "#FF00FF"}]},
        ]),
    )
    .unwrap();
    assert_eq!(report["selections"]["0"]["ids"], json!(every), "{report}");
    let after = named(&project, "Caixa").mesh.clone().unwrap();
    let shown = piece_mask(&after, SIZE).unwrap();
    let image = pixels(&images, &texture);
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            if shown.contains(x, y) {
                assert_eq!(image.pixel(x, y), [255, 0, 255, 255], "{x}, {y}");
            }
        }
    }
}

#[test]
fn live_paints_of_a_batch_walk_a_bounded_number_of_pixels() {
    use oxy_core::{
        painting,
        studio::paint::{LIVE_MAX_WORK, PaintStep, work},
    };
    // The estimate: each stamp walks the box around the brush, a stamp every 0.3 radius.
    let step: PaintStep = serde_json::from_value(json!({"type": "stroke",
        "points": [[0, 0], [10, 0]], "brush": {"radius": 2}, "color": "#FFFFFF"}))
    .unwrap();
    assert_eq!(painting::stroke_stamps([0.5, 0.5], [10.5, 0.5], 2.), 18);
    assert_eq!(painting::stamp_pixels(2., [64, 64]), 36);
    assert_eq!(work(&[step], [64, 64], None), 18 * 36);
    assert_eq!(painting::stamp_pixels(2048., [64, 32]), 64 * 32);
    // Strokes far outside the image walk nothing, but their estimate counts every stamp: two
    // paints that fit alone pass the budget together in the editor, and run on files.
    let (mut project, mut images, texture) = painted();
    let scene = project.scenes[0].id.clone();
    *images.get_mut(&texture).unwrap() = PaintImage::new(2048, 2048, BASE).unwrap();
    let away: Vec<Json> = (0..36).map(|n| json!([-100_000 - n, -100_000])).collect();
    let paint = json!({"op": "paint", "entity": "Caixa", "steps": [
        {"type": "stroke", "points": away, "brush": {"radius": 1024}, "color": "#FFFFFF"}]});
    let one: PaintStep = serde_json::from_value(paint["steps"][0].clone()).unwrap();
    let each = work(&[one], [2048, 2048], None);
    assert!(each < LIVE_MAX_WORK && 2 * each > LIVE_MAX_WORK, "{each}");
    let alone = command::parse(&json!([paint.clone()])).unwrap();
    command::apply_and_report_live(
        &mut project,
        &mut images,
        &scene,
        &alone,
        &ScriptSources::default(),
    )
    .unwrap();
    let both = command::parse(&json!([paint.clone(), paint])).unwrap();
    let before = project.clone();
    let refused = command::apply_and_report_live(
        &mut project,
        &mut images,
        &scene,
        &both,
        &ScriptSources::default(),
    )
    .unwrap_err()
    .to_string();
    assert!(
        refused.contains("até 500 milhões de pixels")
            && refused.contains("pincel menor")
            && refused.contains("Comando 1"),
        "{refused}"
    );
    assert_eq!(project, before);
    command::apply_and_report_with_scripts(
        &mut project,
        &mut images,
        &scene,
        &both,
        &ScriptSources::default(),
    )
    .unwrap();
}
