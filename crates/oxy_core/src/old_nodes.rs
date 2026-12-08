//! The logic nodes of the formats 1 to 6, which no version since 0.7.3 uses. Every object of
//! those formats has a `graph`. A project or a model with nodes in one is refused and left as it
//! is, since opening it without them would lose its logic: the last version that uses nodes still
//! opens it. Without nodes, the `graph` holds nothing and is left out on the way to format 7. The
//! files are read as plain JSON: nothing else here knows what a node is.
use crate::{
    document::Layout,
    fs_ops, model_file, names,
    persistence::{DOCUMENT_LIMIT, PROJECT_FILE, resolve_asset_path},
    project_tree::{self, FileKind},
};
use serde::Deserialize;
use serde_json::Value as Json;
use std::{fs, path::Path};

/// The last format whose objects have a `graph`.
pub const LAST_FORMAT: u64 = 6;
/// The last version of OXY that uses nodes.
pub const LAST_VERSION: &str = "0.7.2";
/// How many objects [`NodesFound::where_they_are`] lists.
const LISTED: usize = 10;

/// The nodes a project or a model has. Reads as "Corrida tem 372 nós em 39 objetos, e esta versão
/// da OXY não usa mais nós."
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NodesFound {
    /// The project's or the model's name.
    pub name: String,
    /// Each object that has nodes ("Pista → Jogador", after its scene or model), with how many.
    pub objects: Vec<(String, usize)>,
}

impl NodesFound {
    /// How many nodes, in all the objects.
    pub fn nodes(&self) -> usize {
        self.objects.iter().map(|(_, nodes)| nodes).sum()
    }

    /// "372 nós em 39 objetos", "1 nó em 1 objeto".
    pub fn count(&self) -> String {
        let counted =
            |n: usize, one: &str, many: &str| format!("{n} {}", [many, one][usize::from(n == 1)]);
        format!(
            "{} em {}",
            counted(self.nodes(), "nó", "nós"),
            counted(self.objects.len(), "objeto", "objetos")
        )
    }

    /// The objects and how many nodes each has, the first ones: "Objetos com nós: Pista → Jogador
    /// (86), Menu → Jogar (3) e mais 37."
    pub fn where_they_are(&self) -> String {
        let listed: Vec<String> = self
            .objects
            .iter()
            .take(LISTED)
            .map(|(object, nodes)| format!("{object} ({nodes})"))
            .collect();
        let more = match self.objects.len().saturating_sub(LISTED) {
            0 => String::new(),
            more => format!(" e mais {more}"),
        };
        format!("Objetos com nós: {}{more}.", listed.join(", "))
    }

    /// Adds the nodes of `entities`, the objects of the scene or model `holder`.
    fn add(&mut self, holder: &str, entities: &Json) {
        for entity in entities.as_array().into_iter().flatten() {
            let nodes = entity["graph"]["nodes"].as_array().map_or(0, Vec::len);
            if nodes > 0 {
                let name = entity["name"].as_str().unwrap_or("?");
                self.objects.push((format!("{holder} → {name}"), nodes));
            }
        }
    }

    /// Adds the nodes of the model whose file is `path`, with the bytes `bytes`: none when they
    /// are no model of OXY, or are of a format without nodes.
    pub(crate) fn add_model_file(&mut self, path: &str, bytes: &[u8]) {
        if let Ok(read) = serde_json::from_slice::<Json>(bytes)
            && read["oxy"] == model_file::MARK
            && read["schema_version"]
                .as_u64()
                .is_some_and(|format| format <= LAST_FORMAT)
        {
            self.add(model_file::stem(path).unwrap_or(path), &read["entities"]);
        }
    }

    pub(crate) fn found(self) -> Option<Self> {
        (!self.objects.is_empty()).then_some(self)
    }
}

impl std::fmt::Display for NodesFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self.name.trim() {
            "" => "O projeto",
            name => name,
        };
        write!(
            f,
            "{name} tem {}, e esta versão da OXY não usa mais nós.",
            self.count()
        )
    }
}

/// The nodes in the project file `document`, of a format up to [`LAST_FORMAT`]: those of its
/// scenes and of the models inside it.
fn scenes_and_models(document: &Json) -> NodesFound {
    let mut found = NodesFound {
        name: document["name"].as_str().unwrap_or_default().to_owned(),
        ..NodesFound::default()
    };
    for (holders, field) in [("scenes", "entities"), ("assets", "model")] {
        for holder in document[holders].as_array().into_iter().flatten() {
            found.add(holder["name"].as_str().unwrap_or("?"), &holder[field]);
        }
    }
    found
}

