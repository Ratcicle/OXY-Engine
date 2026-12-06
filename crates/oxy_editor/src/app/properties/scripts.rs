//! The scripts of the selected object in the Properties, in the order they run: one that
//! declares attributes is a card, "Atributos (porta.luau)", with their editors; one that declares
//! none is a line. Each has the script's mark, the Ligado switch and a menu (Ver código,
//! Desanexar, Mover para cima, Mover para baixo), tells how many objects use it when its name is
//! pointed at, and shows in red how it fails. The attributes no attached script declares come
//! after them, in a card of their own. The person does not write code here: an agent writes the
//! scripts, and the panel shows, switches and opens them; attaching is dropping a script of the
//! Library on the object (see `script_drop`) or the Library's Anexar. Each change is a command
//! with its own undo step.
use super::*;
use crate::app::library::EDIT_DURING_TEST;
use crate::app::script_status::{self, file_name};
use crate::theme;
use crate::widgets::CardHeader;
use egui::RichText;
use oxy_core::command::{self, Command};
use std::collections::BTreeMap;

/// What a script's block asked for, done once the panel's edits are stored.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ScriptAction {
    Detach(String),
    Switch(String, bool),
    /// Moves the script to that place of the object's list.
    Move(String, usize),
    /// Opens the script at that line.
    View(String, u32),
    /// Creates on the object the attributes its scripts declare and it lacks.
    CreateMissing,
    /// Creates them on every object of the scenes that attaches that script and lacks any
    /// attribute it declares.
    CreateMissingEverywhere(String),
}

/// A script of the object, as drawn.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScriptRow {
    pub(crate) path: String,
    pub(crate) enabled: bool,
    /// How many objects of the project attach it.
    pub(crate) users: usize,
    /// How it fails, in red; none when it does not.
    pub(crate) failure: Option<String>,
    /// Where Ver código opens: the script, or the one it requires where it fails first, and
    /// the line.
    pub(crate) view: (String, u32),
    /// The script was read and declares no attribute: only then its line says so. One that
    /// was not read (missing, or it does not load) says nothing of its attributes.
    pub(crate) declares_none: bool,
    /// What the script declares that the object lacks, by name; a name an earlier script of
    /// the object also declares is told under that one.
    pub(crate) missing: Vec<String>,
    /// How many objects of the scenes attach the script and lack an attribute it declares,
    /// this one included.
    pub(crate) lacking: usize,
}

/// The undo step of an attach, whatever attaches: a drop or the Library's Anexar.
pub(crate) const ATTACH: &str = "Anexar script";

/// The commands that attach the script `path` to each of `targets`, at the end of its list.
pub(crate) fn attach_commands(path: &str, targets: &[Id]) -> Vec<Command> {
    targets
        .iter()
        .map(|entity| Command::AttachScript {
            scene: None,
            entity: entity.clone(),
            path: path.to_owned(),
            index: None,
        })
        .collect()
}

/// The undo step of the card's buttons that create the attributes an object lacks.
const CREATE_MISSING: &str = "Criar atributos que faltam";

/// The commands that create what `targets`, as (scene, object), lack: without `path`, what
/// every script of each object declares (create_missing_attributes); with it, only what that
/// script declares, by attaching it again where it is, which keeps its place and creates only
/// the attributes still missing. The card's "Criar nos N objetos" never gives an object the
/// attributes of another of its scripts.
fn create_missing_commands(targets: &[(Id, Id)], path: Option<&str>) -> Vec<Command> {
    targets
        .iter()
        .map(|(scene, entity)| match path {
            Some(path) => Command::AttachScript {
                scene: Some(scene.clone()),
                entity: entity.clone(),
                path: path.to_owned(),
                index: None,
            },
            None => Command::CreateMissingAttributes {
                scene: Some(scene.clone()),
                entity: Some(entity.clone()),
                all: false,
            },
        })
        .collect()
}

/// One block of the Properties about scripts and attributes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Block {
    /// A script and the attributes it declares that the object has; also a script whose
    /// attributes the object lacks, with none of them.
    Card(ScriptRow, Vec<String>),
    /// A script with no attribute to show: one that declares none, or one not read.
    Line(ScriptRow),
    /// The attributes no attached script declares.
    Loose(Vec<String>),
}

/// The blocks of an object: its scripts (`rows`) in the order they run, each a card with the
/// attributes `groups` gives it (see [`group_attributes`]), a card without any when the object
/// lacks what the script declares, or a line, then the attributes of no script.
pub(crate) fn blocks(
    rows: Vec<ScriptRow>,
    mut groups: Vec<(Option<String>, Vec<String>)>,
) -> Vec<Block> {
    let mut blocks = Vec::new();
    for row in rows {
        let group = groups
            .iter()
            .position(|(path, _)| path.as_deref() == Some(&row.path));
        blocks.push(match group {
            Some(group) => Block::Card(row, groups.remove(group).1),
            None if !row.missing.is_empty() => Block::Card(row, Vec::new()),
            None => Block::Line(row),
        });
    }
    blocks.extend(
        groups
            .into_iter()
            .filter(|(path, _)| path.is_none())
            .map(|(_, names)| Block::Loose(names)),
    );
    blocks
}

impl Editor {
    /// The scripts `entity` attaches, as their blocks show them.
    fn script_rows(&self, entity: &Entity) -> Vec<ScriptRow> {
        entity
            .scripts
            .iter()
            .map(|s| {
                let errors = self.script_status.errors(entity, &s.path);
                let places: Vec<(&str, u32)> =
                    errors.iter().map(|(at, line, _)| (*at, *line)).collect();
                let missing = self.script_status.missing(&s.path);
                let (at, line) = script_status::first_line(&places).unwrap_or((&s.path, 1));
                let declares = self.script_status.declares(&s.path);
                // Told under the first script of the object that declares it.
                let absent: Vec<String> = declares
                    .unwrap_or_default()
                    .iter()
                    .filter(|name| {
                        !entity.attributes.contains_key(*name)
                            && self.script_status.declaring(&entity.scripts, name).first()
                                == Some(&s.path.as_str())
                    })
                    .cloned()
                    .collect();
                let lacking = if absent.is_empty() {
                    0
                } else {
                    self.lacking_objects(&s.path, Some(entity)).len()
                };
                ScriptRow {
                    path: s.path.clone(),
                    enabled: s.enabled,
                    users: oxy_core::script::attached_by(&self.state.project, &s.path),
                    failure: script_status::failure(&s.path, missing, &places),
                    view: (at.to_owned(), line),
                    declares_none: declares.is_some_and(<[String]>::is_empty),
                    missing: absent,
                    lacking,
                }
            })
            .collect()
    }

