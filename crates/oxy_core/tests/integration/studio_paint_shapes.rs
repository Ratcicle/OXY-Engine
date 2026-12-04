//! The paint steps of the new Pintura tools as agents give them to oxy_apply: rect, ellipse,
//! gradient, copy, a stroke's source and the command's within box each leave the pixels the
//! core call leaves, a refusal names the step and the field, one undo step takes the pixels
//! back, and the live work limit counts their areas.
use oxy_core::{
    command,
    document::*,
    edit_history::CommandHistory,
    editing,
    geometry::{ComponentId, EditableMesh},
    painting::{
        Brush, Flip, Gradient, PaintImage, PasteMode, PixelBox, PixelPiece, Shape, ShapeKind,
        StrokeSource, mask::piece_mask,
    },
    script::ScriptSources,
    studio::{
        mesh as studio_mesh,
        paint::{LIVE_MAX_WORK, PaintStep, faces_mask, work},
        select::{Context, Spec},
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

/// A 3D project with a cube Caixa painted on Pele (96×64: each face its own colour, every
/// pixel a little different, so copies and turns show), and Molde, an 8×8 texture no piece
/// shows; the images as the editor keeps them.
fn painted() -> (Project, TextureCache, Id, Id) {
    let mut project = editing::blank_project("Estúdio", SceneKind::ThreeD).unwrap();
    let texture = new_id();
    let mold = new_id();
    for (id, name) in [(&texture, "Pele"), (&mold, "Molde")] {
        project.assets.push(Asset {
            id: id.clone(),
            name: name.into(),
            path: format!("{name}.png"),
            kind: AssetKind::Texture,
            model: None,
        });
    }
    let mut caixa = Entity::new("Caixa", Some(Primitive::Cube));
    caixa.material.texture = Some(texture.clone());
    project.scenes[0].entities.push(caixa);
    let mut images = TextureCache::default();
    images.configure(std::path::Path::new("."), &project);
    let mut image = PaintImage::new(SIZE[0], SIZE[1], BASE).unwrap();
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            image.set_pixel(x, y, [x as u8 * 2, y as u8 * 3, 120, 255]);
        }
    }
    let mesh = studio_mesh::source(named(&project, "Caixa")).unwrap();
    for (n, face) in mesh.data().faces.iter().enumerate() {
        image
            .fill_faces(&mesh, &[face.id], [20 * n as u8, 200, 30, 255])
            .unwrap();
    }
    images.insert(texture.clone(), image);
    let mut molde = PaintImage::new(8, 8, [0; 4]).unwrap();
    for y in 0..8 {
        for x in 0..8 {
            molde.set_pixel(x, y, [255 - x as u8 * 30, y as u8 * 30, 7, 200]);
        }
    }
    images.insert(mold.clone(), molde);
    images.mark_saved();
    (project, images, texture, mold)
}

fn pixels(images: &TextureCache, id: &str) -> PaintImage {
    images.get(id).unwrap().clone()
}

fn mesh_and_faces(project: &Project) -> (EditableMesh, Vec<ComponentId>) {
    let mesh = studio_mesh::source(named(project, "Caixa")).unwrap();
    let faces = mesh.data().faces.iter().map(|face| face.id).collect();
    (mesh, faces)
}

fn top() -> Json {
    json!({"mode": "face", "where": {"normal": [0, 1, 0]}})
}

