//! A model brought from another project for agents: the `.modelo.json` of a project of the tree
//! layout, imported into the project open here. The file holds only the pieces, which name
//! textures and surfaces by IDs whose names, files and values live in the project the model was
//! made in. That project is the nearest folder above the file with a project file, read without
//! writing anything there (the steps of opening that may write, finishing a stopped conversion
//! or setting a journal aside, are left out). Then:
//!
//! - a texture the pieces use is relinked to the one here with its name when the images are the
//!   same byte for byte; else its PNG is copied under a free name (Estúdio textures share default
//!   names such as "Textura") beside the model;
//! - a surface is relinked to the one here with its name (told when its values differ), else its
//!   definition is copied;
//! - node logic of a piece that names a sound, a scene or a variable refuses the model, with the
//!   list: the node graph is frozen, and those stay in their project;
//! - collision groups are per project by position: those whose names differ are told;
//! - the scripts the pieces attach, and the modules they require with a path written whole, are
//!   copied at the same paths when missing here; a file here with other content is kept and
//!   told, never written over.
//!
//! IDs (the model's, a texture's, a surface's) are kept while free here, as opening adopts a
//! model, and the pieces follow any that changes. [`plan`] checks everything and validates the
//! model in the project before anything is written; [`apply`] writes the folders, images and
//! scripts, all or none, and adds the assets. The model's own file is written by the next save,
//! as for a model saved here.
use crate::{
    asset_import::{self, Making},
    document::*,
    graph::{self, Reference},
    model_file, names,
    painting::PaintImage,
    persistence::{self, FileWrite, PROJECT_FILE, resolve_asset_path},
    script::{self, lexer::RequireKind},
    surface::SurfaceMaterial,
};
use serde::Serialize;
use serde_json::Value as Json;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
};

/// What to bring: the model's file and, optionally, the name and the folder it takes here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelImportRequest {
    /// Absolute path of a `.modelo.json` on this computer.
    pub path: String,
    /// The model's name here; by default the file's name. Taken by another model, the next
    /// free one ("Bloco 2") is used and told.
    pub name: Option<String>,
    /// In the tree layout, the folder of the model and of the images it brings (the root by
    /// default), made when missing.
    pub folder: Option<String>,
    /// Textures here whose files are not what the project shows (painted in the editor and not
    /// saved): never relinked to, since the bytes on disk say nothing of them.
    pub unsaved: Vec<Id>,
}

/// Whether `path` names a model's file (`.modelo.json`), however it is cased.
pub fn is_model_path(path: &str) -> bool {
    model_file::stem(&path.trim().replace('\\', "/")).is_some()
}

impl ModelImportRequest {
    /// The import of a model from oxy_import's arguments (`path`, `name`, `folder`; `scene` and
    /// `project` are the tool's), or none when they name no `.modelo.json`. A model in `paths`,
    /// or with an option only images and sounds take, is refused.
    pub fn parse(args: &Json) -> Result<Option<Self>, String> {
        if let Some(Json::Array(paths)) = args.get("paths") {
            let model = paths.iter().position(|entry| {
                entry
                    .as_str()
                    .or_else(|| entry.get("path").and_then(Json::as_str))
                    .is_some_and(is_model_path)
            });
            return match model {
                Some(i) => Err(format!(
                    "paths[{i}] (o {}º arquivo) é um modelo: importe cada .modelo.json sozinho, \
                     com path.",
                    i + 1
                )),
                None => Ok(None),
            };
        }
        let Some(path) = args
            .get("path")
            .and_then(Json::as_str)
            .filter(|path| is_model_path(path))
        else {
            return Ok(None);
        };
        for (key, value) in args.as_object().into_iter().flatten() {
            match key.as_str() {
                "path" | "name" | "folder" | "scene" | "project" | "paths" => {}
                _ if value.is_null() => {}
                "apply_to" => {
                    return Err(
                        "apply_to não vale para modelos: depois de importar, coloque o modelo \
                         numa cena com oxy_apply place_model."
                            .into(),
                    );
                }
                "kind" => {
                    return Err(
                        "kind vale para PNG e WAV; um .modelo.json importa sempre um modelo."
                            .into(),
                    );
                }
                "data_base64" => return Err("Informe path ou data_base64, não os dois.".into()),
                other => return Err(format!("Importação inválida: campo `{other}` desconhecido")),
            }
        }
        let text = |key: &str| -> Result<Option<String>, String> {
            match args.get(key) {
                None | Some(Json::Null) => Ok(None),
                Some(Json::String(text)) => Ok(Some(text.clone())),
                Some(_) => Err(format!("{key} inválido: use um texto.")),
            }
        };
        // The root is where the model goes without a folder ("" or "/" name it).
        let folder =
            text("folder")?.filter(|folder| !folder.trim().trim_matches(['/', '\\']).is_empty());
        Ok(Some(Self {
            path: path.to_owned(),
            name: text("name")?,
            folder,
            unsaved: Vec::new(),
        }))
    }
}

