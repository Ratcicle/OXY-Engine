//! Models brought from another project (model_import): what comes along, what is relinked by
//! name, what refuses the model, and that a refusal writes nothing.
use oxy_core::{
    asset_import::Making,
    document::*,
    editing,
    graph::Node,
    model_import::{self, How, ModelImportRequest},
    painting::PaintImage,
    persistence::{self, KnownFiles},
    physics3d::Collider3d,
    script::ScriptRef,
    surface::{SurfaceMaterial, SurfacePreset},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// A folder of its own under the system's temporary folder.
fn folder(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oxy-model-import-{label}-{}", new_id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes `bytes` as the file `path` of the folder `root`, with the folders on its way.
fn put(root: &Path, path: &str, bytes: &[u8]) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
}

fn png(color: [u8; 4]) -> Vec<u8> {
    PaintImage::new(2, 2, color).unwrap().to_png().unwrap()
}

const RED: [u8; 4] = [200, 40, 40, 255];
const BLUE: [u8; 4] = [40, 40, 200, 255];

const SCRIPT: &str = "local util = require(\"./util\")\n\nfunction on_click()\n\tutil.ok()\nend\n";
const MODULE: &str = "local M = {}\nfunction M.ok() end\nreturn M\n";

/// Every file under `root`, from it, in order: what a refusal must leave as it was.
fn files(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path.clone());
            }
            found.push(
                path.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
    found.sort();
    found
}

/// A project of the tree layout saved in `root`, with the image `Textura.png` (`color`), the
/// surface "Gelo", the script `Pista/porta.luau` and its module `Pista/util.luau`, and the model
/// "Bloco": a group with a cube that shows the texture, stands on the surface and attaches the
/// script. `edit` changes the pieces before the model is saved.
struct Source {
    root: PathBuf,
    project: Project,
    texture: Id,
    surface: Id,
    model: Id,
    file: PathBuf,
}

fn source(label: &str, color: [u8; 4], edit: impl FnOnce(&mut Project, &mut Entity)) -> Source {
    source_in(folder(label), color, edit)
}

/// [`source`], saved in the folder `root`.
fn source_in(
    root: PathBuf,
    color: [u8; 4],
    edit: impl FnOnce(&mut Project, &mut Entity),
) -> Source {
    fs::create_dir_all(&root).unwrap();
    put(&root, "Textura.png", &png(color));
    put(&root, "Pista/porta.luau", SCRIPT.as_bytes());
    put(&root, "Pista/util.luau", MODULE.as_bytes());
    let mut project = editing::blank_project("Escalada", SceneKind::ThreeD).unwrap();
    project.layout = Layout::Tree;
    let scene = project.start_scene.clone();
    let texture = new_id();
    project.assets.push(Asset {
        id: texture.clone(),
        name: "Textura".into(),
        path: "Textura.png".into(),
        kind: AssetKind::Texture,
        model: None,
    });
    let mut ice = SurfaceMaterial::preset(SurfacePreset::Ice);
    ice.id = new_id();
    let surface = ice.id.clone();
    project.surfaces.push(ice);
    let group = Entity::new("Bloco", None);
    let mut cube = Entity::new("Peça", Some(Primitive::Cube));
    cube.parent = Some(group.id.clone());
    cube.material.texture = Some(texture.clone());
    cube.physics3d = Some(Collider3d {
        surface: Some(surface.clone()),
        ..Default::default()
    });
    cube.scripts = vec![ScriptRef::new("Pista/porta.luau")];
    edit(&mut project, &mut cube);
    let group_id = group.id.clone();
    project
        .scene_mut(&scene)
        .unwrap()
        .entities
        .extend([group, cube]);
    let model = project.save_model(&scene, &group_id, "Bloco").unwrap();
    persistence::save_project_with(&root, &project, &mut KnownFiles::default()).unwrap();
    let file = root.join("Bloco.modelo.json");
    assert!(file.is_file());
    Source {
        root,
        project,
        texture,
        surface,
        model,
        file,
    }
}

/// An empty 3D project of the tree layout saved in a folder of its own, after `edit`.
fn destination(label: &str, edit: impl FnOnce(&mut Project, &Path)) -> (Project, PathBuf) {
    let root = folder(label);
    let mut project = editing::blank_project("Zumbis", SceneKind::ThreeD).unwrap();
    project.layout = Layout::Tree;
    edit(&mut project, &root);
    persistence::save_project_with(&root, &project, &mut KnownFiles::default()).unwrap();
    (project, root)
}

fn request(file: &Path) -> ModelImportRequest {
    ModelImportRequest {
        path: file.display().to_string(),
        ..Default::default()
    }
}

fn import(
    project: &mut Project,
    root: &Path,
    request: &ModelImportRequest,
) -> Result<model_import::ModelImported, String> {
    model_import::import_model(project, root, request, &mut |_| Ok(()))
}

fn pieces<'a>(project: &'a Project, model: &str) -> &'a [Entity] {
    project.asset(model).unwrap().model.as_deref().unwrap()
}

fn cube(project: &Project, model: &str) -> Entity {
    pieces(project, model)
        .iter()
        .find(|p| p.name == "Peça")
        .unwrap()
        .clone()
}

fn texture_named(project: &Project, name: &str) -> Asset {
    project
        .assets
        .iter()
        .find(|a| a.kind == AssetKind::Texture && a.name == name)
        .unwrap_or_else(|| panic!("no texture {name}"))
        .clone()
}

fn clean(roots: &[&Path]) {
    for root in roots {
        let _ = fs::remove_dir_all(root);
    }
}