    /// The objects of the scenes, as (scene, object), that attach the script `path` and lack
    /// an attribute it declares; `editing`, when given, stands for the object of its ID as the
    /// Properties hold it this frame.
    fn lacking_objects(&self, path: &str, editing: Option<&Entity>) -> Vec<(Id, Id)> {
        let declared = self.script_status.declares(path).unwrap_or_default();
        if declared.is_empty() {
            return Vec::new();
        }
        let mut found = Vec::new();
        for scene in &self.state.project.scenes {
            for e in &scene.entities {
                let e = editing
                    .filter(|editing| scene.id == self.scene_id && editing.id == e.id)
                    .unwrap_or(e);
                if e.scripts.iter().any(|s| s.path == path)
                    && declared.iter().any(|name| !e.attributes.contains_key(name))
                {
                    found.push((scene.id.clone(), e.id.clone()));
                }
            }
        }
        found
    }

    /// The scripts of `entity` and its attributes, edited in place; what a script's block
    /// asked for.
    pub(super) fn script_blocks(
        &mut self,
        ui: &mut egui::Ui,
        entity: &mut Entity,
        objects: &[(Id, String)],
    ) -> Option<ScriptAction> {
        let blocks = blocks(self.script_rows(entity), self.attribute_groups(entity));
        let id = entity.id.clone();
        let playing = self.playing();
        let surfaces = &self.state.project.surfaces;
        let mut attributes = |ui: &mut egui::Ui, names: &[String], loose: bool| {
            if loose {
                crate::widgets::hint(
                    ui,
                    "Nenhum script anexado declara estes atributos. Eles continuam valendo para a lógica em nós.",
                );
            }
            for name in names {
                let Some(value) = entity.attributes.get_mut(name) else {
                    continue;
                };
                let mut delete = false;
                ui.push_id(name, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong(name);
                        // What a script declares comes back with it: only the rest leaves.
                        delete = loose
                            && ui
                                .small_button("×")
                                .on_hover_text("Remover atributo")
                                .clicked();
                    });
                    value_editor(ui, value, objects, surfaces, name);
                });
                if delete {
                    entity.attributes.remove(name);
                }
            }
        };
        block_list(ui, &id, &blocks, playing, &mut attributes)
    }

    /// Does what the block of a script of the object `entity` asked for, as its own undo step
    /// named after it; what it warns, and a refusal, go to the Console and Avisos.
    pub(super) fn run_script_action(&mut self, entity: &Id, action: ScriptAction) {
        let command = match action {
            ScriptAction::View(path, line) => {
                self.open_code(&path, line);
                return;
            }
            ScriptAction::Move(path, to) => {
                self.move_script(entity, &path, to);
                return;
            }
            ScriptAction::CreateMissing | ScriptAction::CreateMissingEverywhere(_) => {
                let everywhere = match &action {
                    ScriptAction::CreateMissingEverywhere(path) => Some(path.as_str()),
                    _ => None,
                };
                self.create_missing_attributes(entity, everywhere);
                // What the panel changes next is another edit.
                self.history
                    .begin("Editar projeto", &self.state.project, &self.state.images);
                return;
            }
            ScriptAction::Detach(path) => Command::DetachScript {
                scene: None,
                entity: entity.clone(),
                path,
            },
            ScriptAction::Switch(path, enabled) => Command::SetScriptEnabled {
                scene: None,
                entity: entity.clone(),
                path,
                enabled,
            },
        };
        let label = command.label();
        self.run_script_commands(label, vec![command]);
        // What the panel changes next is another edit.
        self.history
            .begin("Editar projeto", &self.state.project, &self.state.images);
    }

    /// Attaches the script `path` to the objects `targets` of the open scene, as one undo step:
    /// the attributes it declares are created, and its card opens on the selected object.
    /// Answers whether it attached.
    pub(crate) fn attach_script(&mut self, path: &str, targets: &[Id]) -> bool {
        let commands = attach_commands(path, targets);
        if commands.is_empty() || !self.run_script_commands(ATTACH, commands) {
            return false;
        }
        if self
            .selected
            .as_ref()
            .is_some_and(|id| targets.contains(id))
        {
            crate::widgets::request_card_open(&self.context, &attributes_title(Some(path)));
        }
        true
    }

    /// Runs `commands` about scripts as one undo step named `label`, with the project's scripts
    /// when they read them; what they warn, and a refusal, go to the Console and Avisos.
    /// Answers whether they ran.
    fn run_script_commands(&mut self, label: &str, commands: Vec<Command>) -> bool {
        match self.apply_script_commands(label, commands) {
            Some((warnings, _)) => {
                for warning in warnings {
                    self.warn(warning);
                }
                true
            }
            None => false,
        }
    }

    /// Creates the attributes that objects lack of what their scripts declare, through the
    /// agents' commands (see [`create_missing_commands`]), as one undo step: on the object
    /// `entity` (all of its scripts) or, with `everywhere`, on every object of the scenes that
    /// attaches that script and lacks an attribute it declares, only what that script declares.
    /// The card opens on what was created, and a short toast
    /// tells it; pieces of models that still lack them are warned about.
    pub(super) fn create_missing_attributes(&mut self, entity: &Id, everywhere: Option<&str>) {
        let targets = match everywhere {
            Some(path) => self.lacking_objects(path, None),
            None => vec![(self.scene_id.clone(), entity.clone())],
        };
        let keys = |editor: &Self| -> Vec<usize> {
            targets
                .iter()
                .map(|(scene, id)| {
                    editor
                        .state
                        .project
                        .scene(scene)
                        .and_then(|s| s.entity(id))
                        .map_or(0, |e| e.attributes.len())
                })
                .collect()
        };
        let before = keys(self);
        let names_before: Vec<String> = self
            .scene()
            .entity(entity)
            .map(|e| e.attributes.keys().cloned().collect())
            .unwrap_or_default();
        let commands = create_missing_commands(&targets, everywhere);
        if commands.is_empty() {
            return;
        }
        let Some((warnings, scripts)) = self.apply_script_commands(CREATE_MISSING, commands) else {
            return;
        };
        // A script of the object that was not read already says in red why; the agents' advice
        // on it names their commands.
        for warning in warnings {
            if !(warning.starts_with("os atributos que ") && warning.contains("não foram criados"))
            {
                self.warn(warning);
            }
        }
        let grown = before
            .iter()
            .zip(keys(self))
            .filter(|(before, after)| after > before)
            .count();
        let (object, created): (String, Vec<String>) = match self.scene().entity(entity) {
            Some(e) => (
                e.name.clone(),
                e.attributes
                    .keys()
                    .filter(|name| !names_before.contains(name))
                    .cloned()
                    .collect(),
            ),
            None => (String::new(), Vec::new()),
        };
        if !created.is_empty()
            && let Some(card) = self.scene().entity(entity).and_then(|e| {
                e.scripts
                    .iter()
                    .find(|s| {
                        created.iter().any(|name| {
                            self.script_status.declaring(&e.scripts, name).first()
                                == Some(&s.path.as_str())
                        })
                    })
                    .map(|s| attributes_title(Some(&s.path)))
            })
        {
            crate::widgets::request_card_open(&self.context, &card);
        }
        match everywhere {
            None if !created.is_empty() => self.inform(format!(
                "{object} ganhou {}, com o valor que o script define. Ctrl+Z desfaz.",
                crate::app::library::model::listed(&created)
            )),
            Some(path) if grown > 0 => {
                let objects = match grown {
                    1 => "1 objeto ganhou".to_owned(),
                    n => format!("{n} objetos ganharam"),
                };
                self.inform(format!(
                    "{objects} os atributos que faltavam de {}. Ctrl+Z desfaz.",
                    file_name(path)
                ));
                self.warn_model_pieces(path, &scripts);
            }
            _ => {}
        }
    }

    /// Warns about the pieces of models that attach the script `path` and lack an attribute it
    /// declares: create_missing_attributes never changes them.
    fn warn_model_pieces(&mut self, path: &str, scripts: &ScriptSources) {
        let gaps = oxy_core::script::attribute_gaps(&self.state.project, scripts, |p| p == path);
        let mut pieces: Vec<(String, String, Vec<String>)> = Vec::new();
        for asset in &self.state.project.assets {
            let Some(entities) = asset.model.as_deref() else {
                continue;
            };
            for e in entities {
                let missing: Vec<String> = gaps
                    .iter()
                    .filter(|gap| gap.scene.is_none() && gap.object == e.id)
                    .flat_map(|gap| gap.gap.missing.iter().map(|(name, _)| name.clone()))
                    .collect();
                if !missing.is_empty() {
                    pieces.push((e.name.clone(), asset.name.clone(), missing));
                }
            }
        }
        let advice = "Peças de modelo mudam pelo modelo: crie os atributos numa cópia colocada e \
                      use Atualizar modelo….";
        match pieces.as_slice() {
            [] => {}
            [(piece, model, missing)] => self.warn(format!(
                "A peça {piece} do modelo {model} também não tem {}. {advice}",
                crate::app::library::model::listed(missing)
            )),
            many => self.warn(format!(
                "{} peças de modelos também não têm atributos que {} declara. {advice}",
                many.len(),
                file_name(path)
            )),
        }
    }

    /// Runs `commands` about scripts as one undo step named `label`, with the project's scripts
    /// when they read them; a refusal goes to the Console and Avisos. Answers what they warn,
    /// said without the batch's place, and the scripts they read, when they ran.
    fn apply_script_commands(
        &mut self,
        label: &str,
        commands: Vec<Command>,
    ) -> Option<(Vec<String>, ScriptSources)> {
        let scripts = match self.project_root() {
            Some(root) if command::needs_scripts(&commands) => {
                match persistence::load_scripts(&root) {
                    Ok(scripts) => scripts,
                    Err(error) => {
                        self.warn(format!("{label}: {error}"));
                        return None;
                    }
                }
            }
            _ => ScriptSources::default(),
        };
        self.finish_history(true);
        self.history
            .begin(label, &self.state.project, &self.state.images);
        let scene = self.scene_id.clone();
        match command::apply_with_scripts(&mut self.state.project, &scene, &commands, &scripts) {
            Ok(applied) => {
                if let Err(error) = self
                    .history
                    .commit(&self.state.project, &mut self.state.images)
                {
                    self.log(error);
                }
                // Said as in the agents' answers, without the batch's place.
                let warnings = applied
                    .into_iter()
                    .flat_map(|a| a.warnings)
                    .map(|warning| oxy_core::script_files::without_command(&warning))
                    .collect();
                Some((warnings, scripts))
            }
            Err(error) => {
                self.history
                    .cancel(&mut self.state.project, &mut self.state.images);
                self.warn(format!("{label}: {}", error.message));
                None
            }
        }
    }

    /// Moves the script `path` of the object `entity` to the place `to` of its list, as its own
    /// undo step.
    fn move_script(&mut self, entity: &Id, path: &str, to: usize) {
        self.finish_history(true);
        self.history
            .begin("Reordenar scripts", &self.state.project, &self.state.images);
        if let Some(e) = self.scene_mut().entity_mut(entity)
            && let Some(at) = e.scripts.iter().position(|s| s.path == path)
            && to < e.scripts.len()
        {
            let script = e.scripts.remove(at);
            e.scripts.insert(to, script);
        }
        if let Err(error) = self
            .history
            .commit(&self.state.project, &mut self.state.images)
        {
            self.log(error);
        }
        self.history
            .begin("Editar projeto", &self.state.project, &self.state.images);
    }

    /// The attributes of `entity` by the attached script that declares them (see
    /// [`group_attributes`]).
    pub(super) fn attribute_groups(&self, entity: &Entity) -> Vec<(Option<String>, Vec<String>)> {
        let declared: BTreeMap<&str, Vec<&str>> = entity
            .attributes
            .keys()
            .map(|name| {
                let by = self.script_status.declaring(&entity.scripts, name);
                (name.as_str(), by)
            })
            .collect();
        group_attributes(&entity.scripts, &declared)
    }
}