#[test]
fn shapes_gradients_copies_and_clones_are_the_core_calls() {
    let (mut project, mut images, texture, _) = painted();
    let (mesh, faces) = mesh_and_faces(&project);
    let nearest = named(&project, "Caixa").material.nearest;
    let (f, f2) = (faces[0], faces[1]);
    let mut expected = pixels(&images, &texture);
    let rect = |area: PixelBox, outline| Shape {
        kind: ShapeKind::Rect,
        area,
        outline,
    };
    expected
        .shape(
            &rect(PixelBox::new([5, 2], [20, 10]), None),
            [198, 82, 63, 255],
            1.,
            None,
        )
        .unwrap();
    let ellipse = Shape {
        kind: ShapeKind::Ellipse,
        area: PixelBox::new([30, 30], [50, 45]),
        outline: Some(2),
    };
    expected.shape(&ellipse, [0, 0, 0, 128], 0.5, None).unwrap();
    let face_box = PixelBox::of_face(&mesh, f, SIZE).unwrap();
    expected
        .shape(&rect(face_box, Some(1)), [0; 4], 1., None)
        .unwrap();
    let sky = Gradient {
        from: [0, 50],
        to: [95, 50],
        colors: [[255, 0, 0, 255], [0, 0, 255, 0]],
        opacity: 0.8,
        bands: Some(4),
    };
    expected.gradient(&sky, None).unwrap();
    let area = faces_mask(&mesh, &[f2], SIZE, nearest).unwrap();
    let [left, top, right, _] = area.bounds().unwrap();
    let across = Gradient {
        from: [left.into(), top.into()],
        to: [right.into(), top.into()],
        colors: [[255, 255, 255, 255], [0, 0, 0, 255]],
        opacity: 1.,
        bands: None,
    };
    expected.gradient(&across, Some(&area)).unwrap();
    let mut piece = PixelPiece::take(&expected, PixelBox::new([0, 0], [9, 4]), None).unwrap();
    piece.flip(Flip::Horizontal);
    piece.turn(1);
    piece.clear_origin(&mut expected, None).unwrap();
    piece
        .paste(&mut expected, [60, 40], PasteMode::Replace, None)
        .unwrap();
    let piece = PixelPiece::take(&expected, face_box, None).unwrap();
    piece
        .paste(&mut expected, [0, 0], PasteMode::Over, None)
        .unwrap();
    let clone = StrokeSource {
        offset: [2, 0],
        image: None,
    };
    expected
        .stroke_from([70.5, 5.5], [90.5, 5.5], &Brush::new(2.), clone, None)
        .unwrap();
    let report = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "steps": [
            {"type": "rect", "from": [20, 10], "to": [5, 2], "color": "#C6523F"},
            {"type": "ellipse", "from": [30, 30], "to": [50, 45], "outline": 2,
             "color": "#00000080", "opacity": 0.5},
            {"type": "rect", "face": f, "outline": 1, "erase": true},
            {"type": "gradient", "from": [0, 50], "to": [95, 50],
             "colors": ["#FF0000", "#0000FF00"], "opacity": 0.8, "bands": 4},
            {"type": "gradient", "face": f2, "direction": "right",
             "colors": ["#FFFFFF", "#000000"]},
            {"type": "copy", "from": {"min": [0, 0], "max": [9, 4]}, "to": [60, 40],
             "flip": "h", "turns": 1, "cut": true},
            {"type": "copy", "from": {"face": f}, "to": [0, 0], "mode": "over"},
            {"type": "stroke", "points": [[70, 5], [90, 5]], "brush": {"radius": 2},
             "source": {"at": [72, 5]}},
        ]}]),
    )
    .unwrap();
    assert!(report.get("notes").is_none(), "{report}");
    assert_eq!(pixels(&images, &texture), expected);
    // The piece stays a ready-made shape: painting changes pixels only.
    assert!(named(&project, "Caixa").primitive.is_some());
}

#[test]
fn a_gradient_without_ends_runs_across_what_it_paints() {
    let (mut project, mut images, texture, _) = painted();
    let (mesh, _) = mesh_and_faces(&project);
    // The whole piece, from the top of its box down; and the whole image, upward.
    let mut expected = pixels(&images, &texture);
    let whole = piece_mask(&mesh, SIZE).unwrap();
    let [left, top, _, bottom] = whole.bounds().unwrap();
    let down = Gradient {
        from: [left.into(), top.into()],
        to: [left.into(), bottom.into()],
        colors: [[255, 255, 0, 255], [255, 255, 0, 0]],
        opacity: 1.,
        bands: None,
    };
    expected.gradient(&down, Some(&whole)).unwrap();
    let up = Gradient {
        from: [0, 63],
        to: [0, 0],
        colors: [[0, 0, 0, 40], [0, 0, 0, 0]],
        opacity: 1.,
        bands: Some(3),
    };
    expected.gradient(&up, None).unwrap();
    run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "steps": [
            {"type": "gradient", "piece": true, "colors": ["#FFFF00", "#FFFF0000"]},
            {"type": "gradient", "direction": "up", "colors": ["#00000028", "#00000000"],
             "bands": 3},
        ]}]),
    )
    .unwrap();
    assert_eq!(pixels(&images, &texture), expected);
    // A gradient whose area is one pixel thick across its direction has nowhere to go.
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "texture": "Pele", "within": {"min": [0, 5], "max": [95, 5]},
                "steps": [{"type": "pixels", "at": [[0, 0]], "color": "#FFFFFF"},
                          {"type": "gradient", "colors": ["#000000", "#FFFFFF"]}]}]),
    )
    .unwrap_err();
    assert!(
        refused.contains(
            "Passo 1 (gradient): a área que o gradiente pinta tem 96×1 pixels: não há para \
             onde ir em direction \"down\""
        ),
        "{refused}"
    );
}

