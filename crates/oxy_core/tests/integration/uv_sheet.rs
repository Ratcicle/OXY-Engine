//! The picture of a piece's UVs (`painting::uv_sheet::draw` and `view: "uv"` of oxy_screenshot
//! through `studio::shot::uv_answer`): the same pixels every time, the texture grown by whole
//! numbers, the islands outlined, the pixels two islands share hatched in magenta and black and
//! the faces asked for in yellow, striped yellow and black where they overlap.
use oxy_core::{
    document::*,
    editing, encoding,
    geometry::{EditableMesh, primitives, uv},
    painting::{
        PaintImage,
        uv_sheet::{self, ISLAND_COLORS, SheetOptions, Show},
    },
    random,
    studio::{mesh as studio_mesh, shot},
    texture_cache::TextureCache,
};
use serde_json::json;

fn cube() -> EditableMesh {
    primitives::generate(Primitive::Cube, 16, Default::default()).unwrap()
}

/// The cube with its second face laid on its first on the image.
fn stacked() -> EditableMesh {
    let mut data = cube().data().clone();
    let first: Vec<[f32; 2]> = data.faces[0].corners.iter().map(|c| c.uv).collect();
    for (corner, uv) in data.faces[1].corners.iter_mut().zip(first) {
        corner.uv = uv;
    }
    EditableMesh::new(data).unwrap()
}

fn hash(image: &PaintImage) -> u64 {
    random::hash(&[
        &image.width.to_le_bytes(),
        &image.height.to_le_bytes(),
        &image.pixels,
    ])
}

fn count(image: &PaintImage, test: impl Fn([u8; 4]) -> bool) -> usize {
    image
        .pixels
        .chunks_exact(4)
        .filter(|p| test([p[0], p[1], p[2], p[3]]))
        .count()
}

#[test]
fn the_same_uvs_draw_the_same_pixels() {
    let mesh = cube();
    let options = SheetOptions {
        size: [64, 64],
        show: Show::Checker,
        ..Default::default()
    };
    let first = uv_sheet::draw(&mesh, None, &options).unwrap();
    let again = uv_sheet::draw(&mesh, None, &options).unwrap();
    assert_eq!(first, again);
    // A 64-pixel image grows eight times, to 512.
    assert_eq!([first.image.width, first.image.height], [512, 512]);
    assert_eq!(first.scale, 8.);
    assert_eq!(first.islands, uv::islands(&mesh).len());
    assert_eq!((first.overlaps, first.overlapping_faces), (0, 0));
    // Pinned: a change to the drawing shows here and must be looked at.
    assert_eq!(
        hash(&first.image),
        0xfab287a78e6a5e31,
        "{:#x}",
        hash(&first.image)
    );
}

