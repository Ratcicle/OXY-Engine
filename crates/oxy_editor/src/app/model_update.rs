//! Atualizar modelo…: the copy of a model the person right-clicked, taken from its placement's
//! root whatever piece was clicked, becomes the model's new content, as an agent's
//! `save_model` with `replace` does it: one undo step ("Substituir modelo"), the same refusals.
//! A dialog says first what changes (the pieces, from how many to how many), what does not
//! (the copies already placed, this one too) and that the model stays straight and keeps its
//! name; when the copy cannot go (it sits inside another copy of the same model, or it points
//! to objects outside it) the dialog says why, by the objects' names, and offers no update.
use super::*;
use crate::icons::Icon;
use crate::{theme, widgets};
use egui::RichText;
use oxy_core::command::{Command, outside_references};
use std::collections::HashSet;

/// The item of the object's menu, in the Hierarchy and on the scene.
pub(crate) const ITEM: &str = "Atualizar modelo…";
/// The undo step, the one an agent's replace makes.
pub(crate) const STEP: &str = "Substituir modelo";
/// The dialog's main button.
pub(crate) const CONFIRM: &str = "Atualizar modelo";
/// The hint under the dialog's lines.
pub(crate) const HINT: &str =
    "Tudo volta com Ctrl+Z. O arquivo do modelo é gravado quando você salvar o projeto.";
/// The warning when the copy points to objects outside it.
pub(crate) const OUTSIDE: &str = "Não dá para atualizar agora: esta cópia usa objetos que estão \
     fora dela. Leve esses objetos para dentro da cópia ou tire as ligações.";

/// The fill of the box of lines.
const BOX_FILL: Color32 = Color32::from_rgb(30, 30, 32);
/// The opening line.
const OPENING: Color32 = Color32::from_rgb(180, 180, 182);

/// What the dialog shows under its opening.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Body {
    /// The update can go: the three lines of the box.
    Lines(Vec<String>),
    /// The copy sits inside another copy of the same model.
    Nested(String),
    /// The copy points outside it: (object, what points where), names only.
    Outside(Vec<(String, String)>),
}

/// The open dialog: which copy updates which model, and what it says.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ModelUpdate {
    pub(crate) scene: Id,
    /// The root of the copy, whichever piece was clicked.
    pub(crate) root: Id,
    pub(crate) model: Id,
    pub(crate) title: String,
    pub(crate) opening: String,
    pub(crate) body: Body,
    /// Why the update did not go when it was confirmed, kept in the dialog.
    pub(crate) error: Option<String>,
}

/// The model the object `id` of `scene` is a copy of, when the project still has it with its
/// pieces: where Atualizar modelo… is offered.
pub(crate) fn offered<'a>(project: &'a Project, scene: &Scene, id: &str) -> Option<&'a Asset> {
    let model = scene.entity(id)?.model_source.as_deref()?;
    project
        .asset(model)
        .filter(|asset| asset.kind == AssetKind::Model && asset.model.is_some())
}

/// "1 peça", "3 peças".
fn pieces(count: usize) -> String {
    if count == 1 {
        "1 peça".into()
    } else {
        format!("{count} peças")
    }
}

/// The dialog for the object `clicked` of the scene `scene_id`, from the root of its copy; None
/// when it is no copy of a model the project has.
pub(crate) fn read(project: &Project, scene_id: &str, clicked: &str) -> Option<ModelUpdate> {
    let scene = project.scene(scene_id)?;
    let asset = offered(project, scene, clicked)?;
    let (root, _) = editing::placement_root(scene, clicked)?;
    let copy = scene.entity(&root)?;
    let model = asset.name.clone();
    let title = format!("Atualizar o modelo “{model}”?");
    let opening = format!(
        "O modelo passa a ser igual a esta cópia, {}, com tudo o que está dentro dela.",
        copy.name
    );
    let pieces_taken: HashSet<Id> = scene.descendants(&root).into_iter().collect();
    let body = if editing::placement_nested(scene, &root) {
        Body::Nested(format!(
            "Esta cópia está dentro de outra cópia de {model}. Tire-a de dentro antes de \
             atualizar o modelo."
        ))
    } else {
        let outside = outside_references(scene, &pieces_taken);
        if outside.is_empty() {
            Body::Lines(lines(project, asset, pieces_taken.len()))
        } else {
            Body::Outside(
                outside
                    .iter()
                    .map(|reference| (reference.object.clone(), reference.detail(scene)))
                    .collect(),
            )
        }
    };
    Some(ModelUpdate {
        scene: scene_id.to_owned(),
        root,
        model: asset.id.clone(),
        title,
        opening,
        body,
        error: None,
    })
}