#[test]
fn a_gradient_by_select_paints_only_the_faces_it_names() {
    let (mut project, mut images, texture, _) = painted();
    let (mesh, _) = mesh_and_faces(&project);
    let nearest = named(&project, "Caixa").material.nearest;
    let top_ids = {
        let e = named(&project, "Caixa");
        let world = project.scenes[0].world_matrix(&e.id).unwrap();
        Spec::parse(&top())
            .unwrap()
            .resolve(&mesh, &Context::new(&e.name, world))
            .unwrap()
            .ids
    };
    // The top faces' pixels, from the top of their box down (the default direction).
    let area = faces_mask(&mesh, &top_ids, SIZE, nearest).unwrap();
    let [left, top_row, _, bottom] = area.bounds().unwrap();
    let before = pixels(&images, &texture);
    let mut expected = before.clone();
    let down = Gradient {
        from: [left.into(), top_row.into()],
        to: [left.into(), bottom.into()],
        colors: [[255, 128, 0, 255], [0, 0, 0, 255]],
        opacity: 1.,
        bands: None,
    };
    expected.gradient(&down, Some(&area)).unwrap();
    run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "steps": [
            {"type": "gradient", "select": top(), "colors": ["#FF8000", "#000000"]}]}]),
    )
    .unwrap();
    let after = pixels(&images, &texture);
    assert_eq!(after, expected);
    // The other faces of the piece kept their colour.
    let whole = piece_mask(&mesh, SIZE).unwrap();
    let mut others = 0;
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            if !area.contains(x, y) {
                assert_eq!(after.pixel(x, y), before.pixel(x, y), "{x}, {y}");
                others += usize::from(whole.contains(x, y));
            }
        }
    }
    assert!(others > 0 && after != before);
}