#[test]
fn islands_are_outlined_and_faces_on_one_another_are_hatched() {
    let options = SheetOptions {
        size: [64, 64],
        show: Show::Blank,
        wire: false,
        ..Default::default()
    };
    let plain = uv_sheet::draw(&cube(), None, &options).unwrap();
    let magenta = |p: [u8; 4]| p == [255, 0, 255, 255];
    let black = |p: [u8; 4]| p == [0, 0, 0, 255];
    assert_eq!(count(&plain.image, magenta) + count(&plain.image, black), 0);
    // Every island has its outline, in its own colour.
    for (index, _) in uv::islands(&cube())
        .iter()
        .enumerate()
        .take(ISLAND_COLORS.len())
    {
        let color = ISLAND_COLORS[index];
        assert!(
            count(&plain.image, |p| p == color) > 10,
            "island {index} outlined"
        );
    }
    let mesh = stacked();
    let sheet = uv_sheet::draw(&mesh, None, &options).unwrap();
    assert_eq!((sheet.overlaps, sheet.overlapping_faces), (1, 2));
    let shared: usize = uv::overlapping_faces(&mesh, [64, 64])
        .unwrap()
        .iter()
        .map(|o| o.pixels)
        .sum();
    // Each shared texture pixel is a square of 8 × 8 picture pixels, striped half magenta and
    // half black, so that no painted colour reads as an overlap; the outlines cover some.
    let (stripes, dark) = (count(&sheet.image, magenta), count(&sheet.image, black));
    assert!(
        stripes > shared * 64 / 4 && dark > shared * 64 / 4 && stripes + dark <= shared * 64,
        "{stripes} magenta and {dark} black for {shared} shared"
    );
    // A red texture under them changes nothing of the stripes.
    let red = PaintImage::new(64, 64, [230, 20, 20, 255]).unwrap();
    let painted = uv_sheet::draw(
        &mesh,
        Some(&red),
        &SheetOptions {
            show: Show::Texture,
            ..options.clone()
        },
    )
    .unwrap();
    assert_eq!(count(&painted.image, magenta), stripes);
    // Pinned: a change to the drawing shows here and must be looked at.
    assert_eq!(
        hash(&sheet.image),
        0x6ef1252cbbf9864c,
        "{:#x}",
        hash(&sheet.image)
    );
    // The faces asked for are filled yellow, the others are not.
    let face = cube().data().faces[2].id;
    let lit = uv_sheet::draw(
        &cube(),
        None,
        &SheetOptions {
            highlight: vec![face, 9999],
            ..options.clone()
        },
    )
    .unwrap();
    assert_eq!(lit.highlighted, 1, "an id the mesh lacks is not counted");
    let yellow = |p: [u8; 4]| p[0] > 140 && p[1] > 120 && p[2] < 40;
    assert_eq!(count(&plain.image, yellow), 0);
    let filled = count(&lit.image, yellow);
    let area = uv::face_pixels(&cube(), &[face], [512, 512])
        .unwrap()
        .iter()
        .filter(|held| **held)
        .count();
    assert!(filled > area / 2 && filled <= area, "{filled} of {area}");
    // A highlighted face that lies on another island keeps its yellow there: its stripes turn
    // yellow and black, so the faces an agent highlights to see what collides do not vanish.
    let stacked_face = mesh.data().faces[0].id;
    let colliding = uv_sheet::draw(
        &mesh,
        None,
        &SheetOptions {
            highlight: vec![stacked_face],
            ..options.clone()
        },
    )
    .unwrap();
    let pure_yellow = |p: [u8; 4]| p == [255, 220, 0, 255];
    let in_overlap = count(&colliding.image, pure_yellow);
    assert!(
        in_overlap > shared * 64 / 4,
        "{in_overlap} yellow stripes for {shared} shared"
    );
    assert_eq!(count(&sheet.image, pure_yellow), 0);
    assert!(count(&colliding.image, magenta) < stripes / 4);
    assert!(count(&colliding.image, black) > shared * 64 / 4);
}