#[test]
fn a_model_brings_its_texture_surface_and_scripts_and_places_in_the_other_project() {
    let from = source("origem", RED, |_, _| {});
    // A journal that does not match the project file, which opening would set aside: the
    // source project is only read, so it stays, as does everything else there.
    put(&from.root, ".oxy/pendente.json", br#"{"manifest":"outro"}"#);
    let source_files = |root: &Path| {
        (
            files(root),
            fs::read(root.join("project.oxy.json")).unwrap(),
            fs::read(root.join(".oxy/pendente.json")).unwrap(),
        )
    };
    let source_before = source_files(&from.root);
    let (mut project, root) = destination("destino", |_, _| {});
    let mut told = Vec::new();
    let imported = model_import::import_model(
        &mut project,
        &root,
        &ModelImportRequest {
            folder: Some("Modelos".into()),
            ..request(&from.file)
        },
        &mut |making| {
            told.push(format!("{making:?}"));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(
        source_files(&from.root),
        source_before,
        "the source project is only read"
    );
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    // IDs free here are kept.
    assert_eq!(imported.asset, from.model);
    assert_eq!(imported.name, "Bloco");
    assert_eq!(imported.path, "Modelos/Bloco.modelo.json");
    assert_eq!(imported.source_project.as_deref(), Some("Escalada"));
    assert_eq!(imported.textures.len(), 1);
    assert_eq!(imported.textures[0].how, How::Copied);
    assert_eq!(
        imported.textures[0].path.as_deref(),
        Some("Modelos/Textura.png")
    );
    assert_eq!(imported.surfaces[0].how, How::Copied);
    assert_eq!(imported.surfaces[0].name, "Gelo");
    let scripts: Vec<(&str, How)> = imported
        .scripts
        .iter()
        .map(|s| (s.name.as_str(), s.how))
        .collect();
    assert_eq!(
        scripts,
        [
            ("Pista/porta.luau", How::Copied),
            ("Pista/util.luau", How::Copied)
        ]
    );
    assert_eq!(imported.made, ["Modelos", "Pista"]);
    assert_eq!(
        told,
        [
            "Folder(\"Modelos\")",
            "Folder(\"Pista\")",
            &format!(
                "File {{ path: \"Modelos/Textura.png\", id: \"{}\" }}",
                from.texture
            ),
            "Script(\"Pista/porta.luau\")",
            "Script(\"Pista/util.luau\")",
        ]
    );
    assert_eq!(
        fs::read(root.join("Modelos/Textura.png")).unwrap(),
        png(RED)
    );
    assert_eq!(
        fs::read_to_string(root.join("Pista/porta.luau")).unwrap(),
        SCRIPT
    );
    assert_eq!(
        fs::read_to_string(root.join("Pista/util.luau")).unwrap(),
        MODULE
    );
    let texture = texture_named(&project, "Textura");
    assert_eq!(texture.id, from.texture);
    assert_eq!(project.surfaces[0], from.project.surfaces[0]);
    let piece = cube(&project, &imported.asset);
    assert_eq!(piece.material.texture.as_ref(), Some(&from.texture));
    let answer = serde_json::to_value(&imported).unwrap();
    assert_eq!(answer["kind"], "model");
    assert!(answer.get("made").is_none() && answer.get("warnings").is_none());

    // Saved and opened again, the model is usable, and a copy of it places and validates.
    persistence::save_project_with(&root, &project, &mut KnownFiles::default()).unwrap();
    assert!(root.join("Modelos/Bloco.modelo.json").is_file());
    let (mut opened, report) = persistence::open_project(&root).unwrap();
    assert!(report.assets.is_empty(), "{:?}", report.warnings);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let scene = opened.start_scene.clone();
    let placed = opened.instantiate_model(&imported.asset, &scene).unwrap();
    validate_project(&opened).unwrap();
    let copy = opened.scene(&scene).unwrap().entity(&placed).unwrap();
    assert_eq!(copy.name, "Bloco");
    clean(&[&from.root, &root]);
}

#[test]
fn a_texture_with_the_same_name_is_relinked_only_when_its_image_is_the_same() {
    let from = source("origem-igual", RED, |_, _| {});
    // The same image under the same name: relinked, nothing copied.
    let (mut same, same_root) = destination("destino-igual", |project, root| {
        put(root, "Imagens/Textura.png", &png(RED));
        project.assets.push(Asset {
            id: new_id(),
            name: "Textura".into(),
            path: "Imagens/Textura.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
    });
    let here = texture_named(&same, "Textura").id;
    let imported = import(&mut same, &same_root, &request(&from.file)).unwrap();
    assert_eq!(imported.textures[0].how, How::Relinked);
    assert_eq!(imported.textures[0].path, None);
    assert!(!same_root.join("Textura.png").exists());
    assert!(!imported.files.iter().any(|f| f.ends_with(".png")));
    assert_eq!(cube(&same, &imported.asset).material.texture, Some(here));
    assert_eq!(
        same.assets
            .iter()
            .filter(|a| a.kind == AssetKind::Texture)
            .count(),
        1
    );

    // Another image under the same name: copied under a free name, the one here kept.
    let (mut other, other_root) = destination("destino-outra", |project, root| {
        put(root, "Textura.png", &png(BLUE));
        project.assets.push(Asset {
            id: new_id(),
            name: "Textura".into(),
            path: "Textura.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
    });
    let kept = texture_named(&other, "Textura").id;
    let imported = import(&mut other, &other_root, &request(&from.file)).unwrap();
    let brought = &imported.textures[0];
    assert_eq!(brought.how, How::Copied);
    assert_eq!(brought.name, "Textura 2");
    assert_eq!(brought.was.as_deref(), Some("Textura"));
    assert_eq!(brought.path.as_deref(), Some("Textura 2.png"));
    assert!(
        imported.warnings.iter().any(|w| w.contains(
            "A textura \"Textura\" veio como \"Textura 2\": este projeto já tem uma \"Textura\" \
             com outra imagem"
        )),
        "{:?}",
        imported.warnings
    );
    assert_eq!(fs::read(other_root.join("Textura.png")).unwrap(), png(BLUE));
    assert_eq!(
        fs::read(other_root.join("Textura 2.png")).unwrap(),
        png(RED)
    );
    let copied = texture_named(&other, "Textura 2");
    assert_ne!(copied.id, kept);
    assert_eq!(
        cube(&other, &imported.asset).material.texture,
        Some(copied.id)
    );
    clean(&[&from.root, &same_root, &other_root]);
}

#[test]
fn a_surface_with_the_same_name_is_relinked_and_one_with_other_values_is_told() {
    let from = source("origem-gelo", RED, |project, cube| {
        let ice = project.surfaces[0].id.clone();
        cube.attributes
            .insert("chão".into(), Value::Surface(Some(ice)));
    });
    let (mut project, root) = destination("destino-gelo", |project, _| {
        let mut ice = SurfaceMaterial::preset(SurfacePreset::Ice);
        ice.id = new_id();
        ice.name = "gelo".into();
        ice.friction = 0.5;
        project.surfaces.push(ice);
    });
    let here = project.surfaces[0].id.clone();
    let imported = import(&mut project, &root, &request(&from.file)).unwrap();
    let brought = &imported.surfaces[0];
    assert_eq!(
        (brought.how, brought.name.as_str()),
        (How::Relinked, "gelo")
    );
    assert_eq!(brought.was.as_deref(), Some("Gelo"));
    assert_eq!(project.surfaces.len(), 1);
    let piece = cube(&project, &imported.asset);
    assert_eq!(piece.attributes["chão"], Value::Surface(Some(here.clone())));
    assert_eq!(piece.physics3d.unwrap().surface, Some(here));
    assert!(
        imported.warnings.iter().any(|w| w.contains(
            "A superfície \"gelo\" deste projeto passou a valer para as peças, mas os valores \
             dela diferem dos do projeto de origem (atrito)"
        )),
        "{:?}",
        imported.warnings
    );
    clean(&[&from.root, &root]);
}

#[test]
fn node_logic_naming_a_sound_scene_or_variable_refuses_the_model_and_writes_nothing() {
    let from = source("origem-som", RED, |project, cube| {
        let sound = new_id();
        project.assets.push(Asset {
            id: sound.clone(),
            name: "Pulo".into(),
            path: "Pulo.wav".into(),
            kind: AssetKind::Audio,
            model: None,
        });
        let mut play = Node::new("action.sound", [0., 0.]);
        play.params.insert("asset".into(), Value::Text(sound));
        cube.graph.nodes.push(play);
        let level = Scene::new("Fase 2", SceneKind::ThreeD);
        let mut change = Node::new("action.scene", [0., 80.]);
        change
            .params
            .insert("scene".into(), Value::Text(level.id.clone()));
        cube.graph.nodes.push(change);
        project.scenes.push(level);
        let coins = new_id();
        project.variables.push(oxy_core::variables::GameVariable {
            id: coins.clone(),
            name: "Moedas".into(),
            value: Value::Number(0.),
            persistent: false,
        });
        let mut read = Node::new("variable.get", [0., 160.]);
        read.params.insert("variable".into(), Value::Text(coins));
        cube.graph.nodes.push(read);
    });
    let (mut project, root) = destination("destino-som", |_, _| {});
    let before = (project.clone(), files(&root));
    let error = import(
        &mut project,
        &root,
        &ModelImportRequest {
            folder: Some("Novos".into()),
            ..request(&from.file)
        },
    )
    .unwrap_err();
    assert!(
        error.starts_with("O modelo \"Bloco\" não pode ser importado: a lógica de nós das peças cita sons, cenas ou variáveis"),
        "{error}"
    );
    assert!(error.contains("peça Peça, nó "), "{error}");
    assert!(error.contains(": o som \"Pulo\""), "{error}");
    assert!(error.contains(": a cena \"Fase 2\""), "{error}");
    assert!(error.contains(": a variável \"Moedas\""), "{error}");
    assert!(!error.contains(&from.model), "no IDs: {error}");
    assert_eq!((project.clone(), files(&root)), before, "nothing written");

    // A scene the source project lacks is told without its ID.
    let mut change = Node::new("action.scene", [0., 0.]);
    let lost = new_id();
    change
        .params
        .insert("scene".into(), Value::Text(lost.clone()));
    let mut piece = Entity::new("Porta", Some(Primitive::Cube));
    piece.graph.nodes.push(change);
    let file = from.root.join("Porta.modelo.json");
    fs::write(
        &file,
        oxy_core::model_file::to_bytes(&new_id(), &[piece]).unwrap(),
    )
    .unwrap();
    let error = import(&mut project, &root, &request(&file)).unwrap_err();
    assert!(
        error.contains("peça Porta, nó ")
            && error.contains(": uma cena que o projeto de origem não tem"),
        "{error}"
    );
    assert!(!error.contains(&lost), "no IDs: {error}");
    assert_eq!((project, files(&root)), before, "nothing written");
    clean(&[&from.root, &root]);
}

#[test]
fn a_model_file_without_its_project_comes_only_when_it_needs_nothing_from_it() {
    let from = source("origem-solta", RED, |_, _| {});
    let lone = folder("solta");
    let file = lone.join("Bloco.modelo.json");
    fs::write(&file, fs::read(&from.file).unwrap()).unwrap();
    let (mut project, root) = destination("destino-solta", |_, _| {});
    let before = (project.clone(), files(&root));
    let error = import(&mut project, &root, &request(&file)).unwrap_err();
    assert!(
        error.contains(
            "as peças usam 1 textura, 1 superfície e o script Pista/porta.luau, que moram no \
             projeto onde o modelo foi feito, e nenhuma pasta acima de"
        ),
        "{error}"
    );
    assert!(error.contains("o arquivo sozinho não basta"), "{error}");
    assert_eq!((project.clone(), files(&root)), before);

    // A model that uses nothing of its project comes, and the answer says so.
    let plain = {
        let mut pieces = vec![Entity::new("Pedra", Some(Primitive::Sphere))];
        pieces[0].material.color = [0.5, 0.5, 0.5, 1.];
        oxy_core::model_file::to_bytes(&new_id(), &pieces).unwrap()
    };
    let file = lone.join("Pedra.modelo.json");
    fs::write(&file, plain).unwrap();
    let imported = import(&mut project, &root, &request(&file)).unwrap();
    assert_eq!(imported.name, "Pedra");
    assert_eq!(imported.source_project, None);
    assert!(
        imported.warnings[0].starts_with("Nenhuma pasta acima do arquivo tem um project.oxy.json"),
        "{:?}",
        imported.warnings
    );

    // Alone, node logic that names a sound is counted with what is missing.
    let mut play = Node::new("action.sound", [0., 0.]);
    play.params.insert("asset".into(), Value::Text(new_id()));
    let mut noisy = Entity::new("Sino", Some(Primitive::Cube));
    noisy.graph.nodes.push(play);
    let file = lone.join("Sino.modelo.json");
    fs::write(
        &file,
        oxy_core::model_file::to_bytes(&new_id(), &[noisy]).unwrap(),
    )
    .unwrap();
    let before = (project.clone(), files(&root));
    let error = import(&mut project, &root, &request(&file)).unwrap_err();
    assert!(
        error.contains("as peças usam lógica de nós que cita sons, cenas ou variáveis, que moram")
            && error.contains("o arquivo sozinho não basta"),
        "{error}"
    );
    assert_eq!((project.clone(), files(&root)), before);

    // Collision filters come, told that their groups' names stayed behind.
    let mut wall = Entity::new("Muro", Some(Primitive::Cube));
    let mut collider = Collider3d::default();
    collider.filter.category = 1 << 3;
    wall.physics3d = Some(collider);
    let file = lone.join("Muro.modelo.json");
    fs::write(
        &file,
        oxy_core::model_file::to_bytes(&new_id(), &[wall]).unwrap(),
    )
    .unwrap();
    let imported = import(&mut project, &root, &request(&file)).unwrap();
    assert!(
        imported
            .warnings
            .iter()
            .any(|w| w.starts_with("Os filtros de colisão das peças (Muro)")
                && w.contains("sem o projeto de origem")),
        "{:?}",
        imported.warnings
    );
    clean(&[&from.root, &lone, &root]);
}

#[test]
fn a_texture_or_surface_the_source_lacks_or_cannot_read_refuses_the_model() {
    let (mut project, root) = destination("destino-faltas", |_, _| {});
    let before = (project.clone(), files(&root));
    // The model file names IDs its project lacks (written directly: saving it there would
    // refuse them).
    let from = source("origem-faltas", RED, |_, _| {});
    let mut piece = Entity::new("Peça", Some(Primitive::Cube));
    piece.material.texture = Some(new_id());
    fs::write(
        &from.file,
        oxy_core::model_file::to_bytes(&from.model, &[piece]).unwrap(),
    )
    .unwrap();
    let error = import(&mut project, &root, &request(&from.file)).unwrap_err();
    assert!(
        error.contains("a peça Peça usa uma textura que o projeto de origem não tem"),
        "{error}"
    );
    assert_eq!((project.clone(), files(&root)), before, "nothing written");

    let mut piece = Entity::new("Peça", Some(Primitive::Cube));
    piece.physics3d = Some(Collider3d {
        surface: Some(new_id()),
        ..Default::default()
    });
    fs::write(
        &from.file,
        oxy_core::model_file::to_bytes(&from.model, &[piece]).unwrap(),
    )
    .unwrap();
    let error = import(&mut project, &root, &request(&from.file)).unwrap_err();
    assert!(
        error.contains("uma peça usa uma superfície física que o projeto de origem não tem"),
        "{error}"
    );
    assert_eq!((project.clone(), files(&root)), before, "nothing written");

    // The texture is there, but its PNG cannot be read.
    let broken = source("origem-png", RED, |_, _| {});
    fs::write(broken.root.join("Textura.png"), b"not a png").unwrap();
    let error = import(&mut project, &root, &request(&broken.file)).unwrap_err();
    assert!(
        error.contains(
            "a textura \"Textura\" do projeto de origem não pôde ser lida em Textura.png"
        ),
        "{error}"
    );
    assert_eq!((project, files(&root)), before, "nothing written");
    clean(&[&from.root, &broken.root, &root]);
}

#[test]
fn a_project_inside_this_projects_folder_is_another_project() {
    let (mut project, root) = destination("destino-aninhado", |_, _| {});
    let from = source_in(root.join("Sub"), RED, |_, _| {});
    let imported = import(&mut project, &root, &request(&from.file)).unwrap();
    assert_eq!(imported.source_project.as_deref(), Some("Escalada"));
    assert_eq!(imported.textures[0].how, How::Copied);
    // A model file in a folder of this project without a project file of its own is this
    // project's.
    put(
        &root,
        "Solto/Bloco.modelo.json",
        &fs::read(&from.file).unwrap(),
    );
    let error = import(
        &mut project,
        &root,
        &request(&root.join("Solto/Bloco.modelo.json")),
    )
    .unwrap_err();
    assert!(
        error.contains("o arquivo já está na pasta deste projeto")
            && error.contains("importe o original, de dentro da pasta daquele projeto"),
        "{error}"
    );
    clean(&[&root]);
}

#[test]
fn the_source_project_is_found_where_the_path_really_leads() {
    // Through `..`, the path passes by this project's folder but leads to a folder without a
    // project: not this project's file.
    let (mut project, root) = destination("destino-pontos", |_, _| {});
    let base = folder("pontos");
    let lone = base.join("Solta");
    let plain = {
        let pieces = vec![Entity::new("Pedra", Some(Primitive::Sphere))];
        oxy_core::model_file::to_bytes(&new_id(), &pieces).unwrap()
    };
    put(&lone, "Pedra.modelo.json", &plain);
    put(&root, "Modelos/leia.txt", b"");
    // root/Modelos/../../<base>/Solta/Pedra.modelo.json
    let around = root
        .join("Modelos")
        .join("..")
        .join("..")
        .join(base.file_name().unwrap())
        .join("Solta")
        .join("Pedra.modelo.json");
    let imported = import(&mut project, &root, &request(&around)).unwrap();
    assert_eq!(imported.name, "Pedra");
    assert_eq!(imported.source_project, None);

    // A junction to this project's folder leads into it: refused as this project's file.
    #[cfg(windows)]
    {
        put(&root, "Modelos/Bloco.modelo.json", &plain);
        let link = base.join("Atalho");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(root.join("Modelos"))
            .output()
            .is_ok_and(|out| out.status.success());
        if made {
            let error = import(
                &mut project,
                &root,
                &request(&link.join("Bloco.modelo.json")),
            )
            .unwrap_err();
            assert!(
                error.contains("o arquivo já está na pasta deste projeto"),
                "{error}"
            );
            // The junction goes alone (rmdir without /s), never what it points at.
            let _ = std::process::Command::new("cmd")
                .args(["/c", "rmdir"])
                .arg(&link)
                .output();
            assert!(root.join("Modelos/Bloco.modelo.json").is_file());
        }
    }
    clean(&[&root, &base]);
}

#[test]
fn ids_and_names_taken_here_get_free_ones_and_the_pieces_follow() {
    // Every place a piece names a texture or a surface follows the new IDs: the material and
    // the interface image, the collider, an attribute and a node's parameter.
    let from = source("origem-ids", RED, |project, cube| {
        let ice = project.surfaces[0].id.clone();
        let texture = project
            .assets
            .iter()
            .find(|a| a.kind == AssetKind::Texture)
            .unwrap()
            .id
            .clone();
        cube.attributes
            .insert("chão".into(), Value::Surface(Some(ice.clone())));
        let mut reference = Node::new("value.surface", [0., 0.]);
        reference
            .params
            .insert("value".into(), Value::Surface(Some(ice)));
        cube.graph.nodes.push(reference);
        cube.ui = Some(UiElement {
            texture: Some(texture),
            ..Default::default()
        });
    });
    let (mut project, root) = destination("destino-ids", |project, root| {
        // Another texture and surface with the source's IDs, and a model with its ID and name.
        put(root, "Pedra.png", &png(BLUE));
        project.assets.push(Asset {
            id: from.texture.clone(),
            name: "Pedra".into(),
            path: "Pedra.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
        let mut mud = SurfaceMaterial::preset(SurfacePreset::Mud);
        mud.id = from.surface.clone();
        project.surfaces.push(mud);
        let scene = project.start_scene.clone();
        let block = Entity::new("Bloco", Some(Primitive::Cube));
        let block_id = block.id.clone();
        project.scene_mut(&scene).unwrap().entities.push(block);
        project.save_model(&scene, &block_id, "Bloco").unwrap();
        project.assets.last_mut().unwrap().id = from.model.clone();
    });
    let imported = import(&mut project, &root, &request(&from.file)).unwrap();
    assert_eq!(imported.name, "Bloco 2");
    assert_eq!(imported.path, "Bloco 2.modelo.json");
    assert_ne!(imported.asset, from.model);
    assert!(
        imported.warnings.iter().any(|w| w
            == "Este projeto já tem um modelo chamado \"Bloco\"; o importado se chama \"Bloco 2\""),
        "{:?}",
        imported.warnings
    );
    assert!(
        imported.warnings.iter().any(|w| w
            .starts_with("O modelo \"Bloco\" deste projeto tem a mesma identidade do importado")),
        "{:?}",
        imported.warnings
    );
    let texture = texture_named(&project, "Textura");
    assert_ne!(texture.id, from.texture);
    let ice = project.surfaces.iter().find(|s| s.name == "Gelo").unwrap();
    assert_ne!(ice.id, from.surface);
    let piece = cube(&project, &imported.asset);
    assert_eq!(piece.material.texture, Some(texture.id.clone()));
    assert_eq!(piece.ui.as_ref().unwrap().texture, Some(texture.id.clone()));
    assert_eq!(piece.physics3d.unwrap().surface, Some(ice.id.clone()));
    let followed = Value::Surface(Some(ice.id.clone()));
    assert_eq!(piece.attributes["chão"], followed);
    assert_eq!(piece.graph.nodes[0].params["value"], followed);
    validate_project(&project).unwrap();
    // A name asked for that a model has takes a free one too.
    let again = import(
        &mut project,
        &root,
        &ModelImportRequest {
            name: Some("bloco".into()),
            ..request(&from.file)
        },
    )
    .unwrap();
    assert_eq!(again.name, "bloco 3");
    clean(&[&from.root, &root]);
}

#[test]
fn collision_groups_named_otherwise_here_are_told() {
    let from = source("origem-grupos", RED, |project, cube| {
        project.collision_groups.insert(3, "Inimigos".into());
        cube.physics3d.as_mut().unwrap().filter.category = 1 << 3;
    });
    let (mut project, root) = destination("destino-grupos", |project, _| {
        project.collision_groups.insert(4, "Portas".into());
    });
    let imported = import(&mut project, &root, &request(&from.file)).unwrap();
    let told: Vec<&String> = imported
        .warnings
        .iter()
        .filter(|w| w.starts_with("Os grupos de colisão são de cada projeto"))
        .collect();
    assert_eq!(told.len(), 1, "{:?}", imported.warnings);
    assert!(
        told[0].contains("os filtros das peças (Peça)")
            && told[0].contains("a posição 4 é \"Inimigos\" lá e \"Grupo 4\" aqui"),
        "{}",
        told[0]
    );
    assert!(
        !told[0].contains("Portas"),
        "only the positions used: {}",
        told[0]
    );

    // The default filter uses no group by name: nothing told.
    let plain = source("origem-sem-grupos", RED, |project, _| {
        project.collision_groups.insert(3, "Inimigos".into());
    });
    let (mut other, other_root) = destination("destino-sem-grupos", |_, _| {});
    let imported = import(&mut other, &other_root, &request(&plain.file)).unwrap();
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    clean(&[&from.root, &root, &plain.root, &other_root]);
}

#[test]
fn scripts_here_are_never_written_over() {
    let from = source("origem-scripts", RED, |_, _| {});
    let (mut project, root) = destination("destino-scripts", |_, root| {
        put(root, "Pista/porta.luau", b"-- outra porta\n");
        put(root, "Pista/util.luau", MODULE.as_bytes());
    });
    let imported = import(&mut project, &root, &request(&from.file)).unwrap();
    let scripts: Vec<(&str, How)> = imported
        .scripts
        .iter()
        .map(|s| (s.name.as_str(), s.how))
        .collect();
    assert_eq!(
        scripts,
        [
            ("Pista/porta.luau", How::Kept),
            ("Pista/util.luau", How::Present)
        ]
    );
    assert!(imported.files.iter().all(|f| !f.ends_with(".luau")));
    assert_eq!(
        fs::read_to_string(root.join("Pista/porta.luau")).unwrap(),
        "-- outra porta\n"
    );
    assert!(
        imported.warnings.iter().any(|w| w.starts_with(
            "O script Pista/porta.luau já existe neste projeto com outro conteúdo e não foi \
             substituído"
        )),
        "{:?}",
        imported.warnings
    );

    // A module the source lacks, and a require the import cannot follow, are told.
    let lacking = source("origem-sem-modulo", RED, |_, _| {});
    fs::remove_file(lacking.root.join("Pista/util.luau")).unwrap();
    fs::write(
        lacking.root.join("Pista/porta.luau"),
        "local nome = \"util\"\nlocal util = require(\"./\" .. nome)\nlocal outro = \
         require(\"./util\")\n",
    )
    .unwrap();
    let (mut other, other_root) = destination("destino-sem-modulo", |_, _| {});
    let imported = import(&mut other, &other_root, &request(&lacking.file)).unwrap();
    let scripts: Vec<(&str, How)> = imported
        .scripts
        .iter()
        .map(|s| (s.name.as_str(), s.how))
        .collect();
    assert_eq!(
        scripts,
        [
            ("Pista/porta.luau", How::Copied),
            ("Pista/util.luau", How::Missing)
        ]
    );
    assert!(
        imported.warnings.iter().any(|w| w
            == "O módulo Pista/util.luau, que um script do modelo requer, falta no projeto de \
                origem: não veio"),
        "{:?}",
        imported.warnings
    );
    assert!(
        imported
            .warnings
            .iter()
            .any(|w| w.starts_with("Pista/porta.luau, linha 2: um require com caminho montado")),
        "{:?}",
        imported.warnings
    );
    clean(&[&from.root, &root, &lacking.root, &other_root]);
}

#[test]
fn a_script_here_in_another_case_or_a_link_in_its_place_never_blocks_the_import() {
    let from = source("origem-grafia", RED, |_, _| {});
    let (mut project, root) = destination("destino-grafia", |_, root| {
        put(root, "pista/porta.luau", SCRIPT.as_bytes());
        put(root, "pista/util.luau", b"-- outro util\n");
    });
    // Only where the disk does not tell case apart, as on Windows.
    if root.join("PISTA/porta.luau").is_file() {
        let imported = import(&mut project, &root, &request(&from.file)).unwrap();
        let scripts: Vec<(&str, Option<&str>, How)> = imported
            .scripts
            .iter()
            .map(|s| (s.name.as_str(), s.was.as_deref(), s.how))
            .collect();
        assert_eq!(
            scripts,
            [
                ("pista/porta.luau", Some("Pista/porta.luau"), How::Present),
                ("pista/util.luau", Some("Pista/util.luau"), How::Kept),
            ]
        );
        assert!(
            imported.warnings.iter().any(|w| w.starts_with(
                "O script Pista/util.luau já existe neste projeto como pista/util.luau, com \
                 outro conteúdo"
            )),
            "{:?}",
            imported.warnings
        );
        assert!(imported.files.iter().all(|f| !f.ends_with(".luau")));
        assert_eq!(
            fs::read_to_string(root.join("pista/util.luau")).unwrap(),
            "-- outro util\n"
        );
        assert!(project.asset(&imported.asset).is_some());
    }

    // A folder where the script would go: kept, told, and the model comes.
    let (mut other, other_root) = destination("destino-pasta", |_, root| {
        fs::create_dir_all(root.join("Pista/porta.luau")).unwrap();
    });
    let imported = import(&mut other, &other_root, &request(&from.file)).unwrap();
    assert_eq!(imported.scripts[0].how, How::Kept);
    assert!(
        imported.warnings.iter().any(|w| w.starts_with(
            "No lugar do script Pista/porta.luau, este projeto já tem um atalho, uma pasta ou um \
             arquivo que a OXY não lê como script"
        )),
        "{:?}",
        imported.warnings
    );
    assert!(other_root.join("Pista/porta.luau").is_dir());
    assert!(other.asset(&imported.asset).is_some());

    // A link where the script would go, where the system lets links be made.
    #[cfg(windows)]
    {
        let (mut linked, linked_root) = destination("destino-atalho", |_, root| {
            put(root, "Outros/porta.luau", SCRIPT.as_bytes());
        });
        fs::create_dir_all(linked_root.join("Pista")).unwrap();
        if std::os::windows::fs::symlink_file(
            linked_root.join("Outros/porta.luau"),
            linked_root.join("Pista/porta.luau"),
        )
        .is_ok()
        {
            let imported = import(&mut linked, &linked_root, &request(&from.file)).unwrap();
            let porta = &imported.scripts[0];
            assert_eq!(
                (porta.name.as_str(), porta.how),
                ("Pista/porta.luau", How::Kept)
            );
            assert!(linked.asset(&imported.asset).is_some());
        }
        clean(&[&linked_root]);
    }
    clean(&[&from.root, &root, &other_root]);
}

#[test]
fn a_model_of_this_project_is_refused_and_a_write_that_fails_leaves_nothing() {
    let from = source("origem-propria", RED, |_, _| {});
    let mut same = from.project.clone();
    let error = import(&mut same, &from.root, &request(&from.file)).unwrap_err();
    assert!(
        error.contains("o arquivo já está na pasta deste projeto"),
        "{error}"
    );

    // Planned, then a folder appears where the image would go: nothing stays, and the project
    // is as it was.
    let (mut project, root) = destination("destino-falha", |_, _| {});
    let plan = model_import::plan(
        &project,
        &root,
        &ModelImportRequest {
            folder: Some("Modelos".into()),
            ..request(&from.file)
        },
    )
    .unwrap();
    assert_eq!(
        plan.answer().textures[0].path.as_deref(),
        Some("Modelos/Textura.png")
    );
    let before = (project.clone(), files(&root));
    let mut folders = 0;
    // The folders made, the journal cannot note the image.
    let error = model_import::apply(&mut project, &root, plan, &mut |making| match making {
        Making::File { .. } => Err("o registro não pôde ser gravado".into()),
        _ => {
            folders += 1;
            Ok(())
        }
    })
    .unwrap_err();
    assert_eq!(error, "o registro não pôde ser gravado");
    assert_eq!(folders, 2);
    assert_eq!((project, files(&root)), before, "nothing written");
    clean(&[&from.root, &root]);
}

#[test]
fn the_journal_notes_what_the_import_makes_for_the_undo_history() {
    use oxy_core::{edit_history::FileOp, journal::Creating};
    let from = source("origem-registro", RED, |_, _| {});
    let (mut project, root) = destination("destino-registro", |_, _| {});
    let mut known = KnownFiles::default();
    let mut creating = Creating::new(&root, &mut known, "Agente: Importar modelo");
    let imported =
        model_import::import_model(&mut project, &root, &request(&from.file), &mut |making| {
            creating.before(making)
        })
        .unwrap();
    let ops = creating.finish(true);
    let made: Vec<(String, Option<Id>)> = ops
        .iter()
        .filter_map(|op| match op {
            FileOp::Created { path, id, .. } => Some((path.clone(), id.clone())),
            FileOp::CreateDir { path } => Some((path.clone(), None)),
            _ => None,
        })
        .collect();
    assert_eq!(
        made,
        [
            ("Pista".to_owned(), None),
            ("Textura.png".to_owned(), Some(from.texture.clone())),
            ("Pista/porta.luau".to_owned(), None),
            ("Pista/util.luau".to_owned(), None),
        ]
    );
    assert_eq!(
        imported.files,
        ["Textura.png", "Pista/porta.luau", "Pista/util.luau"]
    );
    // Taken away again when the project that names them is not saved.
    model_import::remove_copies(&root, &imported);
    assert!(!root.join("Textura.png").exists() && !root.join("Pista").exists());
    clean(&[&from.root, &root]);
}

#[test]
fn a_project_of_the_old_layout_keeps_the_model_in_its_file() {
    let from = source("origem-antigo", RED, |_, _| {});
    let root = folder("destino-antigo");
    let mut project = editing::blank_project("Antigo", SceneKind::ThreeD).unwrap();
    persistence::save_project(&root.join("project.oxy.json"), &project).unwrap();
    let error = import(
        &mut project,
        &root,
        &ModelImportRequest {
            folder: Some("Modelos".into()),
            ..request(&from.file)
        },
    )
    .unwrap_err();
    assert!(error.contains("formato antigo"), "{error}");
    let imported = import(&mut project, &root, &request(&from.file)).unwrap();
    assert_eq!(imported.path, "");
    let texture = texture_named(&project, "Textura");
    assert_eq!(texture.path, format!("assets/{}.png", texture.id));
    assert_eq!(fs::read(root.join(&texture.path)).unwrap(), png(RED));
    persistence::save_project(&root.join("project.oxy.json"), &project).unwrap();
    let opened = persistence::load_project(&root.join("project.oxy.json")).unwrap();
    assert_eq!(pieces(&opened, &imported.asset).len(), 2);
    clean(&[&from.root, &root]);
}

#[test]
fn the_editor_gets_the_copied_pixels_and_never_relinks_a_texture_painted_and_not_saved() {
    let from = source("origem-pintada", RED, |_, _| {});
    // The same image on disk, but painted in the editor and not saved: copied, not relinked.
    let (mut project, root) = destination("destino-pintada", |project, root| {
        put(root, "Textura.png", &png(RED));
        project.assets.push(Asset {
            id: new_id(),
            name: "Textura".into(),
            path: "Textura.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
    });
    let painted = texture_named(&project, "Textura").id;
    let imported = import(
        &mut project,
        &root,
        &ModelImportRequest {
            unsaved: vec![painted.clone()],
            ..request(&from.file)
        },
    )
    .unwrap();
    let brought = &imported.textures[0];
    assert_eq!(
        (brought.how, brought.name.as_str()),
        (How::Copied, "Textura 2")
    );
    let copied = texture_named(&project, "Textura 2");
    assert_ne!(copied.id, painted);
    // The editor's texture cache takes the copy's pixels from the answer, not from the disk.
    assert_eq!(
        imported.images,
        [(copied.id.clone(), PaintImage::from_png(&png(RED)).unwrap())]
    );
    let told = serde_json::to_value(&imported).unwrap();
    assert!(
        told.get("images").is_none() && told.get("files").is_none(),
        "{told}"
    );
    clean(&[&from.root, &root]);
}

#[test]
fn the_tool_arguments_name_a_model_by_its_file() {
    use serde_json::json;
    let parse = ModelImportRequest::parse;
    // PNG, WAV and lists without models are the other import's.
    assert_eq!(parse(&json!({"path": "C:\\a\\pulo.wav"})), Ok(None));
    assert_eq!(parse(&json!({"paths": ["C:\\a\\b.png"]})), Ok(None));
    assert_eq!(
        parse(
            &json!({"path": " C:\\Jogos\\Bloco.MODELO.json ", "name": "Bloco", "folder": "/",
                      "scene": "Pista", "project": "C:\\Jogos"})
        ),
        Ok(Some(ModelImportRequest {
            path: " C:\\Jogos\\Bloco.MODELO.json ".into(),
            name: Some("Bloco".into()),
            folder: None,
            unsaved: Vec::new(),
        }))
    );
    let refused = |args: serde_json::Value, text: &str| {
        let error = parse(&args).unwrap_err();
        assert!(error.contains(text), "{error}");
    };
    refused(
        json!({"path": "C:\\a\\Bloco.modelo.json", "apply_to": "Porta"}),
        "apply_to não vale para modelos",
    );
    refused(
        json!({"path": "C:\\a\\Bloco.modelo.json", "kind": "texture"}),
        "kind vale para PNG e WAV",
    );
    refused(
        json!({"path": "C:\\a\\Bloco.modelo.json", "data_base64": "AA=="}),
        "não os dois",
    );
    refused(
        json!({"path": "C:\\a\\Bloco.modelo.json", "nome": "x"}),
        "campo `nome` desconhecido",
    );
    refused(
        json!({"path": "C:\\a\\Bloco.modelo.json", "name": 3}),
        "name inválido",
    );
    refused(
        json!({"paths": ["C:\\a\\b.png", {"path": "C:\\a\\Bloco.modelo.json"}]}),
        "paths[1] (o 2º arquivo) é um modelo",
    );
}

#[test]
fn a_model_copied_by_hand_says_why_it_cannot_be_placed_and_the_import_brings_it() {
    use oxy_core::command;
    let from = source("origem-copiado", RED, |_, _| {});
    // L08: the file copied into the other project's folder names a texture and a surface by IDs
    // that project lacks, so it opens unavailable.
    let (_, root) = destination("destino-copiado", |_, _| {});
    put(
        &root,
        "Copiado/Bloco.modelo.json",
        &fs::read(&from.file).unwrap(),
    );
    let (mut project, _) = persistence::open_project(&root.join("project.oxy.json")).unwrap();
    let scene = project.start_scene.clone();
    let copy = project
        .assets
        .iter()
        .find(|a| a.kind == AssetKind::Model)
        .unwrap()
        .clone();
    assert!(copy.model.is_none());
    for model in [copy.id.as_str(), "bloco"] {
        let place =
            command::parse(&serde_json::json!([{"op": "place_model", "model": model}])).unwrap();
        let error = command::apply(&mut project, &scene, &place)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("O modelo Bloco está indisponível")
                && error.contains(
                    "apague esta cópia com delete_asset e depois importe o .modelo.json original"
                )
                && error.contains("não apague nada"),
            "{error}"
        );
    }
    // The copy deleted first, the original, from its project, comes with what it needs, takes
    // the copy's name and ID, and places.
    let delete =
        command::parse(&serde_json::json!([{"op": "delete_asset", "asset": copy.id}])).unwrap();
    command::apply(&mut project, &scene, &delete).unwrap();
    let imported = import(&mut project, &root, &request(&from.file)).unwrap();
    assert_eq!(imported.name, "Bloco");
    assert_eq!(imported.asset, copy.id);
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    let place = command::parse(&serde_json::json!([
        {"op": "place_model", "model": imported.asset}
    ]))
    .unwrap();
    command::apply(&mut project, &scene, &place).unwrap();
    clean(&[&from.root, &root]);
}