/// The three lines of the box: the pieces, from as many as a copy of the model had to as many
/// as this copy has; the copies already placed, which do not change; and what the model keeps
/// of its root (a model of several roots gets one, named after it).
fn lines(project: &Project, asset: &Asset, after: usize) -> Vec<String> {
    let stored = asset.model.as_deref().unwrap_or_default();
    let roots = stored.iter().filter(|e| e.parent.is_none()).count();
    // A placement puts the roots of a model of several in a group of its own.
    let before = stored.len() + usize::from(roots > 1);
    let first = match after.cmp(&before) {
        std::cmp::Ordering::Equal => format!("O modelo continua com {}.", pieces(before)),
        std::cmp::Ordering::Greater => format!(
            "As peças que você acrescentou dentro da cópia entram no modelo: ele tinha {} e \
             passa a ter {after}.",
            pieces(before)
        ),
        std::cmp::Ordering::Less => format!(
            "As peças que você tirou da cópia saem do modelo: ele tinha {} e passa a ter \
             {after}.",
            pieces(before)
        ),
    };
    // The same count the Library shows as "N colocados", this copy among them.
    let others = editing::placements(project, &asset.id).saturating_sub(1);
    let second = match others {
        0 => "Esta é a única cópia colocada, e ela não muda. Só as próximas cópias saem do \
              modelo novo."
            .to_owned(),
        1 => "A outra cópia já colocada não muda, nem esta. Só as próximas cópias saem do \
              modelo novo."
            .to_owned(),
        n => format!(
            "As outras {n} cópias já colocadas não mudam, nem esta. Só as próximas cópias \
             saem do modelo novo."
        ),
    };
    let third = if roots > 1 {
        format!(
            "O modelo tinha {roots} objetos na raiz. Agora passa a ter um só, chamado “{}”, \
             reto e no tamanho original.",
            asset.name
        )
    } else {
        "O modelo continua reto e com o mesmo nome: o giro, o tamanho e o nome que você deu a \
         esta cópia não vão para ele."
            .to_owned()
    };
    vec![first, second, third]
}

impl ModelUpdate {
    /// The update can go.
    pub(crate) fn ready(&self) -> bool {
        matches!(self.body, Body::Lines(_))
    }
    /// The command it runs, the one an agent sends: the model takes the copy from its root.
    pub(crate) fn command(&self) -> Command {
        Command::SaveModel {
            scene: Some(self.scene.clone()),
            entity: self.root.clone(),
            name: None,
            replace: Some(self.model.clone()),
            folder: None,
        }
    }
    /// What the Console says once it went.
    pub(crate) fn told(&self, project: &Project) -> String {
        let model = project
            .asset(&self.model)
            .map_or_else(String::new, |a| a.name.clone());
        let copy = project
            .scene(&self.scene)
            .and_then(|scene| scene.entity(&self.root))
            .map_or_else(String::new, |e| e.name.clone());
        format!(
            "Modelo {model} atualizado a partir de {copy}. As outras cópias não mudaram. Salve o \
             projeto para gravar em disco."
        )
    }
}

impl Editor {
    /// Opens the dialog for the copy the object `id` belongs to.
    pub(crate) fn open_model_update(&mut self, id: &str) {
        self.model_update = read(&self.state.project, &self.scene_id, id);
    }