/// Why a folder is refused in the old layout, which keeps models inside the project file.
const LEGACY_FOLDER: &str = "Este projeto ainda está no formato antigo, sem pastas, e os modelos \
    ficam dentro do arquivo do projeto: importe sem folder (a gravação organiza o projeto em \
    pastas, com uma cópia completa antes) e depois leve o modelo para a pasta com oxy_apply move";

/// What happened to a texture, a surface or a script the model uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// The pieces use the one this project has with that name.
    Relinked,
    /// Brought from the other project.
    Copied,
    /// A script this project has already, with the same content.
    Present,
    /// A script this project has with other content, kept as it is.
    Kept,
    /// A script the other project lacks: not brought.
    Missing,
}

/// A texture, surface or script the model uses, as the answer tells it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Brought {
    /// Its name here (a script's path).
    pub name: String,
    /// Its name in the other project, when it differs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
    pub how: How,
    /// The file of a texture copied, from the project's folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// What an import of a model added, as the tool answers it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModelImported {
    pub asset: Id,
    pub name: String,
    pub kind: &'static str,
    /// The model's file, from the project's folder (written by the next save); empty in the
    /// old layout, which keeps models in the project file.
    pub path: String,
    /// The name of the project the model came from, when one was found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_project: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub textures: Vec<Brought>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub surfaces: Vec<Brought>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scripts: Vec<Brought>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// The folders the import made, each before those inside it.
    #[serde(skip)]
    pub made: Vec<String>,
    /// The files the import wrote (images and scripts), from the project's folder.
    #[serde(skip)]
    pub files: Vec<String>,
    /// The pixels of each texture copied, by its asset, for the editor's texture cache.
    #[serde(skip)]
    pub images: Vec<(Id, PaintImage)>,
}

impl ModelImported {
    /// The model's and the copied textures' names and files as `project` has them now: a save
    /// that organized an old project in folders gave them new ones.
    pub fn follow(&mut self, project: &Project) {
        if let Some(asset) = project.asset(&self.asset) {
            self.name.clone_from(&asset.name);
            self.path.clone_from(&asset.path);
        }
        // The copies are told in the order their images were kept.
        let copied = self
            .textures
            .iter_mut()
            .filter(|texture| texture.how == How::Copied);
        for (texture, (id, _)) in copied.zip(&self.images) {
            if let Some(asset) = project.asset(id) {
                texture.name.clone_from(&asset.name);
                texture.path = Some(asset.path.clone());
            }
        }
    }
}

/// A texture to copy: the asset it becomes, the PNG's bytes and its pixels.
#[derive(Clone, Debug)]
struct TextureCopy {
    asset: Asset,
    bytes: Vec<u8>,
    image: PaintImage,
}

/// An import checked against a project, ready for [`apply`]: nothing of it is written yet.
#[derive(Clone, Debug)]
pub struct ModelImportPlan {
    model: Asset,
    textures: Vec<TextureCopy>,
    surfaces: Vec<SurfaceMaterial>,
    /// Scripts to create: path and text.
    scripts: Vec<(String, String)>,
    /// Folders to make, each before those inside it.
    folders: Vec<String>,
    answer: ModelImported,
}
impl ModelImportPlan {
    /// The answer [`apply`] gives, without the files written.
    pub fn answer(&self) -> &ModelImported {
        &self.answer
    }
}

/// What the pieces of a model use that lives in its project.
#[derive(Default)]
struct Uses {
    textures: Vec<Id>,
    surfaces: Vec<Id>,
    scripts: Vec<String>,
    /// Node parameters naming a scene, a sound or a variable: piece, node label, kind, ID.
    named: Vec<(String, String, Reference, String)>,
    /// The collision filters that differ from the default: piece, category, mask.
    filters: Vec<(String, u32, u32)>,
}

fn push_new<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if !list.contains(&item) {
        list.push(item);
    }
}

fn uses_of(pieces: &[Entity]) -> Uses {
    let mut uses = Uses::default();
    let default = crate::physics3d::CollisionFilter::default();
    for piece in pieces {
        for texture in [
            piece.material.texture.as_ref(),
            piece.ui.as_ref().and_then(|u| u.texture.as_ref()),
        ]
        .into_iter()
        .flatten()
        {
            push_new(&mut uses.textures, texture.clone());
        }
        for surface in [
            piece.physics3d.as_ref().and_then(|c| c.surface.as_ref()),
            piece
                .character3d
                .as_ref()
                .and_then(|c| c.body.surface.as_ref()),
        ]
        .into_iter()
        .flatten()
        {
            push_new(&mut uses.surfaces, surface.clone());
        }
        for value in piece
            .attributes
            .values()
            .chain(piece.graph.nodes.iter().flat_map(|n| n.params.values()))
        {
            if let Some(surface) = value.surface() {
                push_new(&mut uses.surfaces, surface.to_owned());
            }
        }
        for attached in &piece.scripts {
            push_new(&mut uses.scripts, attached.path.clone());
        }
        for node in &piece.graph.nodes {
            for (param, reference, _) in graph::node_references(node) {
                let id = node.text(param.id);
                if !id.is_empty()
                    && matches!(
                        reference,
                        Reference::Scene | Reference::Audio | Reference::Variable
                    )
                {
                    let label = graph::definition(&node.operation).map_or("", |d| d.label);
                    uses.named.push((
                        piece.name.clone(),
                        label.to_owned(),
                        reference,
                        id.to_owned(),
                    ));
                }
            }
        }
        for filter in [
            piece.physics3d.as_ref().map(|c| &c.filter),
            piece.character3d.as_ref().map(|c| &c.body.filter),
        ]
        .into_iter()
        .flatten()
        {
            if filter.category != default.category || filter.mask != default.mask {
                uses.filters
                    .push((piece.name.clone(), filter.category, filter.mask));
            }
        }
    }
    uses
}