#[test]
fn a_paint_keeps_its_textures_in_a_cache_past_its_budget() {
    // Clean textures read from files into a cache of one byte: reading each source evicts what
    // was read before it, and the paint still reads both sources and writes the painted one.
    let root = std::env::temp_dir().join(format!("oxy-paint-cache-{}", new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut project = editing::blank_project("Estúdio", SceneKind::ThreeD).unwrap();
    let mut ids = Vec::new();
    for (name, size, color) in [
        ("Alvo", 16, [10, 10, 10, 255]),
        ("Pedra", 8, [200, 0, 0, 255]),
        ("Musgo", 8, [0, 200, 0, 255]),
    ] {
        let id = new_id();
        let path = format!("{name}.png");
        PaintImage::new(size, size, color)
            .unwrap()
            .save(&root.join(&path))
            .unwrap();
        project.assets.push(Asset {
            id: id.clone(),
            name: name.into(),
            path,
            kind: AssetKind::Texture,
            model: None,
        });
        ids.push(id);
    }
    let mut images = TextureCache::new(1);
    images.configure(&root, &project);
    run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "texture": "Alvo", "steps": [
            {"type": "copy", "source": "Pedra", "from": {"min": [0, 0], "max": [3, 3]},
             "to": [0, 0]},
            {"type": "stroke", "points": [[10, 10]], "brush": {"radius": 1},
             "source": {"at": [2, 2], "texture": "Musgo"}},
        ]}]),
    )
    .unwrap();
    let alvo = images.get(&ids[0]).unwrap();
    assert_eq!(alvo.pixel(1, 1), [200, 0, 0, 255]);
    assert_eq!(alvo.pixel(10, 10), [0, 200, 0, 255]);
    assert_eq!(alvo.pixel(15, 15), [10, 10, 10, 255]);
    assert!(images.is_dirty(&ids[0]));
    assert!(!images.is_dirty(&ids[1]) && !images.is_dirty(&ids[2]));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn within_holds_every_step_alone_and_crossed_with_only_faces() {
    let (mut project, mut images, texture, _) = painted();
    let (mesh, faces) = mesh_and_faces(&project);
    // By the texture: the box, its corners in any order, holds a gradient, a rect over the
    // whole image and a cut's hole.
    let clip = PixelBox::new([10, 5], [90, 60]).mask(SIZE).unwrap();
    let mut expected = pixels(&images, &texture);
    let gradient = Gradient {
        from: [10, 5],
        to: [10, 60],
        colors: [[255, 0, 0, 255], [0, 255, 0, 255]],
        opacity: 1.,
        bands: None,
    };
    expected.gradient(&gradient, Some(&clip)).unwrap();
    let all = Shape {
        kind: ShapeKind::Rect,
        area: PixelBox::image(SIZE),
        outline: Some(3),
    };
    expected
        .shape(&all, [9, 9, 9, 255], 1., Some(&clip))
        .unwrap();
    let piece = PixelPiece::take(&expected, PixelBox::new([0, 0], [15, 15]), None).unwrap();
    piece.clear_origin(&mut expected, Some(&clip)).unwrap();
    piece
        .paste(&mut expected, [80, 48], PasteMode::Replace, Some(&clip))
        .unwrap();
    run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "texture": "Pele", "within": {"min": [90, 60], "max": [10, 5]},
                "steps": [
            {"type": "gradient", "colors": ["#FF0000", "#00FF00"]},
            {"type": "rect", "from": [0, 0], "to": [95, 63], "outline": 3, "color": "#090909"},
            {"type": "copy", "from": {"min": [0, 0], "max": [15, 15]}, "to": [80, 48],
             "cut": true},
        ]}]),
    )
    .unwrap();
    assert_eq!(pixels(&images, &texture), expected);
    // Pixels outside the box kept their colour: the hole is only inside it.
    assert_ne!(pixels(&images, &texture).pixel(0, 0), [0; 4]);
    assert_eq!(pixels(&images, &texture).pixel(12, 6), [0; 4]);

    // By the piece: within and only_faces cross, so only the top face's pixels in the box
    // change.
    let top_ids = {
        let e = named(&project, "Caixa");
        let world = project.scenes[0].world_matrix(&e.id).unwrap();
        Spec::parse(&top())
            .unwrap()
            .resolve(&mesh, &Context::new(&e.name, world))
            .unwrap()
            .ids
    };
    let shown = faces_mask(&mesh, &top_ids, SIZE, true).unwrap();
    let [left, top_row, right, bottom] = shown.bounds().unwrap();
    let half = PixelBox::new([left, top_row], [(left + right) / 2, bottom]);
    let mut crossed = half.mask(SIZE).unwrap();
    crossed.intersect(&shown).unwrap();
    let mut wanted = pixels(&images, &texture);
    let mut fill = piece_mask(&mesh, SIZE).unwrap();
    fill.intersect(&crossed).unwrap();
    wanted.fill_mask(&fill, [1, 2, 3, 255]).unwrap();
    run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "only_faces": top(),
                "within": {"min": half.min(), "max": half.max()}, "steps": [
            {"type": "fill_faces", "piece": true, "color": "#010203"}]}]),
    )
    .unwrap();
    assert_eq!(pixels(&images, &texture), wanted);
    assert!(crossed.count() < shown.count() && crossed.count() > 0);

    // within by a face's box, with the piece.
    let face_box = PixelBox::of_face(&mesh, faces[2], SIZE).unwrap();
    let mut boxed = pixels(&images, &texture);
    let rect = Shape {
        kind: ShapeKind::Rect,
        area: PixelBox::image(SIZE),
        outline: None,
    };
    boxed
        .shape(
            &rect,
            [200, 0, 200, 255],
            1.,
            Some(&face_box.mask(SIZE).unwrap()),
        )
        .unwrap();
    run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "within": {"face": faces[2]}, "steps": [
            {"type": "rect", "from": [0, 0], "to": [95, 63], "color": "#C800C8"}]}]),
    )
    .unwrap();
    assert_eq!(pixels(&images, &texture), boxed);
}