/// The attributes of an object by the attached script that declares them, in the order the
/// scripts run; one that two scripts declare stays with the first. Those no attached script
/// declares come last, under no script. A group is never empty: a script that declares nothing
/// has no card.
pub(crate) fn group_attributes(
    scripts: &[oxy_core::script::ScriptRef],
    declared: &BTreeMap<&str, Vec<&str>>,
) -> Vec<(Option<String>, Vec<String>)> {
    let mut groups: Vec<(Option<String>, Vec<String>)> = Vec::new();
    for script in scripts {
        if !groups
            .iter()
            .any(|(path, _)| path.as_deref() == Some(&script.path))
        {
            groups.push((Some(script.path.clone()), Vec::new()));
        }
    }
    let mut loose = Vec::new();
    for (name, by) in declared {
        let group = by.first().and_then(|first| {
            groups
                .iter_mut()
                .find(|(path, _)| path.as_deref() == Some(*first))
        });
        match group {
            Some((_, names)) => names.push((*name).to_owned()),
            None => loose.push((*name).to_owned()),
        }
    }
    groups.push((None, loose));
    groups.retain(|(_, names)| !names.is_empty());
    groups
}

/// The title of the card of the attributes a script declares, or of those none does.
pub(crate) fn attributes_title(script: Option<&str>) -> String {
    script.map_or_else(
        || "Atributos".to_owned(),
        |path| format!("Atributos ({})", file_name(path)),
    )
}