/// The refusal of the model `name`: why, after what is refused.
fn refusal(name: &str, why: impl std::fmt::Display) -> String {
    format!("O modelo \"{name}\" não pode ser importado: {why}")
}

/// The nearest folder above `file` (its own folder first) with a project file.
fn source_root(file: &Path) -> Option<PathBuf> {
    file.parent()?
        .ancestors()
        .find(|folder| folder.join(PROJECT_FILE).is_file())
        .map(Path::to_owned)
}

/// The project in the folder `root`, read from its project file without writing anything: the
/// file converted in memory and, in the tree layout, each image's and sound's name taken from
/// its file, as opening names them. Models' pieces are not read.
fn read_source(root: &Path) -> Result<Project, String> {
    let file = root.join(PROJECT_FILE);
    let meta = std::fs::metadata(&file)
        .map_err(|e| format!("o projeto {} não pôde ser lido ({e})", shown(root)))?;
    if meta.len() > persistence::DOCUMENT_LIMIT {
        return Err(format!(
            "o arquivo do projeto {} passa do tamanho que a OXY lê",
            shown(root)
        ));
    }
    let bytes = std::fs::read(&file)
        .map_err(|e| format!("o projeto {} não pôde ser lido ({e})", shown(root)))?;
    let (mut project, _) = crate::migration::read_report(&bytes)
        .map_err(|e| format!("o projeto {} não pôde ser lido ({e})", shown(root)))?;
    if project.layout == Layout::Tree {
        for asset in &mut project.assets {
            if asset.kind != AssetKind::Model
                && let Some(name) = persistence::name_of(&asset.path, asset.kind)
            {
                asset.name = name;
            }
        }
    }
    Ok(project)
}

fn shown(path: &Path) -> String {
    crate::fs_ops::shown(path)
}

/// Whether `a` and `b` are the same folder, as the system resolves them.
fn same_folder(a: &Path, b: &Path) -> bool {
    let a = asset_import::real(&asset_import::normalized(a));
    let b = asset_import::real(&asset_import::normalized(b));
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// How a node's reference reads in the list of a refusal, by the name it has in `source`.
fn named_line(
    source: Option<&Project>,
    (piece, label, reference, id): &(String, String, Reference, String),
) -> String {
    let what = match reference {
        Reference::Scene => match source.and_then(|s| s.scene(id)) {
            Some(scene) => format!("a cena \"{}\"", scene.name),
            None => "uma cena que o projeto de origem não tem".to_owned(),
        },
        Reference::Audio => match source.and_then(|s| s.asset(id)) {
            Some(sound) => format!("o som \"{}\"", sound.name),
            None => "um som que o projeto de origem não tem".to_owned(),
        },
        _ => match source.and_then(|s| crate::variables::get(s, id)) {
            Some(variable) => format!("a variável \"{}\"", variable.name),
            None => "uma variável que o projeto de origem não tem".to_owned(),
        },
    };
    format!("peça {piece}, nó {label}: {what}")
}

/// The names of a surface's values that differ between `a` and `b`.
fn surface_differences(a: &SurfaceMaterial, b: &SurfaceMaterial) -> Vec<&'static str> {
    let mut differ = Vec::new();
    if a.friction != b.friction {
        differ.push("atrito");
    }
    if a.traction != b.traction {
        differ.push("tração");
    }
    if a.speed_multiplier != b.speed_multiplier {
        differ.push("multiplicador de velocidade");
    }
    if a.conveyor != b.conveyor || a.conveyor_space != b.conveyor_space {
        differ.push("esteira");
    }
    differ
}

/// `name` or, while a texture of `project` has it, the first of "name 2", "name 3"… none has.
fn free_texture_name(project: &Project, name: &str) -> String {
    let taken = |wanted: &str| {
        project.assets.iter().any(|a| {
            a.kind == AssetKind::Texture && a.name.trim().to_lowercase() == wanted.to_lowercase()
        })
    };
    let name = name.trim();
    if !taken(name) {
        return name.to_owned();
    }
    (2..)
        .map(|number| format!("{name} {number}"))
        .find(|free| !taken(free))
        .expect("a free number")
}

/// `id` while `taken` lacks it, else a new one; the one answered is taken.
fn free_id(id: &str, taken: &mut HashSet<Id>) -> Id {
    let id = if taken.contains(id) {
        new_id()
    } else {
        id.to_owned()
    };
    taken.insert(id.clone());
    id
}