#[test]
fn the_texture_shows_under_the_faces_and_large_ones_shrink() {
    let mesh = cube();
    let mut image = PaintImage::new(32, 16, [10, 20, 30, 255]).unwrap();
    image.set_pixel(0, 0, [250, 0, 250, 255]);
    let sheet = uv_sheet::draw(&mesh, Some(&image), &SheetOptions::default()).unwrap();
    assert_eq!([sheet.image.width, sheet.image.height], [512, 256]);
    assert_eq!(sheet.texture_size, [32, 16]);
    // The corner pixel is a square of 16 × 16 (some under an edge).
    assert_eq!(sheet.image.pixel(3, 3), [250, 0, 250, 255]);
    assert_eq!(sheet.image.pixel(20, 3), [10, 20, 30, 255]);
    // A transparent texture shows the checker through.
    let clear = PaintImage::new(32, 16, [0, 0, 0, 0]).unwrap();
    let checker = uv_sheet::draw(
        &mesh,
        Some(&clear),
        &SheetOptions {
            wire: false,
            ..Default::default()
        },
    )
    .unwrap();
    let alone = uv_sheet::draw(
        &mesh,
        Some(&clear),
        &SheetOptions {
            show: Show::Checker,
            wire: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(checker.image, alone.image);
    let large = PaintImage::new(4096, 2048, [0, 0, 0, 255]).unwrap();
    let shrunk = uv_sheet::draw(&mesh, Some(&large), &SheetOptions::default()).unwrap();
    assert_eq!([shrunk.image.width, shrunk.image.height], [2048, 1024]);
    assert_eq!(shrunk.scale, 0.5);
    let error = uv_sheet::draw(
        &mesh,
        Some(&image),
        &SheetOptions {
            scale: Some(100),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(error.contains("máximo é 64"), "{error}");
}

#[test]
fn view_uv_answers_with_the_png_and_what_it_shows() {
    let mut project = editing::blank_project("Folha", SceneKind::ThreeD).unwrap();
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
    let mut outra = Entity::new("Outra", None);
    outra.mesh = Some(stacked());
    let grupo = Entity::new("Grupo", None);
    project.scenes[0].entities.extend([caixa, outra, grupo]);
    let mut images = TextureCache::default();
    images.configure(std::path::Path::new("."), &project);
    images.insert(texture, PaintImage::new(16, 16, [0, 90, 0, 255]).unwrap());
    let scene = project.scenes[0].id.clone();
    let answer = |args| shot::uv_answer(&project, &images, &scene, &args);
    let piece = project.scenes[0]
        .find_entity("Caixa", "entity")
        .unwrap()
        .clone();
    let mesh = studio_mesh::source(&piece).unwrap();
    let face = mesh.data().faces[1].id;
    let caixa = answer(
        json!({"entity": "Caixa", "highlight": {"select": {"mode": "face", "ids": [face]}}}),
    )
    .unwrap();
    assert_eq!(caixa["size"], json!([16, 16]));
    assert_eq!(
        (caixa["width"].clone(), caixa["scale"].clone()),
        (json!(512), json!(32.0))
    );
    assert_eq!(caixa["texture"]["name"], "Pele");
    assert_eq!(caixa["from_shape"], "Cube");
    assert_eq!(caixa["highlighted"], 1);
    assert_eq!(caixa["show"], "texture");
    let png = encoding::decode_base64(caixa["png_base64"].as_str().unwrap()).unwrap();
    let drawn = PaintImage::from_png(&png).unwrap();
    let direct = uv_sheet::draw(
        &mesh,
        images.get(piece.material.texture.as_deref().unwrap()),
        &SheetOptions {
            highlight: vec![face],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(drawn, direct.image, "the answer is the drawing, losslessly");
    let outra =
        answer(json!({"entity": "Outra", "show": "blank", "wire": false, "scale": 2})).unwrap();
    assert_eq!(outra["size"], json!(studio_mesh::PLAIN_ATLAS));
    assert_eq!(outra["texture"], serde_json::Value::Null);
    assert_eq!(
        (
            outra["overlaps"].clone(),
            outra["overlapping_faces"].clone()
        ),
        (json!(1), json!(2))
    );
    assert_eq!(outra["width"], 1024);
    for (args, expected) in [
        (json!({}), "precisa de entity"),
        (json!({"entity": "Grupo"}), "não tem forma própria"),
        (
            json!({"entity": "Caixa", "show": "foto"}),
            "show não conhece foto",
        ),
        (json!({"entity": "Caixa", "wire": 1}), "wire"),
        (json!({"entity": "Caixa", "scale": -1}), "scale"),
        (
            json!({"entity": "Caixa", "highlight": {"select": {"mode": "edge", "all": true}}}),
            "de faces",
        ),
        (
            json!({"entity": "Caixa", "highlight": {"entity": "Outra", "select": {"mode": "face", "all": true}}}),
            "própria peça",
        ),
        (
            json!({"entity": "Caixa", "highlight": {"select": {"from": 0}}}),
            "from",
        ),
        (
            json!({"entity": "Caixa", "highlight": {"selecionar": 1}}),
            "highlight não conhece selecionar",
        ),
        (
            json!({"entity": "Caixa", "highlight": {"select": {"mode": "face", "ids": [500]}}}),
            "500",
        ),
    ] {
        let error = answer(args.clone()).unwrap_err();
        assert!(error.contains(expected), "{args}: {error}");
    }
}