/// The nodes in the project file `document`, of a format up to [`LAST_FORMAT`], when it has any.
pub(crate) fn in_document(document: &Json) -> Option<NodesFound> {
    scenes_and_models(document).found()
}

/// The nodes in the pieces of the model `name`, of a format up to [`LAST_FORMAT`], when it has
/// any.
pub(crate) fn in_pieces(name: &str, pieces: &Json) -> Option<NodesFound> {
    let mut found = NodesFound {
        name: name.to_owned(),
        ..NodesFound::default()
    };
    found.add(name, pieces);
    found.found()
}

/// The nodes in the project at `path` (its folder or its project file), of a format up to
/// [`LAST_FORMAT`]: those of its project file and, for a project in folders, of every model's file
/// in its tree, which are its Library. None when it has none, is of a newer format (a model's file
/// with nodes is then unusable by itself, as any other broken one: the last version that uses
/// nodes would not open the project) or cannot be read (opening says why). Nothing is written: this
/// comes before anything that opening does.
pub fn in_project(path: &Path) -> Option<NodesFound> {
    #[derive(Deserialize)]
    struct Format {
        schema_version: u64,
    }
    let path = if path.is_dir() {
        path.join(PROJECT_FILE)
    } else {
        path.to_owned()
    };
    let bytes = read(&path, DOCUMENT_LIMIT)?;
    let format = serde_json::from_slice::<Format>(&bytes)
        .ok()?
        .schema_version;
    if !(1..=LAST_FORMAT).contains(&format) {
        return None;
    }
    let document: Json = serde_json::from_slice(&bytes).ok()?;
    let mut found = scenes_and_models(&document);
    if serde_json::from_value(document["layout"].clone()).ok() == Some(Layout::Tree) {
        let root = path.parent().unwrap_or(Path::new("."));
        for model in model_files(root, &document) {
            if let Some(bytes) = resolve_asset_path(root, &model)
                .ok()
                .and_then(|file| read(&file, model_file::MAX_BYTES))
            {
                found.add_model_file(&model, &bytes);
            }
        }
    }
    found.found()
}

/// The bytes of `file`, up to `limit`, waiting a moment for a program that holds it.
fn read(file: &Path, limit: u64) -> Option<Vec<u8>> {
    if fs::metadata(file).ok()?.len() > limit {
        return None;
    }
    fs_ops::retrying(|| fs::read(file)).ok()
}

/// The paths of the models' files of the project in folders at `root` whose project file is
/// `document`: every one of its tree, or those it lists when the tree cannot be walked.
fn model_files(root: &Path, document: &Json) -> Vec<String> {
    if let Ok(tree) = project_tree::walk(root) {
        return tree
            .files
            .into_iter()
            .filter(|file| file.kind == FileKind::Model)
            .map(|file| file.path)
            .collect();
    }
    let mut listed: Vec<String> = Vec::new();
    for asset in document["assets"].as_array().into_iter().flatten() {
        if let Some(path) = asset["path"].as_str()
            && model_file::is_model_file(path)
            && !listed.iter().any(|other| names::same_name(other, path))
        {
            listed.push(path.to_owned());
        }
    }
    listed
}

/// Leaves out the `graph` of each of `entities`, which holds no nodes: an empty one, or what else
/// it holds (comments, wires to nothing). The name of an object whose graph is not one, so that
/// what is in it is not thrown away, when there is one.
pub(crate) fn leave_out(entities: &mut Json) -> Result<(), String> {
    for entity in entities.as_array_mut().into_iter().flatten() {
        let name = entity["name"].as_str().unwrap_or("?").to_owned();
        let Some(graph) = entity.as_object_mut().and_then(|e| e.remove("graph")) else {
            continue;
        };
        let nodes = match &graph {
            Json::Null => &Json::Null,
            Json::Object(graph) => graph.get("nodes").unwrap_or(&Json::Null),
            _ => return Err(name),
        };
        match nodes {
            Json::Null => {}
            Json::Array(nodes) if nodes.is_empty() => {}
            _ => return Err(name),
        }
    }
    Ok(())
}