/// The name and file a model called `wanted` takes in `project`, saved at `root`, in `folder`:
/// `wanted` or the first free "wanted 2"…, free among the models' names and, in the tree
/// layout, among the assets' paths and the files of the folder.
fn model_place(
    project: &Project,
    root: &Path,
    wanted: &str,
    folder: &str,
) -> Result<(String, String), String> {
    let tree = project.layout == Layout::Tree;
    let path_of =
        |name: &str| crate::journal::join(folder, &format!("{name}{}", model_file::EXTENSION));
    let free = |name: &str| {
        if project.model_named(name).is_some() {
            return false;
        }
        if !tree {
            return true;
        }
        let path = path_of(name);
        !project
            .assets
            .iter()
            .any(|a| names::same_name(&a.path, &path))
            && !resolve_asset_path(root, &path)
                .is_ok_and(|file| std::fs::symlink_metadata(file).is_ok())
    };
    let name = (1..)
        .map(|n: usize| {
            if n == 1 {
                wanted.to_owned()
            } else {
                format!("{wanted} {n}")
            }
        })
        .find(|name| free(name))
        .expect("a free name");
    if !tree {
        return Ok((name, String::new()));
    }
    let path = path_of(&name);
    names::check_path(&path).map_err(|why| format!("Nome de modelo inválido: {why}"))?;
    Ok((name, path))
}

/// Points the pieces' textures and surfaces at the IDs they take here.
fn remap(pieces: &mut [Entity], textures: &HashMap<Id, Id>, surfaces: &HashMap<Id, Id>) {
    let swap = |id: &mut Id, map: &HashMap<Id, Id>| {
        if let Some(new) = map.get(id.as_str()) {
            id.clone_from(new);
        }
    };
    for piece in pieces {
        piece.model_source = None;
        if let Some(texture) = &mut piece.material.texture {
            swap(texture, textures);
        }
        if let Some(texture) = piece.ui.as_mut().and_then(|u| u.texture.as_mut()) {
            swap(texture, textures);
        }
        if let Some(surface) = piece.physics3d.as_mut().and_then(|c| c.surface.as_mut()) {
            swap(surface, surfaces);
        }
        if let Some(surface) = piece
            .character3d
            .as_mut()
            .and_then(|c| c.body.surface.as_mut())
        {
            swap(surface, surfaces);
        }
        let values = piece.attributes.values_mut().chain(
            piece
                .graph
                .nodes
                .iter_mut()
                .flat_map(|n| n.params.values_mut()),
        );
        for value in values {
            if let Value::Surface(Some(surface)) = value {
                swap(surface, surfaces);
            }
        }
    }
}