    /// The menu item, under Salvar hierarquia como modelo: only on a copy of a model, put out
    /// during the test.
    pub(crate) fn model_update_item(&mut self, ui: &mut egui::Ui, id: &str) {
        let Some(model) = offered(&self.state.project, self.scene(), id).map(|a| a.name.clone())
        else {
            return;
        };
        let item = ui
            .add_enabled(!self.playing(), egui::Button::new(ITEM))
            .on_hover_text(format!(
                "Põe esta cópia, com tudo o que está dentro dela, no lugar do modelo {model} na \
                 Biblioteca."
            ))
            .on_disabled_hover_text(library::EDIT_DURING_TEST);
        if item.clicked() {
            self.open_model_update(id);
            ui.close();
        }
    }

    /// "Atualizar o modelo “Cadeira”?", when open.
    pub(crate) fn model_update_dialog(&mut self, ctx: &egui::Context) {
        let Some(open) = self.model_update.take() else {
            return;
        };
        // Read again each frame: an agent, or an undo, may change the copy or the model while
        // the dialog is open. A copy that is gone closes it.
        let Some(mut dialog) = read(&self.state.project, &open.scene, &open.root) else {
            return;
        };
        dialog.error = open.error;
        let mut confirm = false;
        let mut close = false;
        let response = egui::Modal::new("model_update".into()).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 48.).clamp(160., 460.));
            close = widgets::dialog_header(ui, &dialog.title);
            ui.add(
                egui::Label::new(RichText::new(&dialog.opening).size(12.5).color(OPENING)).wrap(),
            );
            ui.add_space(6.);
            match &dialog.body {
                Body::Lines(lines) => {
                    egui::Frame::new()
                        .fill(BOX_FILL)
                        .stroke(egui::Stroke::new(1., theme::CARD_BORDER))
                        .corner_radius(6)
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 4.;
                            for line in lines {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(line).size(12.5).color(theme::TEXT),
                                    )
                                    .wrap(),
                                );
                            }
                        });
                    ui.add_space(6.);
                    widgets::hint(ui, HINT);
                }
                Body::Nested(why) => widgets::callout(ui, true, why),
                Body::Outside(references) => {
                    widgets::callout(ui, true, OUTSIDE);
                    ui.add_space(4.);
                    // A copy with many links keeps the dialog within the window.
                    egui::ScrollArea::vertical()
                        .id_salt("model_update_outside")
                        .max_height(240.)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 4.;
                            for (object, detail) in references {
                                widgets::reference_row(ui, Icon::Cube, object, detail);
                            }
                        });
                }
            }
            if let Some(error) = &dialog.error {
                ui.add_space(6.);
                widgets::callout(ui, true, error);
            }
            widgets::dialog_footer(ui, |ui| {
                confirm = widgets::primary_button(ui, CONFIRM, dialog.ready()).clicked();
                close |= widgets::secondary_button(ui, "Cancelar").clicked();
            });
        });
        if confirm {
            if self.playing() {
                dialog.error = Some(library::EDIT_DURING_TEST.into());
            } else {
                // The refusals the command has with IDs for agents, the dialog told above by
                // names, read this frame; what is left is rare and has no object to name.
                match self.library_commands(STEP, vec![dialog.command()]) {
                    Ok(_) => {
                        let told = dialog.told(&self.state.project);
                        self.log(told);
                        return;
                    }
                    Err(error) => {
                        dialog.error =
                            Some(format!("Não foi possível atualizar o modelo: {error}."))
                    }
                }
            }
        } else if close || response.should_close() {
            return;
        }
        self.model_update = Some(dialog);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::document::{Entity, Primitive, SceneKind, Transform, Value};

    /// A project whose model Cadeira has three pieces (Cadeira, Assento, Encosto), placed three
    /// times; the third copy is renamed Cadeira 2, turned, scaled and gets two pieces more under
    /// its root, one of them a group with a piece of its own.
    struct Room {
        project: Project,
        scene: Id,
        model: Id,
        copy: Id,
        seat: Id,
    }

    fn room() -> Room {
        let mut project = Project::new("Sala");
        let mut scene = Scene::new("Sala", SceneKind::ThreeD);
        let chair = Entity::new("Cadeira", Some(Primitive::Cube));
        let mut seat = Entity::new("Assento", Some(Primitive::Cube));
        seat.parent = Some(chair.id.clone());
        let mut back = Entity::new("Encosto", Some(Primitive::Cube));
        back.parent = Some(chair.id.clone());
        let original = chair.id.clone();
        scene.entities.extend([chair, seat, back]);
        let scene_id = scene.id.clone();
        project.scenes = vec![scene];
        project.start_scene = scene_id.clone();
        let model = project.save_model(&scene_id, &original, "Cadeira").unwrap();
        project.scenes[0].entities.clear();
        for _ in 0..2 {
            project.instantiate_model(&model, &scene_id).unwrap();
        }
        let copy = project.instantiate_model(&model, &scene_id).unwrap();
        let scene = project.scene_mut(&scene_id).unwrap();
        let root = scene.entity_mut(&copy).unwrap();
        root.name = "Cadeira 2".into();
        root.transform.rotation = [0., 0.5, 0.];
        root.transform.scale = [2.; 3];
        root.transform.position = [4., 0., 1.];
        let mut arm = Entity::new("Braço", Some(Primitive::Cube));
        arm.parent = Some(copy.clone());
        let mut cushion = Entity::new("Almofada", Some(Primitive::Cube));
        cushion.parent = Some(arm.id.clone());
        let seat = scene
            .entities
            .iter()
            .find(|e| e.name == "Assento" && e.parent.as_ref() == Some(&copy))
            .unwrap()
            .id
            .clone();
        scene.entities.extend([arm, cushion]);
        Room {
            project,
            scene: scene_id,
            model,
            copy,
            seat,
        }
    }

    fn lines(dialog: &ModelUpdate) -> &[String] {
        match &dialog.body {
            Body::Lines(lines) => lines,
            other => panic!("the update goes: {other:?}"),
        }
    }

    /// The dialog tells the real numbers, the same copies the Library counts, and always that
    /// the model stays straight and keeps its name.
    #[test]
    fn the_dialog_counts_the_pieces_and_the_other_copies() {
        let room = room();
        let dialog = read(&room.project, &room.scene, &room.copy).unwrap();
        assert_eq!(dialog.title, "Atualizar o modelo “Cadeira”?");
        assert_eq!(
            dialog.opening,
            "O modelo passa a ser igual a esta cópia, Cadeira 2, com tudo o que está dentro dela."
        );
        assert_eq!(
            lines(&dialog),
            [
                "As peças que você acrescentou dentro da cópia entram no modelo: ele tinha 3 \
                 peças e passa a ter 5.",
                "As outras 2 cópias já colocadas não mudam, nem esta. Só as próximas cópias saem \
                 do modelo novo.",
                "O modelo continua reto e com o mesmo nome: o giro, o tamanho e o nome que você \
                 deu a esta cópia não vão para ele.",
            ]
        );
        assert!(dialog.ready());
        assert_eq!(editing::placements(&room.project, &room.model), 3);
        // Another copy, as it was placed: nothing added, and two others.
        let other = room.project.scenes[0]
            .entities
            .iter()
            .find(|e| e.parent.is_none() && e.id != room.copy)
            .unwrap()
            .id
            .clone();
        let dialog = read(&room.project, &room.scene, &other).unwrap();
        assert_eq!(lines(&dialog)[0], "O modelo continua com 3 peças.");
        // The only copy, with a piece taken out.
        let mut project = room.project.clone();
        let scene = project.scene_mut(&room.scene).unwrap();
        scene.entities.retain(|e| {
            (e.parent.as_ref() == Some(&room.copy) || e.id == room.copy)
                && !["Encosto", "Braço"].contains(&e.name.as_str())
        });
        let dialog = read(&project, &room.scene, &room.copy).unwrap();
        assert_eq!(
            lines(&dialog)[..2],
            [
                "As peças que você tirou da cópia saem do modelo: ele tinha 3 peças e passa a \
                 ter 2.",
                "Esta é a única cópia colocada, e ela não muda. Só as próximas cópias saem do \
                 modelo novo.",
            ]
        );
        // An object that came from no model gets no item.
        let scene = room.project.scene(&room.scene).unwrap();
        let arm = scene.entities.iter().find(|e| e.name == "Braço").unwrap();
        assert!(offered(&room.project, scene, &arm.id).is_none());
        assert!(read(&room.project, &room.scene, &arm.id).is_none());
    }

    /// Clicked on a piece inside the copy, the update takes the copy from its root, never the
    /// piece alone; the Library counts the same copies as the dialog, also a copy of one model
    /// put inside a copy of another.
    #[test]
    fn a_piece_inside_the_copy_updates_from_the_root() {
        let mut room = room();
        let from_seat = read(&room.project, &room.scene, &room.seat).unwrap();
        assert_eq!(from_seat.root, room.copy);
        assert_eq!(
            from_seat,
            read(&room.project, &room.scene, &room.copy).unwrap()
        );
        let mut images = TextureCache::default();
        let mut history = CommandHistory::new();
        history.begin(STEP, &room.project, &images);
        oxy_core::command::apply(&mut room.project, &room.scene, &[from_seat.command()]).unwrap();
        history.commit(&room.project, &mut images).unwrap();
        let stored = room
            .project
            .asset(&room.model)
            .unwrap()
            .model
            .clone()
            .unwrap();
        let mut names: Vec<&str> = stored.iter().map(|e| e.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            ["Almofada", "Assento", "Braço", "Cadeira", "Encosto"]
        );
        // A copy of another model put inside this one is its own placement for both counts.
        let mut table = Entity::new("Mesa", Some(Primitive::Cube));
        let scene_id = room.scene.clone();
        let table_id = table.id.clone();
        table.parent = None;
        room.project.scenes[0].entities.push(table);
        let table_model = room
            .project
            .save_model(&scene_id, &table_id, "Mesa")
            .unwrap();
        let placed = room
            .project
            .instantiate_model(&table_model, &scene_id)
            .unwrap();
        room.project
            .scene_mut(&scene_id)
            .unwrap()
            .entity_mut(&placed)
            .unwrap()
            .parent = Some(room.copy.clone());
        assert_eq!(editing::placements(&room.project, &table_model), 1);
        assert_eq!(editing::placements(&room.project, &room.model), 3);
        let shown = library::model::placed_counts(&room.project);
        assert_eq!(shown.get(&table_model), Some(&1));
        assert_eq!(shown.get(&room.model), Some(&3));
    }

    /// A copy inside another copy of the same model is refused, with the text of the dialog.
    #[test]
    fn a_copy_inside_another_copy_of_the_same_model_is_refused() {
        let mut room = room();
        let scene = room.project.scene_mut(&room.scene).unwrap();
        let arm = scene
            .entities
            .iter()
            .find(|e| e.name == "Braço")
            .unwrap()
            .id
            .clone();
        let inner = scene
            .entities
            .iter()
            .find(|e| e.parent.is_none() && e.id != room.copy && e.model_source.is_some())
            .unwrap()
            .id
            .clone();
        scene.entity_mut(&inner).unwrap().parent = Some(arm);
        let dialog = read(&room.project, &room.scene, &inner).unwrap();
        assert_eq!(
            dialog.body,
            Body::Nested(
                "Esta cópia está dentro de outra cópia de Cadeira. Tire-a de dentro antes de \
                 atualizar o modelo."
                    .into()
            )
        );
        assert!(!dialog.ready());
        // The outer copy can go: the model takes the inner one as pieces of its own.
        assert!(
            read(&room.project, &room.scene, &room.copy)
                .unwrap()
                .ready()
        );
    }

    /// What the copy points to outside it is listed by the objects' names, never their IDs;
    /// the command refuses the same, and the agent's text keeps the IDs.
    #[test]
    fn references_outside_the_copy_are_listed_by_name() {
        let mut room = room();
        let scene = room.project.scene_mut(&room.scene).unwrap();
        let key = Entity::new("Chave", Some(Primitive::Cube));
        let key_id = key.id.clone();
        scene.entities.push(key);
        scene
            .entity_mut(&room.seat)
            .unwrap()
            .attributes
            .insert("Alvo".into(), Value::Object(Some(key_id.clone())));
        let dialog = read(&room.project, &room.scene, &room.copy).unwrap();
        assert_eq!(
            dialog.body,
            Body::Outside(vec![("Assento".into(), "atributo Alvo → Chave".into())])
        );
        assert!(!dialog.ready());
        let refused = oxy_core::command::apply(&mut room.project, &room.scene, &[dialog.command()])
            .unwrap_err()
            .to_string();
        assert!(refused.contains(&format!("Assento → atributo Alvo → Chave ({key_id})")));
    }

    /// One undo step restores the model; from a copy turned, scaled and renamed, the model
    /// stays straight and keeps its name, and the next copies come out as before.
    #[test]
    fn one_undo_step_brings_the_model_back_and_it_stays_straight() {
        let mut room = room();
        let before = room.project.clone();
        let dialog = read(&room.project, &room.scene, &room.copy).unwrap();
        let mut images = TextureCache::default();
        let mut history = CommandHistory::new();
        history.begin(STEP, &room.project, &images);
        oxy_core::command::apply(&mut room.project, &room.scene, &[dialog.command()]).unwrap();
        history.commit(&room.project, &mut images).unwrap();
        assert_eq!(STEP, dialog.command().label());
        assert_eq!(history.undo_label(), Some(STEP));
        assert_eq!(
            dialog.told(&room.project),
            "Modelo Cadeira atualizado a partir de Cadeira 2. As outras cópias não mudaram. \
             Salve o projeto para gravar em disco."
        );
        let stored = room
            .project
            .asset(&room.model)
            .unwrap()
            .model
            .clone()
            .unwrap();
        let root = stored.iter().find(|e| e.parent.is_none()).unwrap();
        assert_eq!(root.name, "Cadeira");
        assert_eq!(root.transform, Transform::default());
        assert_eq!(room.project.asset(&room.model).unwrap().name, "Cadeira");
        let next = room
            .project
            .instantiate_model(&room.model, &room.scene)
            .unwrap();
        let placed = room.project.scenes[0].entity(&next).unwrap();
        assert_eq!(
            (placed.name.as_str(), &placed.transform),
            ("Cadeira", &Transform::default())
        );
        // The copy used stays as it was.
        assert_eq!(
            room.project.scenes[0].entity(&room.copy),
            before.scenes[0].entity(&room.copy)
        );
        // The next copy goes, then the update is undone.
        let next_pieces = room.project.scenes[0].descendants(&next);
        room.project.scenes[0]
            .entities
            .retain(|e| !next_pieces.contains(&e.id));
        history.undo(&mut room.project, &mut images).unwrap();
        assert_eq!(room.project, before);
        assert_eq!(history.undo_label(), None);
    }

    /// A model of several roots, from the old layout: the third line says it gets one root,
    /// named after the model; its copies count the group they come in.
    #[test]
    fn a_model_of_several_roots_is_told_it_gets_one() {
        let mut project = Project::new("Jardim");
        let mut scene = Scene::new("Jardim", SceneKind::ThreeD);
        let stones = Entity::new("Pedras", None);
        let stones_id = stones.id.clone();
        let mut a = Entity::new("Pedra A", Some(Primitive::Sphere));
        a.parent = Some(stones_id.clone());
        let mut b = Entity::new("Pedra B", Some(Primitive::Sphere));
        b.parent = Some(stones_id.clone());
        scene.entities.extend([stones, a, b]);
        let scene_id = scene.id.clone();
        project.scenes = vec![scene];
        project.start_scene = scene_id.clone();
        let model = project.save_model(&scene_id, &stones_id, "Pedras").unwrap();
        // The old layout kept the two stones as roots of their own.
        let asset = project.assets.iter_mut().find(|a| a.id == model).unwrap();
        let pieces = asset.model.as_mut().unwrap();
        pieces.retain(|e| e.parent.is_some());
        for piece in pieces.iter_mut() {
            piece.parent = None;
        }
        let copy = project.instantiate_model(&model, &scene_id).unwrap();
        let dialog = read(&project, &scene_id, &copy).unwrap();
        assert_eq!(
            lines(&dialog),
            [
                "O modelo continua com 3 peças.",
                "Esta é a única cópia colocada, e ela não muda. Só as próximas cópias saem do \
                 modelo novo.",
                "O modelo tinha 2 objetos na raiz. Agora passa a ter um só, chamado “Pedras”, \
                 reto e no tamanho original.",
            ]
        );
    }
}
