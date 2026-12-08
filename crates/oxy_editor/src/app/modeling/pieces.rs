//! Separar em nova peça and Unir peças: the editor's side of `oxy_core::pieces`. Each one is a
//! single step of the history, with the images it copies or makes.
use super::*;
use oxy_core::pieces::{self, Place};

/// What the Hierarchy's menu and its tooltip say about Unir peças.
pub(in crate::app) const JOIN_LABEL: &str = "Unir peças";
pub(in crate::app) const JOIN_SHORTCUT: &str = "Ctrl+J";
pub(in crate::app) const JOIN_TIP: &str = "As outras peças entram na malha da primeira selecionada, cada uma onde está. As \
     pinturas vão para uma textura só. O caminho de volta é Malha → Separar em nova peça, com \
     as faces selecionadas.";
const SEPARATE_TIP: &str = "As faces selecionadas saem desta peça e viram outra, no mesmo lugar e com a mesma pintura. \
     Hierarquia → Unir peças junta de novo.";

/// Why Separar em nova peça cannot start on this mode and selection; nothing when it can. What
/// the mesh itself refuses, such as the whole piece selected, is told when it is asked.
pub(super) fn separate_refusal(selection: &Components) -> Option<&'static str> {
    (selection.mode != Mode::Face || selection.ids.is_empty())
        .then_some("Selecione, no modo Face, as faces que vão virar uma nova peça.")
}

/// Whether the Hierarchy offers Unir peças for a selection of `count` objects.
pub(in crate::app) fn join_offered(count: usize) -> bool {
    count >= 2
}

/// Ctrl+J, once per press: held down, it must not go on joining step after step.
pub(in crate::app) fn join_key(input: &egui::InputState) -> bool {
    input.modifiers.matches_exact(egui::Modifiers::COMMAND)
        && crate::widgets::pressed_once(input, egui::Key::J)
}

/// What the status line says after Separar em nova peça took `faces` faces to the piece `name`.
fn separated_summary(faces: usize, name: &str) -> String {
    if faces == 1 {
        format!("1 face virou a peça {name}")
    } else {
        format!("{faces} faces viraram a peça {name}")
    }
}

/// What the Console says after Unir peças joined `count` pieces, the first included.
fn joined_summary(count: usize, name: &str) -> String {
    format!("{count} peças unidas em {name}.")
}