/// Reads the model `request` names and checks its import into `project`, saved in the folder
/// `root`: everything the model uses is found in its project, matched with what `project` has,
/// and the model validated in `project` with it. Nothing is written; the refusal says why, in
/// the words people read.
pub fn plan(
    project: &Project,
    root: &Path,
    request: &ModelImportRequest,
) -> Result<ModelImportPlan, String> {
    let file = asset_import::local_disk_path(&request.path, false)?;
    let stem = model_file::stem(&file.to_string_lossy().replace('\\', "/"))
        .map(str::to_owned)
        .ok_or_else(|| {
            format!(
                "Só se importam modelos de arquivos .modelo.json, não {}.",
                request.path.trim()
            )
        })?;
    let meta = std::fs::metadata(file)
        .map_err(|e| format!("Não foi possível abrir {}: {e}", file.display()))?;
    if !meta.is_file() {
        return Err(format!("{} não é um arquivo.", file.display()));
    }
    if meta.len() > model_file::MAX_BYTES {
        return Err(format!("{}: tem mais de 64 MB", file.display()));
    }
    let bytes =
        std::fs::read(file).map_err(|e| format!("Não foi possível ler {}: {e}", file.display()))?;
    let (file_id, mut pieces) =
        model_file::from_bytes(&bytes).map_err(|why| format!("{}: {why}", file.display()))?;
    let wanted = match &request.name {
        Some(name) => names::check_name(name).map_err(|why| format!("Nome inválido: {why}"))?,
        None => names::fitted_name(&stem, "Modelo"),
    };
    let tree = project.layout == Layout::Tree;
    if !tree && request.folder.is_some() {
        return Err(LEGACY_FOLDER.into());
    }

    // The folders above the file as the system resolves them: a path through `..` or a link
    // leads to the project the file really is in.
    let found = source_root(&asset_import::real(&asset_import::normalized(file)));
    if let Some(found) = &found
        && same_folder(found, root)
    {
        return Err(refusal(
            &wanted,
            "o arquivo já está na pasta deste projeto, e a importação traz modelos de outro \
             projeto. Se ele foi copiado à mão de outro projeto, importe o original, de dentro \
             da pasta daquele projeto",
        ));
    }
    let uses = uses_of(&pieces);
    let source = match &found {
        Some(found) => Some(read_source(found).map_err(|why| refusal(&wanted, why))?),
        None => None,
    };
    let mut warnings = Vec::new();
    if source.is_none() {
        let mut what = Vec::new();
        let count = |n: usize, one: &str, many: &str| {
            if n == 1 {
                format!("1 {one}")
            } else {
                format!("{n} {many}")
            }
        };
        if !uses.textures.is_empty() {
            what.push(count(uses.textures.len(), "textura", "texturas"));
        }
        if !uses.surfaces.is_empty() {
            what.push(count(uses.surfaces.len(), "superfície", "superfícies"));
        }
        match uses.scripts.as_slice() {
            [] => {}
            [one] => what.push(format!("o script {one}")),
            many => what.push(format!("os scripts {}", many.join(", "))),
        }
        if !uses.named.is_empty() {
            what.push("lógica de nós que cita sons, cenas ou variáveis".to_owned());
        }
        if let Some(last) = what.pop() {
            let listed = if what.is_empty() {
                last
            } else {
                format!("{} e {last}", what.join(", "))
            };
            return Err(refusal(
                &wanted,
                format!(
                    "as peças usam {listed}, que moram no projeto onde o modelo foi feito, e \
                     nenhuma pasta acima de {} tem um {PROJECT_FILE}: o arquivo sozinho não \
                     basta. Importe o modelo de dentro da pasta do projeto dele",
                    file.display()
                ),
            ));
        }
        warnings.push(format!(
            "Nenhuma pasta acima do arquivo tem um {PROJECT_FILE}; o modelo veio só com o arquivo, \
             porque as peças não usam texturas, superfícies nem scripts"
        ));
    }
    if !uses.named.is_empty() {
        let list: Vec<String> = uses
            .named
            .iter()
            .map(|named| named_line(source.as_ref(), named))
            .collect();
        return Err(refusal(
            &wanted,
            format!(
                "a lógica de nós das peças cita sons, cenas ou variáveis do projeto de origem, \
                 que ficam lá: {}. Troque esses nós por um script (audio.play, scene.change, \
                 vars.get) ou tire-os do modelo no projeto de origem, e importe de novo",
                list.join("; ")
            ),
        ));
    }

    // Matched against a copy of the project that takes each addition as it is planned.
    let mut copy = project.clone();
    let mut taken = persistence::identifiers(&copy);
    let (folder, mut folders) = if tree {
        asset_import::folder_of(root, request.folder.as_deref().unwrap_or_default())?
    } else {
        (String::new(), Vec::new())
    };

    let mut textures = Vec::new();
    let mut texture_map = HashMap::new();
    let mut texture_lines = Vec::new();
    if let (Some(source), Some(source_root)) = (&source, &found) {
        for id in &uses.textures {
            let Some(original) = source.asset(id).filter(|a| a.kind == AssetKind::Texture) else {
                let piece = pieces
                    .iter()
                    .find(|p| {
                        p.material.texture.as_deref() == Some(id)
                            || p.ui.as_ref().and_then(|u| u.texture.as_deref()) == Some(id)
                    })
                    .map_or("", |p| p.name.as_str());
                return Err(refusal(
                    &wanted,
                    format!(
                        "a peça {piece} usa uma textura que o projeto de origem não tem; abra o \
                         modelo lá e escolha a textura de novo"
                    ),
                ));
            };
            let (bytes, image) =
                read_texture(source_root, original).map_err(|why| refusal(&wanted, why))?;
            let same_name = copy.assets.iter().find(|a| {
                a.kind == AssetKind::Texture
                    && a.name.trim().to_lowercase() == original.name.trim().to_lowercase()
            });
            let equal = same_name.is_some_and(|here| {
                !request.unsaved.contains(&here.id)
                    && textures
                        .iter()
                        .find(|t: &&TextureCopy| t.asset.id == here.id)
                        .map(|t| t.bytes.clone())
                        .or_else(|| {
                            resolve_asset_path(root, &here.path)
                                .ok()
                                .and_then(|path| std::fs::read(path).ok())
                        })
                        .is_some_and(|here| here == bytes)
            });
            if let (Some(here), true) = (same_name, equal) {
                texture_map.insert(id.clone(), here.id.clone());
                texture_lines.push(Brought {
                    name: here.name.clone(),
                    was: (here.name != original.name).then(|| original.name.clone()),
                    how: How::Relinked,
                    path: None,
                });
                continue;
            }
            let new = free_id(id, &mut taken);
            let (name, path) = if tree {
                persistence::new_asset_file_in(
                    &copy,
                    Some(root),
                    &new,
                    &original.name,
                    AssetKind::Texture,
                    &folder,
                )
            } else {
                (
                    free_texture_name(&copy, &original.name),
                    format!("assets/{new}.png"),
                )
            };
            if let Some(here) = same_name {
                warnings.push(format!(
                    "A textura \"{}\" veio como \"{name}\": este projeto já tem uma \"{}\" com \
                     outra imagem, que continua como está",
                    original.name, here.name
                ));
            }
            let asset = Asset {
                id: new.clone(),
                name: name.clone(),
                path: path.clone(),
                kind: AssetKind::Texture,
                model: None,
            };
            copy.assets.push(asset.clone());
            texture_map.insert(id.clone(), new);
            texture_lines.push(Brought {
                name: name.clone(),
                was: (name != original.name).then(|| original.name.clone()),
                how: How::Copied,
                path: Some(path),
            });
            textures.push(TextureCopy {
                asset,
                bytes,
                image,
            });
        }
    }

    let mut surfaces = Vec::new();
    let mut surface_map = HashMap::new();
    let mut surface_lines = Vec::new();
    if let Some(source) = &source {
        for id in &uses.surfaces {
            let Some(original) = source.surfaces.iter().find(|s| &s.id == id) else {
                return Err(refusal(
                    &wanted,
                    "uma peça usa uma superfície física que o projeto de origem não tem; abra o \
                     modelo lá e escolha a superfície de novo",
                ));
            };
            let wanted_name = original.name.trim().to_lowercase();
            if let Some(here) = copy
                .surfaces
                .iter()
                .find(|s| s.name.trim().to_lowercase() == wanted_name)
            {
                let differ = surface_differences(original, here);
                if !differ.is_empty() {
                    warnings.push(format!(
                        "A superfície \"{}\" deste projeto passou a valer para as peças, mas os \
                         valores dela diferem dos do projeto de origem ({}); confira-a em \
                         Superfícies",
                        here.name,
                        differ.join(", ")
                    ));
                }
                surface_map.insert(id.clone(), here.id.clone());
                surface_lines.push(Brought {
                    name: here.name.clone(),
                    was: (here.name != original.name).then(|| original.name.clone()),
                    how: How::Relinked,
                    path: None,
                });
                continue;
            }
            let mut surface = original.clone();
            surface.id = free_id(id, &mut taken);
            surface_map.insert(id.clone(), surface.id.clone());
            surface_lines.push(Brought {
                name: surface.name.clone(),
                was: None,
                how: How::Copied,
                path: None,
            });
            copy.surfaces.push(surface.clone());
            surfaces.push(surface);
        }
    }
    remap(&mut pieces, &texture_map, &surface_map);

    if let Some(source) = &source {
        let mut bits = 0u32;
        for (_, category, mask) in &uses.filters {
            bits |= category;
            if *mask != u32::MAX {
                bits = u32::MAX;
            }
        }
        let differ: Vec<String> = (0..32u8)
            .filter(|bit| bits & (1 << bit) != 0)
            .filter(|bit| source.collision_group_label(*bit) != copy.collision_group_label(*bit))
            .map(|bit| {
                format!(
                    "a posição {} é \"{}\" lá e \"{}\" aqui",
                    bit + 1,
                    source.collision_group_label(bit),
                    copy.collision_group_label(bit)
                )
            })
            .collect();
        if !differ.is_empty() {
            warnings.push(format!(
                "Os grupos de colisão são de cada projeto, pela posição, e os filtros das peças \
                 ({}) usam posições com outros nomes neste projeto: {}. Confira os filtros das \
                 peças ou dê os mesmos nomes aos grupos",
                piece_names(&uses.filters),
                differ.join("; ")
            ));
        }
    } else if !uses.filters.is_empty() {
        warnings.push(format!(
            "Os filtros de colisão das peças ({}) usam grupos pela posição, e sem o projeto de \
             origem a OXY não sabe que nomes eles tinham lá; confira-os neste projeto",
            piece_names(&uses.filters)
        ));
    }

    let mut scripts = Vec::new();
    let mut script_lines = Vec::new();
    if let Some(found) = &found
        && !uses.scripts.is_empty()
    {
        let sources = persistence::load_scripts(found).map_err(|e| {
            refusal(
                &wanted,
                format!("os scripts do projeto de origem não puderam ser lidos ({e})"),
            )
        })?;
        let attached: BTreeSet<&str> = uses.scripts.iter().map(String::as_str).collect();
        let used = script::used_scripts(&sources, uses.scripts.iter().cloned());
        // The scripts the pieces attach first, then the modules, each in path order.
        let ordered = uses
            .scripts
            .iter()
            .cloned()
            .chain(used.into_iter().filter(|p| !attached.contains(p.as_str())));
        for path in ordered {
            let module = !attached.contains(path.as_str());
            let what = if module {
                format!("O módulo {path}, que um script do modelo requer,")
            } else {
                format!("O script {path}")
            };
            let Some(text) = sources
                .known(&path)
                .and_then(|known| sources.get(known))
                .map(|file| file.text.clone())
            else {
                let why = sources
                    .known(&path)
                    .and_then(|known| sources.unreadable.get(known))
                    .or_else(|| sources.unreadable.get(&path))
                    .map_or_else(
                        || "falta no projeto de origem".to_owned(),
                        |why| format!("não pôde ser lido no projeto de origem ({why})"),
                    );
                warnings.push(format!("{what} {why}: não veio"));
                script_lines.push(Brought {
                    name: path,
                    was: None,
                    how: How::Missing,
                    path: None,
                });
                continue;
            };
            for require in script::lexer::requires(&text) {
                if !matches!(require.kind, RequireKind::Literal { .. }) {
                    warnings.push(format!(
                        "{path}, linha {}: um require com caminho montado, ou require passado \
                         adiante, não é seguido; traga à mão os módulos que ele usa",
                        require.line
                    ));
                }
            }
            match persistence::read_script(root, &path) {
                Ok(Some(here)) if here == text => script_lines.push(Brought {
                    name: path,
                    was: None,
                    how: How::Present,
                    path: None,
                }),
                Ok(Some(_)) => {
                    warnings.push(format!(
                        "O script {path} já existe neste projeto com outro conteúdo e não foi \
                         substituído: as peças usam o deste projeto; compare-o com o do projeto \
                         de origem"
                    ));
                    script_lines.push(Brought {
                        name: path,
                        was: None,
                        how: How::Kept,
                        path: None,
                    });
                }
                Ok(None) => {
                    // Something may have the script's name here all the same: the file in
                    // another case (the disk does not tell case apart, and scripts are found
                    // without regard to it), or a link, a folder or a file the tree leaves out.
                    // It is never written over.
                    let there = crate::project_tree::outside_reason(root, &path)
                        .is_none()
                        .then(|| resolve_asset_path(root, &path).ok())
                        .flatten()
                        .and_then(|file| std::fs::symlink_metadata(file).ok());
                    if let Some(meta) = there {
                        let disk = if meta.file_type().is_symlink() {
                            path.clone()
                        } else {
                            names::disk_case(root, &path).unwrap_or_else(|_| path.clone())
                        };
                        let was = (disk != path).then(|| path.clone());
                        let here = match was {
                            Some(_) => persistence::read_script(root, &disk).ok().flatten(),
                            None => None,
                        };
                        let how = match here {
                            Some(here) if here == text => How::Present,
                            Some(_) => {
                                warnings.push(format!(
                                    "O script {path} já existe neste projeto como {disk}, com \
                                     outro conteúdo, e não foi substituído: as peças usam o \
                                     deste projeto; compare-o com o do projeto de origem"
                                ));
                                How::Kept
                            }
                            None => {
                                warnings.push(format!(
                                    "No lugar do script {path}, este projeto já tem um atalho, \
                                     uma pasta ou um arquivo que a OXY não lê como script; a \
                                     importação não o substituiu"
                                ));
                                How::Kept
                            }
                        };
                        script_lines.push(Brought {
                            name: disk,
                            was,
                            how,
                            path: None,
                        });
                        continue;
                    }
                    let parent = path.rsplit_once('/').map_or("", |(folder, _)| folder);
                    let place = asset_import::folder_of(root, parent).and_then(|(_, missing)| {
                        match crate::project_tree::outside_reason(root, &path) {
                            Some(why) => Err(why),
                            None => Ok(missing),
                        }
                    });
                    match place {
                        Ok(missing) => {
                            for folder in missing {
                                if !folders.iter().any(|f| names::same_name(f, &folder)) {
                                    folders.push(folder);
                                }
                            }
                            scripts.push((path.clone(), text));
                            script_lines.push(Brought {
                                name: path,
                                was: None,
                                how: How::Copied,
                                path: None,
                            });
                        }
                        Err(why) => {
                            warnings.push(format!("{what} não veio: {why}"));
                            script_lines.push(Brought {
                                name: path,
                                was: None,
                                how: How::Missing,
                                path: None,
                            });
                        }
                    }
                }
                Err(error) => {
                    warnings.push(format!(
                        "O script {path} deste projeto não pôde ser lido ({error}); a importação \
                         não o substituiu"
                    ));
                    script_lines.push(Brought {
                        name: path,
                        was: None,
                        how: How::Kept,
                        path: None,
                    });
                }
            }
        }
    }

    let (name, path) = model_place(&copy, root, &wanted, &folder)?;
    if name != wanted {
        warnings.push(format!(
            "Este projeto já tem um modelo chamado \"{wanted}\"; o importado se chama \"{name}\""
        ));
    }
    if let Some(holder) = project
        .asset(&file_id)
        .filter(|a| a.kind == AssetKind::Model)
    {
        warnings.push(format!(
            "O modelo \"{}\" deste projeto tem a mesma identidade do importado (talvez seja uma \
             importação anterior dele); o importado ganhou outra, e os dois são modelos à parte; \
             para atualizar o antigo: place_model do importado, save_model dessa cópia com replace \
             no antigo, e depois delete_entities da cópia e delete_asset do importado",
            holder.name
        ));
    }
    let id = free_id(&file_id, &mut taken);
    let model = Asset {
        id: id.clone(),
        name: name.clone(),
        path: path.clone(),
        kind: AssetKind::Model,
        model: Some(pieces),
    };
    copy.assets.push(model.clone());
    validate_model(&copy, &model)
        .and_then(|()| validate_project(&copy))
        .map_err(|error| refusal(&wanted, format!("ele não serve neste projeto: {error}")))?;
    Ok(ModelImportPlan {
        model,
        textures,
        surfaces,
        scripts,
        folders,
        answer: ModelImported {
            asset: id,
            name,
            kind: "model",
            path,
            source_project: source.map(|s| s.name),
            textures: texture_lines,
            surfaces: surface_lines,
            scripts: script_lines,
            warnings,
            made: Vec::new(),
            files: Vec::new(),
            images: Vec::new(),
        },
    })
}

