//! The size of what a save writes. OXY reads at most [`DOCUMENT_LIMIT`] of a project file and of
//! each model's file, so a save that would write more is refused before anything is written
//! (see `files::plan`; an export checks the game's one document the same way), and a file past
//! half of the limit is told, with what weighs most in it.
use super::{PROJECT_FILE, resolve_asset_path};
use crate::document::{AssetKind, Entity, Layout, Project};
use serde::Serialize;
use std::{fs, io, path::Path};

/// The most bytes OXY reads of a project file, and of a model's file
/// (`crate::model_file::MAX_BYTES` is the same).
pub const DOCUMENT_LIMIT: u64 = 64 * 1024 * 1024;

/// How many parts a message about a file's size names.
const NAMED: usize = 3;

/// How much a file told to be near the limit grows before its size is news again (see
/// [`size_is_news`]).
pub const NEWS_STEP: u64 = 8 * 1_048_576;

/// What a save told of the size of a file it wrote, past half of the limit: the file (the
/// project file's name, or the model's path) with its bytes, and the line told among the save's
/// warnings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToldSize {
    /// The file, from the project's folder.
    pub file: String,
    /// Its bytes.
    pub bytes: u64,
    /// The line the save told of it.
    pub line: String,
}

/// Whether a file of `bytes`, whose size was last told at `last_told` bytes (none: not yet), is
/// news to tell again: the first time, or once it grew [`NEWS_STEP`] past the last told.
pub fn size_is_news(bytes: u64, last_told: Option<u64>) -> bool {
    last_told.is_none_or(|last| bytes >= last.saturating_add(NEWS_STEP))
}

/// From how many bytes on a file read up to `limit` is told to be near it: half.
pub(crate) fn near(limit: u64) -> u64 {
    limit / 2
}

/// `bytes` as people read a size: "512 bytes", "24,5 KB", "70,2 MB", "64 MB".
pub fn size_text(bytes: u64) -> String {
    let (unit, name) = match bytes {
        0..1024 => return format!("{bytes} bytes"),
        1024..1_048_576 => (1024, "KB"),
        _ => (1_048_576, "MB"),
    };
    let tenths = (bytes * 10 + unit / 2) / unit;
    if tenths.is_multiple_of(10) {
        format!("{} {name}", tenths / 10)
    } else {
        format!("{},{} {name}", tenths / 10, tenths % 10)
    }
}

/// `bytes` past `limit`, and `limit`, as a refusal says them: as [`size_text`], unless both read
/// the same there ("64 MB" for a file a few KB past 64 MB); then with hundredths in the limit's
/// unit, the size rounded up and the limit down, so the size always reads above the limit:
/// "64,01 MB" and "64 MB".
pub(crate) fn sizes_apart(bytes: u64, limit: u64) -> (String, String) {
    let (size, most) = (size_text(bytes), size_text(limit));
    if size != most {
        return (size, most);
    }
    // Below 1 KB both are exact, so they differ: here the unit is KB or MB.
    let (unit, name) = if limit < 1_048_576 {
        (1024, "KB")
    } else {
        (1_048_576, "MB")
    };
    let hundredths = |hundredths: u64| {
        let (whole, part) = (hundredths / 100, hundredths % 100);
        match part {
            0 => format!("{whole} {name}"),
            part if part % 10 == 0 => format!("{whole},{} {name}", part / 10),
            part => format!("{whole},{part:02} {name}"),
        }
    };
    (
        hundredths((bytes * 100).div_ceil(unit)),
        hundredths(limit * 100 / unit),
    )
}

