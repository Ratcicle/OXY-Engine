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
use crate::app::script_status::{self, file_name};
use crate::theme;
use crate::widgets::CardHeader;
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

/// One block of the Properties about scripts and attributes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Block {
    /// A script and the attributes it declares.
    Card(ScriptRow, Vec<String>),
    /// A script that declares no attribute.
    Line(ScriptRow),
    /// The attributes no attached script declares.
    Loose(Vec<String>),
}

/// The blocks of an object: its scripts (`rows`) in the order they run, each a card with the
/// attributes `groups` gives it (see [`group_attributes`]) or a line without any, then the
/// attributes of no script.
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
                ScriptRow {
                    path: s.path.clone(),
                    enabled: s.enabled,
                    users: oxy_core::script::attached_by(&self.state.project, &s.path),
                    failure: script_status::failure(&s.path, missing, &places),
                    view: (at.to_owned(), line),
                }
            })
            .collect()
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
        block_list(ui, &id, &blocks, &mut attributes)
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
        let scripts = match self.project_root() {
            Some(root) if command::needs_scripts(&commands) => {
                match persistence::load_scripts(&root) {
                    Ok(scripts) => scripts,
                    Err(error) => {
                        self.warn(format!("{label}: {error}"));
                        return false;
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
                for warning in applied.into_iter().flat_map(|a| a.warnings) {
                    self.warn(oxy_core::script_files::without_command(&warning));
                }
                true
            }
            Err(error) => {
                self.history
                    .cancel(&mut self.state.project, &mut self.state.images);
                self.warn(format!("{label}: {}", error.message));
                false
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
/// the attributes a card names (those of no script with `true`). What a script's block asked
/// for.
pub(crate) fn block_list(
    ui: &mut egui::Ui,
    object: &str,
    blocks: &[Block],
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
                let asked = script_block(ui, salt, row, (index, count), Some(&mut body));
                action = asked.or(action);
                index += 1;
            }
            Block::Line(row) => {
                let asked = script_block(ui, (), row, (index, count), None);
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

/// The block of the script `row`, the `place.0`th of the `place.1` its object attaches: a card
/// around `attributes`, the editors of what it declares, or a line when it declares nothing.
/// The header has the script's mark, the Ligado switch and the menu; what was asked.
fn script_block(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash,
    row: &ScriptRow,
    place: (usize, usize),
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
    let header = CardHeader {
        mark: Some(&mark),
        tip: &tip,
        note: if attributes.is_some() {
            ""
        } else {
            "sem atributos"
        },
        problem: row
            .failure
            .as_deref()
            .map(|failure| (failure, theme::ERROR)),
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
    asked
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
        }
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

    /// A card of a script used by six objects, then a line of a script that is off and fails.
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
                ..row("Pista/contagem.luau")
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
                    action = block_list(ui, "porta", blocks, &mut |ui, names, _| {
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
        ] {
            assert_eq!(drawn(&shown.output, label).len(), 1, "{label}");
        }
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
                ..row("Pista/outro_nome_de_script_bem_comprido.luau")
            }),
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
                ],
            );
            let area = shown.area;
            assert!(area.width() <= width + 0.5, "{area:?} > {width}");
            // The menus stay inside it, at the right.
            for more in &shown.controls {
                let more = more.expect("the menu is drawn");
                assert!(more.right() <= area.left() + width + 0.5, "{more:?}");
                assert!(more.left() > area.center().x, "{more:?}");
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
        assert_eq!(choose("contagem.luau", "Mover para baixo"), None);
    }
}