#[test]
fn copies_and_clones_read_another_texture_as_it_is() {
    let (mut project, mut images, texture, mold) = painted();
    let molde = pixels(&images, &mold);
    let mut expected = pixels(&images, &texture);
    let mut piece = PixelPiece::take(&molde, PixelBox::new([0, 0], [3, 5]), None).unwrap();
    piece.turn(2);
    piece
        .paste(&mut expected, [40, 20], PasteMode::Over, None)
        .unwrap();
    let clone = StrokeSource {
        offset: [-10, -36],
        image: Some(&molde),
    };
    expected
        .stroke_from([10.5, 40.5], [16.5, 43.5], &Brush::new(1.5), clone, None)
        .unwrap();
    // Naming the painted texture itself is the same as naming none: a cut is fine there.
    let mut own = PixelPiece::take(&expected, PixelBox::new([60, 0], [63, 3]), None).unwrap();
    own.flip(Flip::Vertical);
    own.clear_origin(&mut expected, None).unwrap();
    own.paste(&mut expected, [70, 10], PasteMode::Replace, None)
        .unwrap();
    run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "steps": [
            {"type": "copy", "source": "molde", "from": {"min": [3, 5], "max": [0, 0]},
             "to": [40, 20], "turns": 2, "mode": "over"},
            {"type": "stroke", "points": [[10, 40], [16, 43]], "brush": {"radius": 1.5},
             "source": {"at": [0, 4], "texture": "Molde.png"}},
            {"type": "copy", "source": "Pele", "from": {"min": [60, 0], "max": [63, 3]},
             "to": [70, 10], "flip": "v", "cut": true},
        ]}]),
    )
    .unwrap();
    assert_eq!(pixels(&images, &texture), expected);
    // The source is read, never written.
    assert_eq!(pixels(&images, &mold), molde);
    assert!(!images.is_dirty(&mold));
    // A cut of another texture would change it: refused.
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "steps": [
            {"type": "copy", "source": "Molde", "from": {"min": [0, 0], "max": [1, 1]},
             "to": [0, 0], "cut": true}]}]),
    )
    .unwrap_err();
    assert!(
        refused.contains("Passo 0 (copy): cut deixaria transparente a textura de origem"),
        "{refused}"
    );
    // A box of the source is measured on the source.
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "steps": [
            {"type": "copy", "source": "Molde", "from": {"min": [0, 0], "max": [8, 1]},
             "to": [0, 0]}]}]),
    )
    .unwrap_err();
    assert!(
        refused.contains(
            "Passo 0 (copy): from.max [8, 1] fica fora da textura de origem (8×8): os pixels \
             vão de [0, 0] a [7, 7]"
        ),
        "{refused}"
    );
    // So is the pixel a clone of the source copies first, though it is on the painted texture.
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "steps": [
            {"type": "stroke", "points": [[1, 1]], "brush": {"radius": 1},
             "source": {"at": [8, 0], "texture": "Molde"}}]}]),
    )
    .unwrap_err();
    assert!(
        refused.contains(
            "Passo 0 (stroke): source.at [8, 0] fica fora da textura de origem (8×8): os pixels \
             vão de [0, 0] a [7, 7]"
        ),
        "{refused}"
    );
    // A piece of a source larger than the painted texture is refused for its size before it is
    // taken.
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "texture": "Molde", "steps": [
            {"type": "copy", "source": "Pele", "from": {"min": [0, 0], "max": [95, 3]},
             "to": [0, 0], "flip": "h", "turns": 3}]}]),
    )
    .unwrap_err();
    assert!(
        refused.contains(
            "Passo 0 (copy): o pedaço de 4×96 pixels com o canto de cima à esquerda em to [0, 0] \
             passa da borda da textura (8×8); ele não cabe nela"
        ),
        "{refused}"
    );
    let refused = run(
        &mut project,
        &mut images,
        json!([{"op": "paint", "entity": "Caixa", "steps": [
            {"type": "pixels", "at": [[0, 0]], "color": "#FFFFFF"},
            {"type": "stroke", "points": [[1, 1]], "brush": {"radius": 1},
             "source": {"at": [0, 0], "texture": "Nada"}}]}]),
    )
    .unwrap_err();
    assert!(
        refused.contains(
            "Passo 1 (stroke): A textura \"Nada\" não existe no projeto; source.texture aceita"
        ),
        "{refused}"
    );
}