/// A writer that only counts what it is given.
struct Count(u64);
impl io::Write for Count {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 += bytes.len() as u64;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// How many bytes `value` takes as indented JSON by itself (inside a file it is indented a
/// little more).
fn weight(value: &impl Serialize) -> u64 {
    let mut count = Count(0);
    match serde_json::to_writer_pretty(&mut count, value) {
        Ok(()) => count.0,
        Err(_) => 0,
    }
}

/// The heaviest of `parts`, each with its size, the heaviest first: "cena Fase 1 (40,1 MB), modelo
/// Torre (12 MB)". Empty when there are none.
fn heaviest(mut parts: Vec<(String, u64)>) -> String {
    parts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    parts
        .iter()
        .take(NAMED)
        .map(|(name, bytes)| format!("{name} ({})", size_text(*bytes)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// What weighs most in the document of `project` as it is written: its scenes and the models
/// whose pieces are inside it.
fn heaviest_of_project(project: &Project) -> String {
    let scenes = project
        .scenes
        .iter()
        .map(|scene| (format!("cena {}", scene.name), weight(scene)));
    let models = project.assets.iter().filter_map(|asset| {
        let pieces = asset.model.as_ref()?;
        Some((format!("modelo {}", asset.name), weight(pieces)))
    });
    heaviest(scenes.chain(models).collect())
}

/// What weighs most among the pieces of a model.
fn heaviest_of_model(pieces: &[Entity]) -> String {
    heaviest(
        pieces
            .iter()
            .map(|piece| (format!("peça {}", piece.name), weight(piece)))
            .collect(),
    )
}

/// `text` with what weighs most after it, when anything was measured.
fn with_heaviest(mut text: String, heaviest: &str) -> String {
    if !heaviest.is_empty() {
        text.push_str(&format!(" O que mais pesa: {heaviest}."));
    }
    text
}

/// What reduces a file, said after a refusal.
const ADVICE: &str = "Cada objeto guarda a sua malha editada inteira, e cada cópia guarda a dela: \
    diminua ou divida o que mais pesa e salve de novo.";

/// Why the project file of `project` (as written: `written`, without the models' pieces in a
/// project in folders), of `bytes` bytes, is not saved: it is past `limit`.
pub(crate) fn project_refusal(written: &Project, bytes: u64, limit: u64) -> String {
    let (size, most) = sizes_apart(bytes, limit);
    let text = format!(
        "O arquivo do projeto ficaria com {size}, acima do limite de {most} que a OXY lê: nada \
         foi gravado, e os arquivos continuam como estavam."
    );
    format!(
        "{} {ADVICE}",
        with_heaviest(text, &heaviest_of_project(written))
    )
}

/// Why the file of the model `name`, of `bytes` bytes and with these `pieces`, is not saved: it
/// is past `limit`.
pub(crate) fn model_refusal(name: &str, pieces: &[Entity], bytes: u64, limit: u64) -> String {
    let (size, most) = sizes_apart(bytes, limit);
    let text = format!(
        "O arquivo do modelo {name} ficaria com {size}, acima do limite de {most} que a OXY lê: \
         nada foi gravado, e os arquivos continuam como estavam."
    );
    format!(
        "{} {ADVICE}",
        with_heaviest(text, &heaviest_of_model(pieces))
    )
}

/// Why the one document of an exported game, of `bytes` bytes, is not written: it is past
/// `limit`, which the game reads. Without a full stop: the export's refusal ends it.
pub(crate) fn export_refusal(exported: &Project, bytes: u64, limit: u64) -> String {
    let (size, most) = sizes_apart(bytes, limit);
    let mut text = format!(
        "O projeto do jogo, com todos os modelos dentro, ficaria com {size}, acima do limite de \
         {most} que o jogo lê"
    );
    let heaviest = heaviest_of_project(exported);
    if !heaviest.is_empty() {
        text.push_str(&format!("; o que mais pesa: {heaviest}"));
    }
    text
}

/// What a save tells of the project file it writes, of `bytes` bytes, when it is past half of
/// `limit`; `written` as for [`project_refusal`].
pub(crate) fn project_warning(written: &Project, bytes: u64, limit: u64) -> Option<String> {
    (bytes >= near(limit)).then(|| {
        with_heaviest(
            format!(
                "O arquivo do projeto ficou com {}, e a OXY lê até {}: acima disso ela recusa \
                 salvar.",
                size_text(bytes),
                size_text(limit)
            ),
            &heaviest_of_project(written),
        )
    })
}

/// What a save tells of the file of the model `name` it writes, as [`project_warning`].
pub(crate) fn model_warning(
    name: &str,
    pieces: &[Entity],
    bytes: u64,
    limit: u64,
) -> Option<String> {
    (bytes >= near(limit)).then(|| {
        with_heaviest(
            format!(
                "O arquivo do modelo {name} ficou com {}, e a OXY lê até {}: acima disso ela \
                 recusa salvar.",
                size_text(bytes),
                size_text(limit)
            ),
            &heaviest_of_model(pieces),
        )
    })
}

/// The check of a save that writes the files of `project` in folders by itself (organizing an
/// old project), as `files::plan` checks the files it writes: the project file, of `manifest`
/// bytes without the models' pieces, and each model's file, by the model's ID with its bytes.
/// Refused with why when one is past `limit`; else what is told of those past half of it.
pub(crate) fn check_tree<'a>(
    project: &Project,
    manifest: u64,
    models: impl IntoIterator<Item = (&'a str, u64)>,
    limit: u64,
) -> Result<Vec<ToldSize>, String> {
    let told = |file: &str, bytes: u64, line: String| ToldSize {
        file: file.to_owned(),
        bytes,
        line,
    };
    let mut warnings = Vec::new();
    if manifest >= near(limit) {
        // Weighed as written: without the models' pieces.
        let mut written = project.clone();
        for asset in &mut written.assets {
            asset.model = None;
        }
        if manifest > limit {
            return Err(project_refusal(&written, manifest, limit));
        }
        warnings.extend(
            project_warning(&written, manifest, limit)
                .map(|line| told(PROJECT_FILE, manifest, line)),
        );
    }
    for (id, bytes) in models {
        let Some(asset) = project.asset(id).filter(|_| bytes >= near(limit)) else {
            continue;
        };
        let pieces = asset.model.as_deref().unwrap_or_default();
        if bytes > limit {
            return Err(model_refusal(&asset.name, pieces, bytes, limit));
        }
        warnings.extend(
            model_warning(&asset.name, pieces, bytes, limit)
                .map(|line| told(&asset.path, bytes, line)),
        );
    }
    Ok(warnings)
}

/// The sizes of a project's files on the disk: what the last save left there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedSizes {
    /// The project file's bytes.
    pub project: u64,
    /// The file of each model that has one, by the model's name: its bytes.
    pub models: Vec<(String, u64)>,
}
impl SavedSizes {
    /// The heaviest model's file.
    pub fn largest_model(&self) -> Option<&(String, u64)> {
        self.models.iter().max_by_key(|(_, bytes)| *bytes)
    }

    /// What is told of the files past half of `limit`, the sizes being those of the last save:
    /// what changed in memory since is not counted, and the texts say so.
    pub fn warnings(&self, limit: u64) -> Vec<String> {
        let told = |what: String, bytes: u64| {
            format!(
                "{what} estava com {} no último salvamento (o que mudou depois não está \
                 contado), e a OXY lê até {}: acima disso ela recusa salvar.",
                size_text(bytes),
                size_text(limit)
            )
        };
        let mut warnings = Vec::new();
        if self.project >= near(limit) {
            warnings.push(told("O arquivo do projeto".into(), self.project));
        }
        for (name, bytes) in &self.models {
            if *bytes >= near(limit) {
                warnings.push(told(format!("O arquivo do modelo {name}"), *bytes));
            }
        }
        warnings
    }

    /// The sizes as oxy_project answers them (`file_size`): `project` and `limit` in bytes,
    /// `largest_model` {name, bytes} when a model has a file, and `warnings` (see
    /// [`Self::warnings`]) when a file is past half of the limit.
    pub fn json(&self, limit: u64) -> serde_json::Value {
        let mut answer = serde_json::json!({"project": self.project, "limit": limit});
        if let Some((name, bytes)) = self.largest_model() {
            answer["largest_model"] = serde_json::json!({"name": name, "bytes": bytes});
        }
        let warnings = self.warnings(limit);
        if !warnings.is_empty() {
            answer["warnings"] = serde_json::json!(warnings);
        }
        answer
    }
}

/// The sizes on the disk of the files of `project`, kept in the folder `root`: its project file
/// and, in a project in folders, each model's file that is there. None while there is no project
/// file. Only the files' sizes are read.
pub fn saved_sizes(root: &Path, project: &Project) -> Option<SavedSizes> {
    let size = |path: &Path| {
        fs::metadata(path)
            .ok()
            .filter(fs::Metadata::is_file)
            .map(|meta| meta.len())
    };
    let manifest = size(&root.join(PROJECT_FILE))?;
    let models = if project.layout == Layout::Tree {
        project
            .assets
            .iter()
            .filter(|asset| asset.kind == AssetKind::Model)
            .filter_map(|asset| {
                let file = resolve_asset_path(root, &asset.path).ok()?;
                Some((asset.name.clone(), size(&file)?))
            })
            .collect()
    } else {
        Vec::new()
    };
    Some(SavedSizes {
        project: manifest,
        models,
    })
}

/// What an agent's live edit is told of the size of the files of `project`, kept in `root`,
/// as the last save left them (see [`SavedSizes::warnings`]).
pub fn saved_size_warnings(root: &Path, project: &Project) -> Vec<String> {
    saved_sizes(root, project).map_or_else(Vec::new, |sizes| sizes.warnings(DOCUMENT_LIMIT))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Scene, SceneKind};

    #[test]
    fn sizes_read_as_people_write_them() {
        for (bytes, text) in [
            (0, "0 bytes"),
            (512, "512 bytes"),
            (1024, "1 KB"),
            (25_088, "24,5 KB"),
            (1_048_576, "1 MB"),
            (73_610_035, "70,2 MB"),
            (DOCUMENT_LIMIT, "64 MB"),
        ] {
            assert_eq!(size_text(bytes), text);
        }
    }

    #[test]
    fn a_size_is_news_the_first_time_and_after_it_grew_a_step() {
        let half = DOCUMENT_LIMIT / 2;
        assert!(size_is_news(half, None), "the first time");
        assert!(
            !size_is_news(half, Some(half)),
            "the same size on the next save"
        );
        assert!(!size_is_news(half + NEWS_STEP - 1, Some(half)));
        assert!(size_is_news(half + NEWS_STEP, Some(half)), "grew a step");
        assert!(!size_is_news(half - 1_048_576, Some(half)), "it shrank");
    }

    #[test]
    fn a_refusal_never_reads_as_the_limit_itself() {
        for (bytes, limit, size, most) in [
            (DOCUMENT_LIMIT + 1, DOCUMENT_LIMIT, "64,01 MB", "64 MB"),
            (DOCUMENT_LIMIT + 52_000, DOCUMENT_LIMIT, "64,05 MB", "64 MB"),
            (DOCUMENT_LIMIT + 60_000, DOCUMENT_LIMIT, "64,1 MB", "64 MB"),
            (70 * 1_048_576, DOCUMENT_LIMIT, "70 MB", "64 MB"),
            (1501, 1500, "1,47 KB", "1,46 KB"),
            (1001, 1000, "1001 bytes", "1000 bytes"),
        ] {
            assert_eq!(sizes_apart(bytes, limit), (size.into(), most.into()));
        }
        let project = Project::new("Corrida");
        let text = project_refusal(&project, DOCUMENT_LIMIT + 1, DOCUMENT_LIMIT);
        assert!(
            text.starts_with("O arquivo do projeto ficaria com 64,01 MB, acima do limite de 64 MB"),
            "{text}"
        );
        let text = model_refusal("Torre", &[], DOCUMENT_LIMIT + 1, DOCUMENT_LIMIT);
        assert!(
            text.contains("ficaria com 64,01 MB, acima do limite de 64 MB"),
            "{text}"
        );
        let text = export_refusal(&project, DOCUMENT_LIMIT + 1, DOCUMENT_LIMIT);
        assert!(
            text.contains("ficaria com 64,01 MB, acima do limite de 64 MB"),
            "{text}"
        );
    }

    #[test]
    fn a_refusal_names_the_sizes_and_what_weighs_most_by_name() {
        let mut project = Project::new("Corrida");
        project.scenes[0].name = "Menu".into();
        let mut heavy = Scene::new("Fase 1", SceneKind::ThreeD);
        for n in 0..20 {
            heavy.entities.push(Entity::new(format!("Bloco {n}"), None));
        }
        let heavy_id = heavy.id.clone();
        project.scenes.push(heavy);
        let text = project_refusal(&project, 70 * 1_048_576, DOCUMENT_LIMIT);
        assert!(
            text.starts_with("O arquivo do projeto ficaria com 70 MB, acima do limite de 64 MB")
        );
        assert!(text.contains("nada foi gravado"), "{text}");
        let named = text.split("O que mais pesa: ").nth(1).unwrap();
        assert!(named.starts_with("cena Fase 1 ("), "{text}");
        assert!(named.contains(", cena Menu ("), "{text}");
        assert!(!text.contains(&heavy_id) && !text.contains(&project.id));
        let pieces = [Entity::new("Tronco", None), Entity::new("Copa", None)];
        let text = model_refusal("Árvore", &pieces, 2000, 1000);
        assert!(text.starts_with("O arquivo do modelo Árvore ficaria com 2 KB, acima do limite"));
        assert!(text.contains("peça Copa (") && text.contains("peça Tronco ("));
        assert!(!text.contains(&pieces[0].id));
        let text = export_refusal(&project, 2000, 1000);
        assert!(text.contains("com todos os modelos dentro") && !text.ends_with('.'));
    }

    #[test]
    fn a_save_that_organizes_in_folders_checks_the_files_it_writes() {
        let mut project = Project::new("Corrida");
        project.layout = Layout::Tree;
        let scene = project.start_scene.clone();
        let tower = Entity::new("Torre", None);
        let tower_id = tower.id.clone();
        project.scenes[0].entities.push(tower);
        let model = project.save_model(&scene, &tower_id, "Torre").unwrap();
        let models = |bytes: u64| [(model.as_str(), bytes)];
        assert_eq!(check_tree(&project, 100, models(100), 1000), Ok(Vec::new()));
        let told = check_tree(&project, 600, models(700), 1000).unwrap();
        assert_eq!(told.len(), 2, "{told:?}");
        assert_eq!((told[0].file.as_str(), told[0].bytes), (PROJECT_FILE, 600));
        assert!(
            told[0]
                .line
                .starts_with("O arquivo do projeto ficou com 600 bytes")
        );
        assert!(
            !told[0].line.contains("modelo Torre"),
            "weighed without the pieces"
        );
        assert_eq!(told[1].bytes, 700);
        assert_eq!(told[1].file, project.asset(&model).unwrap().path);
        assert!(
            told[1]
                .line
                .starts_with("O arquivo do modelo Torre ficou com 700 bytes")
        );
        let refused = check_tree(&project, 1001, models(100), 1000).unwrap_err();
        assert!(refused.starts_with("O arquivo do projeto ficaria com 1001 bytes"));
        let refused = check_tree(&project, 100, models(1001), 1000).unwrap_err();
        assert!(refused.starts_with("O arquivo do modelo Torre ficaria com 1001 bytes"));
        assert!(!refused.contains(&model), "{refused}");
    }

    #[test]
    fn a_file_is_told_from_half_of_the_limit_on() {
        let project = Project::new("Corrida");
        assert_eq!(project_warning(&project, 499, 1000), None);
        let told = project_warning(&project, 500, 1000).unwrap();
        assert!(told.contains("ficou com 500 bytes") && told.contains("O que mais pesa: cena "));
        let piece = [Entity::new("Tronco", None)];
        assert_eq!(model_warning("Árvore", &piece, 499, 1000), None);
        assert!(
            model_warning("Árvore", &piece, 900, 1000)
                .unwrap()
                .contains("modelo Árvore ficou com 900 bytes")
        );
        let sizes = SavedSizes {
            project: 600,
            models: vec![("Torre".into(), 100), ("Ponte".into(), 700)],
        };
        let warnings = sizes.warnings(1000);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].contains("O arquivo do projeto estava com 600 bytes no último"));
        assert!(warnings[1].contains("modelo Ponte estava com 700 bytes no último salvamento"));
        let answer = sizes.json(1000);
        assert_eq!(answer["project"], 600);
        assert_eq!(answer["limit"], 1000);
        assert_eq!(
            answer["largest_model"],
            serde_json::json!({"name": "Ponte", "bytes": 700})
        );
        assert_eq!(answer["warnings"].as_array().unwrap().len(), 2);
        let small = SavedSizes {
            project: 10,
            models: Vec::new(),
        };
        assert_eq!(
            small.json(1000),
            serde_json::json!({"project": 10, "limit": 1000})
        );
    }
}