impl Editor {
    /// The entry of the Malha menu, in the section Peça.
    pub(super) fn separate_item(&mut self, ui: &mut egui::Ui) {
        let reason = if self.mesh_operation_active() {
            Some("Termine ou cancele a operação em curso.")
        } else {
            separate_refusal(&self.modeling.selection)
        };
        let response = ui
            .add_enabled(reason.is_none(), egui::Button::new("Separar em nova peça"))
            .on_hover_text(SEPARATE_TIP)
            .on_disabled_hover_text(reason.unwrap_or_default());
        if response.clicked() {
            self.separate_faces();
            ui.close();
        }
    }
    /// Separar em nova peça: the selected faces become a piece beside the one being edited, or
    /// inside it when it is the object the Studio has open, so the new piece stays in the
    /// model. The new piece is what stays selected.
    pub(crate) fn separate_faces(&mut self) {
        if self.mesh_operation_active() {
            self.warn("Termine ou cancele a operação em curso antes de separar as faces.");
            return;
        }
        if !self.studio.animation.drafts.is_empty() || self.studio.playing {
            self.warn("Pause e grave ou descarte a pose provisória antes de editar a geometria na pose-base.");
            return;
        }
        if let Some(reason) = separate_refusal(&self.modeling.selection) {
            self.warn(reason);
            return;
        }
        // Also makes sure one piece is selected, and brings the selection up to date with it.
        if let Err(error) = self.model_source() {
            self.warn(error);
            return;
        }
        let Some(id) = self.selected.clone() else {
            return;
        };
        let faces = self.modeling.selection.ids.clone();
        let place = if self.studio.focus.as_deref() == Some(id.as_str()) {
            Place::Inside
        } else {
            Place::Beside
        };
        self.cancel_mesh_operation();
        self.land_paint_piece();
        self.finish_history(true);
        self.history.begin(
            "Separar em nova peça",
            &self.state.project,
            &self.state.images,
        );
        let root = self.project_root();
        let scene = self.scene_id.clone();
        let made = pieces::separate(
            &mut self.state.project,
            &mut self.state.images,
            root.as_deref(),
            &scene,
            &id,
            &faces,
            place,
        );
        match made {
            Ok(made) => {
                if let Some(texture) = &made.texture {
                    self.refresh_texture(texture);
                }
                self.modeling.source = None;
                self.modeling.selection.ids.clear();
                self.select(Some(made.piece.clone()));
                self.finish_history(true);
                let new = self.scene().entity(&made.piece);
                let name = new.map(|e| e.name.clone()).unwrap_or_default();
                let revision = new
                    .and_then(|e| e.mesh.as_ref())
                    .map(EditableMesh::revision);
                let text = separated_summary(faces.len(), &name);
                self.log(format!("{text}."));
                self.modeling.note = Some(Note {
                    text,
                    entity: Some(made.piece),
                    revision,
                    selection: self.modeling.selection.clone(),
                });
            }
            Err(error) => {
                self.history
                    .cancel(&mut self.state.project, &mut self.state.images);
                self.warn(error);
            }
        }
    }
    /// Unir peças: the other selected pieces enter the mesh of the first one selected, which is
    /// what stays selected.
    pub(crate) fn join_pieces(&mut self) {
        if self.mesh_operation_active() {
            self.warn("Termine o gesto de modelagem ou pressione Esc antes de unir peças.");
            return;
        }
        if !self.structural_ready() {
            return;
        }
        let ids = self.selection.ids.clone();
        self.cancel_box_selection();
        self.cancel_mesh_operation();
        self.forget_last_mesh_operation();
        // The pieces may go to one image, made of the pixels of each.
        self.land_paint_piece();
        self.finish_history(true);
        self.history
            .begin(JOIN_LABEL, &self.state.project, &self.state.images);
        let root = self.project_root();
        let scene = self.scene_id.clone();
        let joined = pieces::join(
            &mut self.state.project,
            &mut self.state.images,
            root.as_deref(),
            &scene,
            &ids,
        );
        match joined {
            Ok(joined) => {
                if let Some(texture) = &joined.texture {
                    self.refresh_texture(texture);
                }
                self.modeling.source = None;
                self.modeling.selection.ids.clear();
                self.select(Some(joined.piece.clone()));
                self.finish_history(true);
                let name = self
                    .scene()
                    .entity(&joined.piece)
                    .map(|e| e.name.clone())
                    .unwrap_or_default();
                self.log(joined_summary(ids.len(), &name));
                for note in joined.notes {
                    self.warn(note);
                }
            }
            Err(error) => {
                self.history
                    .cancel(&mut self.state.project, &mut self.state.images);
                self.warn(error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selected(mode: Mode, count: u32) -> Components {
        Components {
            mode,
            ids: (0..count).collect(),
            through: false,
        }
    }

    #[test]
    fn separar_asks_for_faces_selected_in_face_mode() {
        assert!(separate_refusal(&selected(Mode::Face, 1)).is_none());
        assert!(separate_refusal(&selected(Mode::Face, 6)).is_none());
        for (mode, count) in [
            (Mode::Face, 0),
            (Mode::Edge, 2),
            (Mode::Vertex, 3),
            (Mode::Object, 0),
        ] {
            let reason = separate_refusal(&selected(mode, count)).unwrap();
            assert!(
                reason.contains("modo Face") && reason.ends_with('.'),
                "{reason}"
            );
        }
    }

    #[test]
    fn unir_is_offered_from_two_pieces_on_and_says_the_way_back() {
        assert!(!join_offered(0) && !join_offered(1));
        assert!(join_offered(2) && join_offered(7));
        assert_eq!((JOIN_LABEL, JOIN_SHORTCUT), ("Unir peças", "Ctrl+J"));
        assert!(JOIN_TIP.contains("primeira selecionada"));
        assert!(JOIN_TIP.contains("textura só"));
        assert!(JOIN_TIP.contains("Malha → Separar em nova peça"));
        assert!(SEPARATE_TIP.contains("Unir peças"));
    }

    #[test]
    fn the_summaries_count_in_the_persons_words() {
        assert_eq!(
            separated_summary(1, "Caixa (parte)"),
            "1 face virou a peça Caixa (parte)"
        );
        assert_eq!(
            separated_summary(4, "Asa (parte)"),
            "4 faces viraram a peça Asa (parte)"
        );
        assert_eq!(joined_summary(3, "Base"), "3 peças unidas em Base.");
    }

    /// Whether a key press joins; `held` looks at the frame after it, while it repeats.
    fn joins(key: egui::Key, modifiers: egui::Modifiers, held: bool) -> bool {
        let ctx = egui::Context::default();
        let mut result = false;
        for frame in 0..=u32::from(held) {
            let input = egui::RawInput {
                modifiers,
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: frame > 0,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                result = ctx.input(join_key);
            });
        }
        result
    }

    #[test]
    fn ctrl_j_joins_once_per_press_and_only_with_ctrl_alone() {
        use egui::{Key, Modifiers};
        // Ctrl as Windows reports it: the command modifier with it.
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        assert!(joins(Key::J, ctrl, false));
        assert!(!joins(Key::J, ctrl, true));
        assert!(!joins(Key::J, Modifiers::NONE, false));
        assert!(!joins(Key::J, ctrl | Modifiers::SHIFT, false));
        assert!(!joins(Key::J, ctrl | Modifiers::ALT, false));
        // The keys beside it keep what they do.
        for key in [Key::D, Key::L, Key::A, Key::S, Key::Z, Key::Y] {
            assert!(!joins(key, ctrl, false));
        }
    }
}