/// Up to five names of the pieces of `filters`, for messages.
fn piece_names(filters: &[(String, u32, u32)]) -> String {
    let mut listed: Vec<&str> = Vec::new();
    for (piece, _, _) in filters {
        if !listed.contains(&piece.as_str()) {
            listed.push(piece);
        }
    }
    let more = listed.len().saturating_sub(5);
    let mut text = listed[..listed.len().min(5)].join(", ");
    if more > 0 {
        text.push_str(&format!(" e mais {more}"));
    }
    text
}

/// The PNG of the texture `asset` of the project at `root`, read and decoded.
fn read_texture(root: &Path, asset: &Asset) -> Result<(Vec<u8>, PaintImage), String> {
    let unreadable = |why: String| {
        format!(
            "a textura \"{}\" do projeto de origem não pôde ser lida em {} ({why}); abra o \
             projeto de origem na OXY para conferi-la",
            asset.name, asset.path
        )
    };
    let file = resolve_asset_path(root, &asset.path).map_err(|e| unreadable(e.to_string()))?;
    let meta = std::fs::metadata(&file).map_err(|e| unreadable(e.to_string()))?;
    if meta.len() > asset_import::MAX_FILE_BYTES {
        return Err(unreadable(format!(
            "tem mais de {} MB",
            asset_import::MAX_FILE_BYTES / (1024 * 1024)
        )));
    }
    let bytes = std::fs::read(&file).map_err(|e| unreadable(e.to_string()))?;
    let image = PaintImage::from_png(&bytes).map_err(unreadable)?;
    Ok((bytes, image))
}