/// The `blocks` of the object `object`, one under the other; `attributes` draws the editors of
/// the attributes a card names (those of no script with `true`). While a test runs
/// (`playing`), what edits the scene waits. What a script's block asked for.
pub(crate) fn block_list(
    ui: &mut egui::Ui,
    object: &str,
    blocks: &[Block],
    playing: bool,
    attributes: &mut dyn FnMut(&mut egui::Ui, &[String], bool),
) -> Option<ScriptAction> {
    let count = blocks
        .iter()
        .filter(|block| !matches!(block, Block::Loose(_)))
        .count();
    let mut action = None;
    let mut index = 0;
    for block in blocks {
        match block {
            Block::Card(row, names) => {
                let mut body = |ui: &mut egui::Ui| attributes(ui, names, false);
                let salt = ("attributes", object, Some(&row.path));
                let place = (index, count);
                let asked = script_block(ui, salt, row, place, playing, Some(&mut body));
                action = asked.or(action);
                index += 1;
            }
            Block::Line(row) => {
                let asked = script_block(ui, (), row, (index, count), playing, None);
                action = asked.or(action);
                index += 1;
            }
            Block::Loose(names) => {
                let salt = ("attributes", object, None::<&String>);
                crate::widgets::card(ui, salt, "Atributos", None, None, |ui| {
                    attributes(ui, names, true)
                });
            }
        }
    }
    action
}

/// How the card of a script says what the object lacks of it: "Faltam 2 atributos: A, B".
pub(crate) fn missing_line(missing: &[String]) -> String {
    match missing {
        [one] => format!("Falta 1 atributo: {one}"),
        many => format!("Faltam {} atributos: {}", many.len(), many.join(", ")),
    }
}

/// What a card asks for when the object lacks attributes its script declares, whether the card
/// is open or not: the line that says which (unless the card's problem already does), the
/// button for this object and, when other objects of the scenes lack them too, the one for all.
fn missing_actions(
    ui: &mut egui::Ui,
    row: &ScriptRow,
    playing: bool,
    line: bool,
) -> Option<ScriptAction> {
    let mut asked = None;
    if line {
        ui.horizontal(|ui| {
            ui.add_space(4.);
            ui.add(
                egui::Label::new(
                    RichText::new(missing_line(&row.missing))
                        .size(12.)
                        .color(theme::WARNING),
                )
                .wrap(),
            );
        });
    }
    let create = egui::Button::new(
        RichText::new("Criar atributos que faltam")
            .size(13.)
            .color(theme::TEXT),
    )
    .fill(theme::BG_RAISED)
    .stroke(egui::Stroke::new(1., theme::BORDER))
    .corner_radius(3)
    .min_size(egui::vec2(0., 24.));
    let create = ui
        .add_enabled(!playing, create)
        .on_hover_text(
            "Cria neste objeto, com o valor que o script define, os atributos que os scripts \
             dele pedem e ele não tem. Um passo de Ctrl+Z.",
        )
        .on_disabled_hover_text(EDIT_DURING_TEST);
    crate::icons::register_qa(ui, "Criar atributos que faltam", create.rect);
    if create.clicked() {
        asked = Some(ScriptAction::CreateMissing);
    }
    if row.lacking > 1 {
        let text = format!("Criar nos {} objetos que usam o script", row.lacking);
        let all = egui::Button::new(RichText::new(&text).size(12.).color(theme::ACCENT_BRIGHT))
            .frame(false);
        let all = ui
            .add_enabled(!playing, all)
            .on_hover_text(format!(
                "Cria os atributos que faltam em todos os objetos das cenas que usam {}. Um \
                 passo de Ctrl+Z.",
                file_name(&row.path)
            ))
            .on_disabled_hover_text(EDIT_DURING_TEST);
        crate::icons::register_qa(ui, &text, all.rect);
        if all.clicked() {
            asked = Some(ScriptAction::CreateMissingEverywhere(row.path.clone()));
        }
    }
    ui.add_space(2.);
    asked
}