#[test]
fn the_new_steps_are_refused_by_step_and_field() {
    let (mut project, mut images, texture, _) = painted();
    let before = pixels(&images, &texture);
    let refusals = [
        (
            json!({"type": "rect", "from": [0, 0], "to": [96, 3], "color": "#000000"}),
            "Passo 1 (rect): to [96, 3] fica fora da textura (96×64): os pixels vão de [0, 0] \
             a [95, 63]",
        ),
        (
            json!({"type": "rect", "from": [0, 0], "color": "#000000"}),
            "Passo 1 (rect): faltam os cantos da caixa: from e to",
        ),
        (
            json!({"type": "ellipse", "from": [0, 0], "to": [1, 1], "face": 1,
                   "color": "#000000"}),
            "Passo 1 (ellipse): dê from e to ou face, não os dois",
        ),
        (
            json!({"type": "rect", "from": [0, 0], "to": [4, 4], "outline": 0,
                   "color": "#000000"}),
            "Passo 1 (rect): outline é a espessura do contorno",
        ),
        (
            json!({"type": "rect", "from": [0, 0], "to": [4, 4], "opacity": 2,
                   "color": "#000000"}),
            "Passo 1 (rect): opacity vai de 0 a 1; recebeu 2",
        ),
        (
            json!({"type": "rect", "face": 9999, "color": "#000000"}),
            "Passo 1 (rect): face: a face 9999 não existe na malha de Caixa",
        ),
        (
            json!({"type": "ellipse", "from": [0, 0], "to": [4, 4], "erase": true,
                   "color": "#000000"}),
            "Passo 1 (ellipse): erase apaga",
        ),
        (
            json!({"type": "gradient", "from": [0, 0], "to": [4, 4],
                   "colors": ["#000000", "#FFFFFF", "#FF0000"]}),
            "Passo 1 (gradient): colors tem as duas cores das pontas",
        ),
        (
            json!({"type": "gradient", "from": [3, 3], "to": [3, 3],
                   "colors": ["#000000", "#FFFFFF"]}),
            "Passo 1 (gradient): from e to são o mesmo pixel [3, 3]",
        ),
        (
            json!({"type": "gradient", "from": [3, 3], "colors": ["#000000", "#FFFFFF"]}),
            "Passo 1 (gradient): dê from e to, os pixels das duas pontas, ou nenhum dos dois",
        ),
        (
            json!({"type": "gradient", "from": [0, 0], "to": [4, 4], "direction": "up",
                   "colors": ["#000000", "#FFFFFF"]}),
            "Passo 1 (gradient): direction vale só sem from e to",
        ),
        (
            json!({"type": "gradient", "face": 1, "piece": true,
                   "colors": ["#000000", "#FFFFFF"]}),
            "Passo 1 (gradient): diga onde o gradiente pinta com um só de face, select e piece",
        ),
        (
            json!({"type": "gradient", "from": [0, 0], "to": [96, 0],
                   "colors": ["#000000", "#FFFFFF"]}),
            "Passo 1 (gradient): to [96, 0] fica fora da textura (96×64): os pixels vão de \
             [0, 0] a [95, 63]",
        ),
        (
            json!({"type": "gradient", "from": [0, 64], "to": [0, 0],
                   "colors": ["#000000", "#FFFFFF"]}),
            "Passo 1 (gradient): from [0, 64] fica fora da textura (96×64)",
        ),
        (
            json!({"type": "gradient", "bands": 1, "colors": ["#000000", "#FFFFFF"]}),
            "Passo 1 (gradient): bands vai de 2 a 256 faixas; recebeu 1",
        ),
        (
            json!({"type": "copy", "from": {"min": [0, 0], "max": [1, 1]}, "to": [5, 5],
                   "turns": 4}),
            "Passo 1 (copy): turns vai de 0 a 3 quartos de volta no sentido horário; recebeu 4",
        ),
        (
            json!({"type": "copy", "from": {"min": [0, 0], "max": [9, 4]}, "to": [90, 0]}),
            "Passo 1 (copy): o pedaço de 10×5 pixels com o canto de cima à esquerda em to \
             [90, 0] passa da borda da textura (96×64); to vai até [86, 59]",
        ),
        (
            json!({"type": "copy", "from": {"min": [0, 0], "max": [9, 4]}, "turns": 1,
                   "to": [0, 60]}),
            "Passo 1 (copy): o pedaço de 5×10 pixels",
        ),
        (
            json!({"type": "copy", "from": {"min": [0, 0], "max": [95, 63]}, "turns": 1,
                   "to": [0, 0]}),
            "passa da borda da textura (96×64); ele não cabe nela",
        ),
        (
            json!({"type": "copy", "from": {"min": [0, 0]}, "to": [0, 0]}),
            "Passo 1 (copy): faltam os cantos da caixa: from.min e from.max",
        ),
        (
            json!({"type": "copy", "from": {"min": [0, 0], "max": [96, 4]}, "to": [0, 0]}),
            "Passo 1 (copy): from.max [96, 4] fica fora da textura (96×64)",
        ),
        (
            json!({"type": "copy", "from": {"min": [0, 0], "max": [1, 1]}, "to": [0, 64]}),
            "Passo 1 (copy): to [0, 64] fica fora da textura (96×64)",
        ),
        (
            json!({"type": "copy", "source": "Nada", "from": {"min": [0, 0], "max": [1, 1]},
                   "to": [0, 0]}),
            "Passo 1 (copy): A textura \"Nada\" não existe no projeto; source aceita o nome",
        ),
        (
            json!({"type": "stroke", "points": [[1, 1]], "brush": {"radius": 1},
                   "color": "#FFFFFF", "source": {"at": [0, 0]}}),
            "Passo 1 (stroke): source copia as cores da origem: tire color e erase",
        ),
        (
            json!({"type": "stroke", "points": [[1, 1]], "brush": {"radius": 1},
                   "source": {"at": [96, 0]}}),
            "Passo 1 (stroke): source.at [96, 0] fica fora da textura (96×64)",
        ),
    ];
    for (step, wanted) in refusals {
        let refused = run(
            &mut project,
            &mut images,
            json!([{"op": "paint", "entity": "Caixa", "steps": [
                {"type": "pixels", "at": [[0, 0]], "color": "#FFFFFF"}, step]}]),
        )
        .unwrap_err();
        assert!(refused.contains(wanted), "{wanted}\n{refused}");
    }
    // A fraction in a whole-pixel field names its path, in a step or in within.
    for (command, path) in [
        (
            json!({"op": "paint", "entity": "Caixa", "steps": [
                {"type": "rect", "from": [0, 0], "to": [4, 4.5], "color": "#000000"}]}),
            "steps[0].to[1]",
        ),
        (
            json!({"op": "paint", "entity": "Caixa", "steps": [
                {"type": "copy", "from": {"min": [0, 0], "max": [1.5, 1]}, "to": [0, 0]}]}),
            "steps[0].from.max[0]",
        ),
        (
            json!({"op": "paint", "entity": "Caixa", "within": {"min": [0, 0], "max": [4.0, 1]},
                   "steps": [{"type": "pixels", "at": [[0, 0]], "color": "#FFFFFF"}]}),
            "within.max[0]",
        ),
    ] {
        let refused = run(&mut project, &mut images, json!([command])).unwrap_err();
        assert!(
            refused.contains("esperava um número inteiro, 0 ou mais")
                && refused.contains(&format!("(em `{path}`)")),
            "{path}: {refused}"
        );
    }
    // The command's within, and the faces a texture has none of.
    for (command, wanted) in [
        (
            json!({"op": "paint", "entity": "Caixa", "within": {"min": [0, 0], "max": [96, 1]},
                   "steps": [{"type": "pixels", "at": [[0, 0]], "color": "#FFFFFF"}]}),
            "within.max [96, 1] fica fora da textura (96×64)",
        ),
        (
            json!({"op": "paint", "texture": "Pele", "within": {"face": 1},
                   "steps": [{"type": "pixels", "at": [[0, 0]], "color": "#FFFFFF"}]}),
            "within.face diz faces de uma peça: use entity em vez de texture",
        ),
        (
            json!({"op": "paint", "entity": "Caixa", "within": {"max": [3, 3]},
                   "steps": [{"type": "pixels", "at": [[0, 0]], "color": "#FFFFFF"}]}),
            "faltam os cantos da caixa: within.min e within.max",
        ),
        (
            json!({"op": "paint", "texture": "Pele", "steps": [
                {"type": "rect", "face": 1, "color": "#FFFFFF"}]}),
            "Passo 0 (rect): face diz faces de uma peça: use entity em vez de texture",
        ),
        (
            json!({"op": "paint", "texture": "Pele", "steps": [
                {"type": "gradient", "select": top(), "colors": ["#000000", "#FFFFFF"]}]}),
            "Passo 0 (gradient): select diz faces de uma peça: use entity em vez de texture",
        ),
    ] {
        let refused = run(&mut project, &mut images, json!([command])).unwrap_err();
        assert!(refused.contains(wanted), "{wanted}\n{refused}");
    }
    // Nothing of a refused paint stays.
    assert_eq!(pixels(&images, &texture), before);
    assert!(!images.is_dirty(&texture));
}