/// What [`apply`] wrote: the files, from the project's folder, and each copied texture's pixels.
type Written = (Vec<String>, Vec<(Id, PaintImage)>);

/// Writes what `plan` brings into the project in `root` and adds it to `project`: the folders,
/// then the images and scripts in one transaction, `before` told of each first (see
/// [`crate::journal::Creating`]). The project is validated before anything is written; on
/// failure it is left as it was and no file or folder stays behind.
pub fn apply(
    project: &mut Project,
    root: &Path,
    plan: ModelImportPlan,
    before: &mut dyn FnMut(Making) -> Result<(), String>,
) -> Result<ModelImported, String> {
    let ModelImportPlan {
        model,
        textures,
        surfaces,
        scripts,
        folders,
        mut answer,
    } = plan;
    let mut copy = project.clone();
    copy.assets
        .extend(textures.iter().map(|texture| texture.asset.clone()));
    copy.surfaces.extend(surfaces);
    copy.assets.push(model);
    validate_project(&copy).map_err(|error| {
        refusal(
            &answer.name,
            format!("ele não serve neste projeto: {error}"),
        )
    })?;
    let made = asset_import::make_folders(root, &folders, before)?;
    let written = (|| -> Result<Written, String> {
        let mut writes = Vec::new();
        let mut files = Vec::new();
        let mut images = Vec::new();
        for texture in textures {
            before(Making::File {
                path: &texture.asset.path,
                id: &texture.asset.id,
            })?;
            writes.push(FileWrite::create(
                resolve_asset_path(root, &texture.asset.path).map_err(|e| e.to_string())?,
                texture.bytes,
            ));
            files.push(texture.asset.path);
            images.push((texture.asset.id, texture.image));
        }
        for (path, text) in scripts {
            before(Making::Script(&path))?;
            writes.push(FileWrite::create(
                resolve_asset_path(root, &path).map_err(|e| e.to_string())?,
                text.into_bytes(),
            ));
            files.push(path);
        }
        persistence::transaction_write(writes).map_err(|e| e.to_string())?;
        Ok((files, images))
    })();
    match written {
        Ok((files, images)) => {
            *project = copy;
            answer.made = made;
            answer.files = files;
            answer.images = images;
            Ok(answer)
        }
        Err(error) => {
            asset_import::remove_folders(root, &made);
            Err(error)
        }
    }
}

/// [`plan`] and [`apply`] at once.
pub fn import_model(
    project: &mut Project,
    root: &Path,
    request: &ModelImportRequest,
    before: &mut dyn FnMut(Making) -> Result<(), String>,
) -> Result<ModelImported, String> {
    let plan = plan(project, root, request)?;
    apply(project, root, plan, before)
}

/// Takes away the files and folders `imported` made in the project in `root`, when the project
/// that names them is not saved after all.
pub fn remove_copies(root: &Path, imported: &ModelImported) {
    for file in imported.files.iter().rev() {
        if let Ok(path) = resolve_asset_path(root, file) {
            let _ = std::fs::remove_file(path);
        }
    }
    asset_import::remove_folders(root, &imported.made);
}