/// The block of the script `row`, the `place.0`th of the `place.1` its object attaches: a card
/// around `attributes`, the editors of what it declares, or a line when it has none to show.
/// The header has the script's mark, the Ligado switch and the menu; a card whose object lacks
/// attributes says which in amber, with the buttons that create them. What was asked.
fn script_block(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash,
    row: &ScriptRow,
    place: (usize, usize),
    playing: bool,
    attributes: Option<&mut dyn FnMut(&mut egui::Ui)>,
) -> Option<ScriptAction> {
    let name = file_name(&row.path);
    let (index, count) = place;
    let mut asked = None;
    let mut menu = |ui: &mut egui::Ui| {
        if ui.button("Ver código").clicked() {
            let (path, line) = row.view.clone();
            asked = Some(ScriptAction::View(path, line));
            ui.close();
        }
        if ui.button("Desanexar").clicked() {
            asked = Some(ScriptAction::Detach(row.path.clone()));
            ui.close();
        }
        if ui
            .add_enabled(index > 0, egui::Button::new("Mover para cima"))
            .clicked()
        {
            asked = Some(ScriptAction::Move(row.path.clone(), index - 1));
            ui.close();
        }
        if ui
            .add_enabled(index + 1 < count, egui::Button::new("Mover para baixo"))
            .clicked()
        {
            asked = Some(ScriptAction::Move(row.path.clone(), index + 1));
            ui.close();
        }
    };
    let color = if row.failure.is_some() {
        theme::ERROR
    } else {
        theme::ACCENT_BRIGHT
    };
    let mark = |ui: &egui::Ui, rect: Rect| crate::icons::braces(ui.painter(), rect, color);
    let tip = format!("{}\n{}", row.path, script_status::users(row.users));
    let (switch, more) = (format!("{name} ligado"), format!("Mais ações de {name}"));
    // Off, the object keeps the script but the game runs it without it.
    let mut on = row.enabled;
    // A failure is the card's problem, in red; otherwise what the object lacks, in amber.
    let lacks = attributes.is_some() && !row.missing.is_empty();
    let lacking = missing_line(&row.missing);
    let problem = match (&row.failure, lacks) {
        (Some(failure), _) => Some((failure.as_str(), theme::ERROR)),
        (None, true) => Some((lacking.as_str(), theme::WARNING)),
        (None, false) => None,
    };
    let mut create = None;
    let mut below = |ui: &mut egui::Ui| {
        create = missing_actions(ui, row, playing, row.failure.is_some());
    };
    let header = CardHeader {
        mark: Some(&mark),
        tip: &tip,
        note: if attributes.is_none() && row.declares_none {
            "sem atributos"
        } else {
            ""
        },
        problem,
        below: if lacks { Some(&mut below) } else { None },
        switch: Some((&mut on, &switch)),
        menu: Some((&more, &mut menu)),
        ..Default::default()
    };
    match attributes {
        Some(attributes) => {
            let title = attributes_title(Some(&row.path));
            crate::widgets::header_card(ui, salt, &title, header, |ui| attributes(ui));
        }
        None => {
            ui.push_id(("script", &row.path), |ui| {
                crate::widgets::line_card(ui, name, header);
            })
            .inner
        }
    }
    if on != row.enabled {
        asked = Some(ScriptAction::Switch(row.path.clone(), on));
    }
    create.or(asked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_go_under_the_script_that_declares_them_and_no_card_is_empty() {
        let script = |path: &str| oxy_core::script::ScriptRef::new(path);
        let scripts = [
            script("Pista/plataforma.luau"),
            script("Comum/vida.luau"),
            script("Comum/vazio.luau"),
        ];
        let declared = BTreeMap::from([
            ("velocidade", vec!["Pista/plataforma.luau"]),
            // Declared by two: it stays with the first that runs.
            ("vida", vec!["Pista/plataforma.luau", "Comum/vida.luau"]),
            ("escudo", vec!["Comum/vida.luau"]),
            ("chave", vec![]),
        ]);
        let groups = group_attributes(&scripts, &declared);
        assert_eq!(
            groups,
            vec![
                (
                    Some("Pista/plataforma.luau".to_owned()),
                    vec!["velocidade".to_owned(), "vida".to_owned()]
                ),
                (
                    Some("Comum/vida.luau".to_owned()),
                    vec!["escudo".to_owned()]
                ),
                (None, vec!["chave".to_owned()]),
            ]
        );
        // Nothing to show: no script declares anything and the object has no attribute.
        assert!(group_attributes(&scripts[2..], &BTreeMap::new()).is_empty());
        assert_eq!(
            attributes_title(Some("Pista/plataforma.luau")),
            "Atributos (plataforma.luau)"
        );
        assert_eq!(attributes_title(None), "Atributos");
    }

    fn row(path: &str) -> ScriptRow {
        ScriptRow {
            path: path.into(),
            enabled: true,
            users: 1,
            failure: None,
            view: (path.into(), 1),
            declares_none: false,
            missing: Vec::new(),
            lacking: 0,
        }
    }

    #[test]
    fn a_script_whose_attributes_the_object_lacks_is_a_card_even_with_none_of_them() {
        let lacking = ScriptRow {
            missing: vec!["Escudo".to_owned(), "Nome".to_owned()],
            lacking: 1,
            ..row("Comum/vida.luau")
        };
        let empty = ScriptRow {
            declares_none: true,
            ..row("Comum/vazio.luau")
        };
        assert_eq!(
            blocks(vec![lacking.clone(), empty.clone()], Vec::new()),
            vec![Block::Card(lacking, Vec::new()), Block::Line(empty)]
        );
        assert_eq!(
            missing_line(&["Tranca".to_owned(), "Velocidade".to_owned()]),
            "Faltam 2 atributos: Tranca, Velocidade"
        );
        assert_eq!(
            missing_line(&["Tranca".to_owned()]),
            "Falta 1 atributo: Tranca"
        );
    }

    /// "Criar nos N objetos que usam o script" creates only what the card's script declares:
    /// an object that also attaches another script lacking attributes keeps lacking those, and
    /// its scripts stay in their order. This object's button creates what all its scripts lack.
    #[test]
    fn creating_on_every_object_gives_only_what_the_cards_script_declares() {
        use oxy_core::document::{Entity, Project, Scene, SceneKind, Value};
        use oxy_core::script::{ScriptRef, ScriptSources};
        const DOOR: &str = "Pista/porta.luau";
        const LIFE: &str = "Comum/vida.luau";
        let sources = ScriptSources::from_texts([
            (
                DOOR,
                "local M = {}\nM.attributes = { Tranca = true }\nreturn M\n",
            ),
            (
                LIFE,
                "local M = {}\nM.attributes = { Escudo = 2 }\nreturn M\n",
            ),
        ]);
        let mut scene = Scene::new("Pista", SceneKind::ThreeD);
        let mut a = Entity::new("Porta A", None);
        a.scripts = vec![ScriptRef::new(DOOR)];
        let mut b = Entity::new("Porta B", None);
        b.scripts = vec![ScriptRef::new(LIFE), ScriptRef::new(DOOR)];
        let ids = [a.id.clone(), b.id.clone()];
        scene.entities.extend([a, b]);
        let scene_id = scene.id.clone();
        let mut project = Project::new("Criar");
        project.scenes = vec![scene];
        project.start_scene = scene_id.clone();
        let targets: Vec<(Id, Id)> = ids
            .iter()
            .map(|id| (scene_id.clone(), id.clone()))
            .collect();
        let before = project.clone();
        let everywhere = create_missing_commands(&targets, Some(DOOR));
        command::apply_with_scripts(&mut project, &scene_id, &everywhere, &sources).unwrap();
        let entity = |project: &Project, index: usize| {
            project.scenes[0].entity(&ids[index]).unwrap().clone()
        };
        for index in 0..2 {
            let e = entity(&project, index);
            assert_eq!(e.attributes.get("Tranca"), Some(&Value::Bool(true)));
            assert_eq!(e.scripts, entity(&before, index).scripts);
        }
        assert!(!entity(&project, 1).attributes.contains_key("Escudo"));
        // This object's button: every script of it.
        let mut here = before.clone();
        let commands = create_missing_commands(&targets[1..], None);
        command::apply_with_scripts(&mut here, &scene_id, &commands, &sources).unwrap();
        let e = entity(&here, 1);
        assert!(e.attributes.contains_key("Tranca") && e.attributes.contains_key("Escudo"));
    }

    #[test]
    fn cards_and_lines_follow_the_order_the_scripts_run_in() {
        let rows = vec![
            row("Comum/som.luau"),
            row("Pista/porta.luau"),
            row("Comum/vazio.luau"),
            row("Comum/vida.luau"),
        ];
        // The groups come in the scripts' order, without those that declare nothing.
        let groups = vec![
            (
                Some("Pista/porta.luau".to_owned()),
                vec!["Aberta".to_owned(), "Velocidade".to_owned()],
            ),
            (Some("Comum/vida.luau".to_owned()), vec!["Vida".to_owned()]),
            (None, vec!["Chave".to_owned()]),
        ];
        assert_eq!(
            blocks(rows.clone(), groups),
            vec![
                Block::Line(rows[0].clone()),
                Block::Card(
                    rows[1].clone(),
                    vec!["Aberta".to_owned(), "Velocidade".to_owned()]
                ),
                Block::Line(rows[2].clone()),
                Block::Card(rows[3].clone(), vec!["Vida".to_owned()]),
                Block::Loose(vec!["Chave".to_owned()]),
            ]
        );
        // No script and no attribute: nothing, not even a hint.
        assert!(blocks(Vec::new(), Vec::new()).is_empty());
        // Attributes alone keep their card.
        assert_eq!(
            blocks(Vec::new(), vec![(None, vec!["Chave".to_owned()])]),
            vec![Block::Loose(vec!["Chave".to_owned()])]
        );
    }

    use egui::{Pos2, Rect, Shape, vec2};

    /// Every place `label` is drawn, top first.
    fn drawn(output: &egui::FullOutput, label: &str) -> Vec<Pos2> {
        fn find(shape: &Shape, label: &str, found: &mut Vec<Pos2>) {
            match shape {
                Shape::Text(text) if text.galley.text() == label => {
                    found.push(text.pos + text.galley.size() * 0.5)
                }
                Shape::Vec(shapes) => shapes.iter().for_each(|s| find(s, label, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for shape in &output.shapes {
            find(&shape.shape, label, &mut found);
        }
        found.sort_by(|a, b| a.y.total_cmp(&b.y));
        found
    }

    /// Whether `label` is drawn cut short, with an ellipsis.
    fn elided(output: &egui::FullOutput, label: &str) -> bool {
        fn find(shape: &Shape, label: &str) -> Option<bool> {
            match shape {
                Shape::Text(text) if text.galley.text() == label => Some(text.galley.elided),
                Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, label)),
                _ => None,
            }
        }
        output
            .shapes
            .iter()
            .find_map(|shape| find(&shape.shape, label))
            .unwrap_or_else(|| panic!("{label} is not drawn"))
    }

    /// A card of a script used by six objects, a line of a script that declares nothing, is off
    /// and failed in the test, and a line of one that does not load.
    fn sample() -> Vec<Block> {
        vec![
            Block::Card(
                ScriptRow {
                    users: 6,
                    ..row("Pista/Checkpoints/checkpoint.luau")
                },
                vec!["Ordem".to_owned()],
            ),
            Block::Line(ScriptRow {
                enabled: false,
                failure: Some("1 erro na linha 25".into()),
                view: ("Pista/contagem.luau".into(), 25),
                declares_none: true,
                ..row("Pista/contagem.luau")
            }),
            Block::Line(ScriptRow {
                failure: Some("1 erro na linha 2".into()),
                view: ("Pista/quebrado.luau".into(), 2),
                ..row("Pista/quebrado.luau")
            }),
        ]
    }

    /// What one frame of the blocks drew and asked, and where the controls named are.
    struct Frame {
        output: egui::FullOutput,
        action: Option<ScriptAction>,
        controls: Vec<Option<Rect>>,
        /// What the blocks took of the panel.
        area: Rect,
    }

    /// The blocks, `width` points wide, one frame with `events`.
    fn frame(
        ctx: &egui::Context,
        blocks: &[Block],
        width: f32,
        events: Vec<egui::Event>,
        controls: &[&str],
    ) -> Frame {
        frame_while(ctx, blocks, width, events, controls, false)
    }

    /// [`frame`] while a test runs (`playing`) or not.
    fn frame_while(
        ctx: &egui::Context,
        blocks: &[Block],
        width: f32,
        events: Vec<egui::Event>,
        controls: &[&str],
        playing: bool,
    ) -> Frame {
        // The registry of the controls' names fills from the frame after it is first asked.
        crate::icons::qa_control_rect(ctx, "");
        let mut action = None;
        let mut found = Vec::new();
        let mut area = Rect::NOTHING;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
            events,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.allocate_ui(vec2(width, 560.), |ui| {
                    action = block_list(ui, "porta", blocks, playing, &mut |ui, names, _| {
                        for name in names {
                            ui.label(name);
                        }
                    });
                    area = ui.min_rect();
                });
            });
            found = controls
                .iter()
                .map(|name| crate::icons::qa_control_rect(ctx, name))
                .collect();
        });
        Frame {
            output,
            action,
            controls: found,
            area,
        }
    }

    fn click(ctx: &egui::Context, blocks: &[Block], at: Pos2) -> Option<ScriptAction> {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let events = vec![egui::Event::PointerMoved(at), button(true)];
        let pressed = frame(ctx, blocks, 260., events, &[]).action;
        let released = frame(ctx, blocks, 260., vec![button(false)], &[]).action;
        pressed.or(released)
    }

    /// Where the control `name` of the blocks is.
    fn control(ctx: &egui::Context, blocks: &[Block], name: &str) -> Pos2 {
        frame(ctx, blocks, 260., vec![], &[name]).controls[0]
            .unwrap_or_else(|| panic!("{name} is not drawn"))
            .center()
    }

    #[test]
    fn a_script_is_a_card_of_its_attributes_or_a_line_and_says_where_it_fails() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let blocks = sample();
        frame(&ctx, &blocks, 260., vec![], &[]);
        let shown = frame(&ctx, &blocks, 260., vec![], &[]);
        for label in [
            "Atributos (checkpoint.luau)",
            "contagem.luau",
            "sem atributos",
            "1 erro na linha 25",
            "quebrado.luau",
        ] {
            assert_eq!(drawn(&shown.output, label).len(), 1, "{label}");
        }
        // Only the script that was read and declares nothing says so: the one that does not
        // load says nothing of its attributes.
        let note = drawn(&shown.output, "sem atributos")[0];
        let line = drawn(&shown.output, "contagem.luau")[0];
        assert!((note.y - line.y).abs() < 2.);
        // Who uses a script is told when its name is pointed at, and its actions are in the menu.
        for label in ["Usado por 6 objetos", "Ligado", "Ver código", "Scripts"] {
            assert!(drawn(&shown.output, label).is_empty(), "{label}");
        }
        // The card is closed until opened: its attributes show then, under the header.
        assert!(drawn(&shown.output, "Ordem").is_empty());
        let title = drawn(&shown.output, "Atributos (checkpoint.luau)")[0];
        assert_eq!(click(&ctx, &blocks, title), None);
        let open = frame(&ctx, &blocks, 260., vec![], &[]);
        let attribute = drawn(&open.output, "Ordem")[0];
        let line = drawn(&open.output, "contagem.luau")[0];
        assert!(title.y < attribute.y && attribute.y < line.y);
        // The failure comes under the line's name.
        assert!(drawn(&open.output, "1 erro na linha 25")[0].y > line.y);
        // The switch of each asks for the other state.
        let switch = control(&ctx, &blocks, "checkpoint.luau ligado");
        assert_eq!(
            click(&ctx, &blocks, switch),
            Some(ScriptAction::Switch(
                "Pista/Checkpoints/checkpoint.luau".into(),
                false
            ))
        );
        let switch = control(&ctx, &blocks, "contagem.luau ligado");
        assert_eq!(
            click(&ctx, &blocks, switch),
            Some(ScriptAction::Switch("Pista/contagem.luau".into(), true))
        );
    }

    /// The card of a script whose attributes the object lacks, closed: Tranca and Velocidade
    /// missing on six objects, Aberta present; then a closed card with one missing on this
    /// object only, which also fails.
    fn lacking() -> Vec<Block> {
        vec![
            Block::Card(
                ScriptRow {
                    missing: vec!["Tranca".to_owned(), "Velocidade".to_owned()],
                    lacking: 6,
                    ..row("Pista/porta.luau")
                },
                vec!["Aberta".to_owned()],
            ),
            Block::Card(
                ScriptRow {
                    missing: vec!["Escudo".to_owned()],
                    lacking: 1,
                    failure: Some("1 erro na linha 25".into()),
                    ..row("Comum/vida.luau")
                },
                Vec::new(),
            ),
        ]
    }

    #[test]
    fn a_card_says_what_the_object_lacks_and_creates_it_here_or_on_every_object() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let blocks = lacking();
        frame(&ctx, &blocks, 260., vec![], &[]);
        let shown = frame(&ctx, &blocks, 260., vec![], &[]);
        // Closed, the cards still tell what is missing and offer to create it.
        assert!(drawn(&shown.output, "Aberta").is_empty());
        for (label, count) in [
            ("Faltam 2 atributos: Tranca, Velocidade", 1),
            ("Falta 1 atributo: Escudo", 1),
            ("Criar atributos que faltam", 2),
            ("Criar nos 6 objetos que usam o script", 1),
            ("1 erro na linha 25", 1),
        ] {
            assert_eq!(drawn(&shown.output, label).len(), count, "{label}");
        }
        // Under the header, in order: what is missing, this object, every object.
        let title = drawn(&shown.output, "Atributos (porta.luau)")[0];
        let line = drawn(&shown.output, "Faltam 2 atributos: Tranca, Velocidade")[0];
        let here = drawn(&shown.output, "Criar atributos que faltam")[0];
        let all = drawn(&shown.output, "Criar nos 6 objetos que usam o script")[0];
        assert!(title.y < line.y && line.y < here.y && here.y < all.y);
        // A failure stays the card's problem, the missing line under it.
        let failure = drawn(&shown.output, "1 erro na linha 25")[0];
        let one = drawn(&shown.output, "Falta 1 atributo: Escudo")[0];
        assert!(failure.y < one.y);
        assert_eq!(
            click(&ctx, &blocks, here),
            Some(ScriptAction::CreateMissing)
        );
        assert_eq!(
            click(&ctx, &blocks, all),
            Some(ScriptAction::CreateMissingEverywhere(
                "Pista/porta.luau".into()
            ))
        );
        // Opened, the attributes it has come under the buttons.
        assert_eq!(click(&ctx, &blocks, title), None);
        let open = frame(&ctx, &blocks, 260., vec![], &[]);
        let attribute = drawn(&open.output, "Aberta")[0];
        assert!(drawn(&open.output, "Criar nos 6 objetos que usam o script")[0].y < attribute.y);
        // While a test runs, the buttons wait.
        let button = |pressed| egui::Event::PointerButton {
            pos: here,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let events = vec![egui::Event::PointerMoved(here), button(true)];
        let pressed = frame_while(&ctx, &blocks, 260., events, &[], true).action;
        let released = frame_while(&ctx, &blocks, 260., vec![button(false)], &[], true).action;
        assert_eq!(pressed.or(released), None);
    }

    #[test]
    fn the_note_of_a_script_without_attributes_is_told_whole() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        // The card's width with the Properties at their default width (290 of a 1440 window).
        for (name, width, cut) in [
            ("Pista/contagem.luau", 274., false),
            ("Pista/quebrado.luau", 274., false),
            // Narrower, the name gives way first.
            ("Pista/contagem.luau", 240., true),
            (
                "Pista/um_nome_de_script_bem_comprido_mesmo.luau",
                274.,
                true,
            ),
        ] {
            let blocks = vec![Block::Line(ScriptRow {
                declares_none: true,
                failure: Some("1 erro na linha 2".into()),
                ..row(name)
            })];
            frame(&ctx, &blocks, width, vec![], &[]);
            let shown = frame(&ctx, &blocks, width, vec![], &[]);
            assert!(!elided(&shown.output, "sem atributos"), "{name} at {width}");
            // A long name is cut short instead.
            assert_eq!(
                elided(&shown.output, file_name(name)),
                cut,
                "{name} at {width}"
            );
        }
    }

    #[test]
    fn the_blocks_keep_to_the_width_of_the_panel() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let blocks = vec![
            Block::Card(
                row("Pista/um_nome_de_script_bem_comprido_mesmo.luau"),
                vec!["Ordem".to_owned()],
            ),
            Block::Line(ScriptRow {
                failure: Some("2 erros, o primeiro em util.luau, linha 25".into()),
                declares_none: true,
                ..row("Pista/outro_nome_de_script_bem_comprido.luau")
            }),
            Block::Card(
                ScriptRow {
                    missing: vec!["Velocidade_maxima_da_porta".to_owned(), "Tranca".to_owned()],
                    lacking: 12,
                    ..row("Pista/porta_com_nome_comprido.luau")
                },
                Vec::new(),
            ),
        ];
        for width in [260., 200.] {
            frame(&ctx, &blocks, width, vec![], &[]);
            let shown = frame(
                &ctx,
                &blocks,
                width,
                vec![],
                &[
                    "Mais ações de um_nome_de_script_bem_comprido_mesmo.luau",
                    "Mais ações de outro_nome_de_script_bem_comprido.luau",
                    "Mais ações de porta_com_nome_comprido.luau",
                    "Criar atributos que faltam",
                    "Criar nos 12 objetos que usam o script",
                ],
            );
            let area = shown.area;
            assert!(area.width() <= width + 0.5, "{area:?} > {width}");
            // The menus stay inside it, at the right; the buttons of what is missing inside it.
            for (i, control) in shown.controls.iter().enumerate() {
                let control = control.expect("the control is drawn");
                assert!(control.right() <= area.left() + width + 0.5, "{control:?}");
                if i < 3 {
                    assert!(control.left() > area.center().x, "{control:?}");
                }
            }
        }
    }

    #[test]
    fn the_menu_views_detaches_and_moves_from_a_card_and_from_a_line() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let blocks = sample();
        frame(&ctx, &blocks, 260., vec![], &[]);
        // Opens the menu of `name` and clicks its `item`.
        let choose = |name: &str, item: &str| {
            let more = control(&ctx, &blocks, &format!("Mais ações de {name}"));
            assert_eq!(click(&ctx, &blocks, more), None);
            let open = frame(&ctx, &blocks, 260., vec![], &[]);
            for label in [
                "Ver código",
                "Desanexar",
                "Mover para cima",
                "Mover para baixo",
            ] {
                assert_eq!(drawn(&open.output, label).len(), 1, "{label} of {name}");
            }
            click(&ctx, &blocks, drawn(&open.output, item)[0])
        };
        const CARD: &str = "Pista/Checkpoints/checkpoint.luau";
        const LINE: &str = "Pista/contagem.luau";
        // The line fails: Ver código opens at the failing line.
        assert_eq!(
            choose("contagem.luau", "Ver código"),
            Some(ScriptAction::View(LINE.into(), 25))
        );
        assert_eq!(
            choose("contagem.luau", "Desanexar"),
            Some(ScriptAction::Detach(LINE.into()))
        );
        assert_eq!(
            choose("contagem.luau", "Mover para cima"),
            Some(ScriptAction::Move(LINE.into(), 0))
        );
        assert_eq!(
            choose("checkpoint.luau", "Ver código"),
            Some(ScriptAction::View(CARD.into(), 1))
        );
        assert_eq!(
            choose("checkpoint.luau", "Desanexar"),
            Some(ScriptAction::Detach(CARD.into()))
        );
        assert_eq!(
            choose("checkpoint.luau", "Mover para baixo"),
            Some(ScriptAction::Move(CARD.into(), 1))
        );
        // The first has nowhere up to go, nor the last down: the click closes the menu at most.
        assert_eq!(choose("checkpoint.luau", "Mover para cima"), None);
        frame(&ctx, &blocks, 260., vec![egui::Event::PointerGone], &[]);
        click(&ctx, &blocks, egui::pos2(700., 500.));
        assert_eq!(choose("quebrado.luau", "Mover para baixo"), None);
        frame(&ctx, &blocks, 260., vec![egui::Event::PointerGone], &[]);
        click(&ctx, &blocks, egui::pos2(700., 500.));
        assert_eq!(
            choose("contagem.luau", "Mover para baixo"),
            Some(ScriptAction::Move(LINE.into(), 2))
        );
    }
}