#[test]
fn one_undo_step_takes_back_every_new_step_of_a_batch() {
    let (mut project, mut images, texture, _) = painted();
    let scene = project.scenes[0].id.clone();
    let (_, faces) = mesh_and_faces(&project);
    let pixels_before = pixels(&images, &texture);
    let commands = command::parse(&json!([
        {"op": "paint", "entity": "Caixa", "steps": [
            {"type": "rect", "from": [1, 1], "to": [30, 20], "outline": 2, "color": "#FF0000"},
            {"type": "ellipse", "face": faces[3], "color": "#00FF0080"},
            {"type": "gradient", "from": [0, 0], "to": [0, 63],
             "colors": ["#FFFFFF", "#FFFFFF00"]},
            {"type": "copy", "from": {"min": [0, 0], "max": [20, 20]}, "to": [40, 30],
             "cut": true, "turns": 3},
            {"type": "stroke", "points": [[50, 50], [80, 60]], "brush": {"radius": 3},
             "source": {"at": [5, 5], "texture": "Molde"}}]},
        {"op": "paint", "texture": "Pele", "within": {"min": [0, 0], "max": [47, 63]},
         "steps": [{"type": "gradient", "direction": "right", "colors": ["#000000", "#FFFFFF"]}]},
    ]))
    .unwrap();
    let mut history = CommandHistory::new();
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
    assert_eq!(history.undo_len(), 1);
    let pixels_after = pixels(&images, &texture);
    assert_ne!(pixels_after, pixels_before);
    history.undo(&mut project, &mut images).unwrap();
    assert_eq!(pixels(&images, &texture), pixels_before);
    history.redo(&mut project, &mut images).unwrap();
    assert_eq!(pixels(&images, &texture), pixels_after);
}

#[test]
fn live_shapes_gradients_and_copies_count_their_area() {
    let step = |step: Json| -> PaintStep { serde_json::from_value(step).unwrap() };
    let size = [64, 64];
    let rect = step(json!({"type": "rect", "from": [9, 9], "to": [0, 0], "color": "#000000"}));
    assert_eq!(work(&[rect], size, None), 100);
    // A box past the image counts the part on it; a box all off it, nothing.
    let past = step(
        json!({"type": "ellipse", "from": [60, 60], "to": [100, 100],
        "color": "#000000"}),
    );
    assert_eq!(work(&[past], size, None), 16);
    let off = step(json!({"type": "rect", "from": [70, 0], "to": [80, 5], "color": "#000000"}));
    assert_eq!(work(&[off], size, None), 0);
    let gradient = step(json!({"type": "gradient", "colors": ["#000000", "#FFFFFF"]}));
    assert_eq!(work(&[gradient], size, None), 64 * 64);
    let copy = step(
        json!({"type": "copy", "from": {"min": [0, 0], "max": [9, 4]},
        "to": [20, 20]}),
    );
    assert_eq!(work(&[copy], size, None), 100);
    let cut = step(
        json!({"type": "copy", "from": {"min": [0, 0], "max": [9, 4]},
        "to": [20, 20], "cut": true}),
    );
    assert_eq!(work(&[cut], size, None), 150);
    // A box of a source texture, past the painted image: at most the image, twice.
    let large = step(
        json!({"type": "copy", "source": "Grande", "from": {"min": [0, 0], "max": [8191, 8191]},
        "to": [0, 0], "flip": "h", "turns": 3}),
    );
    assert_eq!(work(&[large], size, None), 2 * 64 * 64);
    // A clone walks as a stroke does.
    let plain = step(json!({"type": "stroke", "points": [[0, 0], [10, 0]],
        "brush": {"radius": 2}, "color": "#FFFFFF"}));
    let clone = step(json!({"type": "stroke", "points": [[0, 0], [10, 0]],
        "brush": {"radius": 2}, "source": {"at": [0, 5]}}));
    assert_eq!(work(&[clone], size, None), work(&[plain], size, None));
    // With the piece, a face's box counts that box.
    let (project, _, _, _) = painted();
    let (mesh, faces) = mesh_and_faces(&project);
    let face_rect = step(json!({"type": "rect", "face": faces[0], "color": "#000000"}));
    let surface = oxy_core::studio::paint::Surface {
        owner: "Caixa",
        mesh: &mesh,
        nearest: true,
    };
    assert_eq!(
        work(&[face_rect], SIZE, Some(&surface)),
        PixelBox::of_face(&mesh, faces[0], SIZE).unwrap().area()
    );

    // Two paints of 64 gradients on a 2048² texture: one fits, both pass the budget in the
    // editor, and run on files. The within box keeps them quick to run.
    let (mut project, mut images, texture, _) = painted();
    let scene = project.scenes[0].id.clone();
    *images.get_mut(&texture).unwrap() = PaintImage::new(2048, 2048, BASE).unwrap();
    let gradients: Vec<Json> = (0..64)
        .map(|n| {
            let direction = if n % 2 == 0 { "down" } else { "up" };
            json!({"type": "gradient", "direction": direction,
                "colors": ["#00000010", "#FFFFFF10"]})
        })
        .collect();
    let paint = json!({"op": "paint", "entity": "Caixa",
        "within": {"min": [0, 0], "max": [3, 3]}, "steps": gradients});
    let each = work(
        &serde_json::from_value::<Vec<PaintStep>>(paint["steps"].clone()).unwrap(),
        [2048, 2048],
        None,
    );
    assert!(each < LIVE_MAX_WORK && 2 * each > LIVE_MAX_WORK, "{each}");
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
        refused.contains("Comando 1")
            && refused.contains("até 500 milhões de pixels")
            && refused.contains("as formas, os gradientes e as cópias pela área")
            && refused.contains("áreas menores"),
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
    // Only the within box changed.
    let painted = pixels(&images, &texture);
    assert_ne!(painted.pixel(0, 0), BASE);
    assert_eq!(painted.pixel(4, 4), BASE);
}
