//! Tamanho da textura: the dialog that stretches the painting to another size, or changes the
//! area around it and keeps every piece showing the same pixels.
use crate::app::Editor;
use crate::{icons, theme, widgets};
use egui::{Rect, RichText, Sense, Ui, Vec2};
use oxy_core::{
    document::{Id, Project},
    painting::{
        PaintImage,
        resize::{self, Anchor, MAX_SIDE},
    },
};

pub(crate) const TITLE: &str = "Tamanho da textura";
/// The entry of the Textura menu and the button of the Textura card.
pub(crate) const OPEN: &str = "Tamanho da textura…";
pub(crate) const STRETCH: &str = "Esticar a pintura";
pub(crate) const CANVAS: &str = "Mudar a área";
pub(crate) const APPLY: &str = "Aplicar";
/// The main button after a change that loses pixels was refused: the yes the core asks for.
pub(crate) const APPLY_ANYWAY: &str = "Aplicar mesmo assim";
/// The step of the undo history.
const STEP: &str = "Mudar tamanho da textura";

/// What happens to the painting when the texture changes size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// The painting takes the new size, and every UV stays as it is.
    Stretch,
    /// The painting keeps its pixels, and the area around it grows or is cut.
    Canvas,
}

/// The anchors as the dialog lays them out, row after row, with the name of each.
pub(crate) const ANCHORS: [(Anchor, &str); 9] = [
    (Anchor::TopLeft, "Canto de cima à esquerda"),
    (Anchor::Top, "Meio de cima"),
    (Anchor::TopRight, "Canto de cima à direita"),
    (Anchor::Left, "Meio à esquerda"),
    (Anchor::Center, "Centro"),
    (Anchor::Right, "Meio à direita"),
    (Anchor::BottomLeft, "Canto de baixo à esquerda"),
    (Anchor::Bottom, "Meio de baixo"),
    (Anchor::BottomRight, "Canto de baixo à direita"),
];

/// The QA name of the button of an anchor.
pub(crate) fn anchor_label(name: &str) -> String {
    format!("Manter em: {name}")
}

/// "a, b e c".
fn listed(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] => format!("{} e {last}", first.join(", ")),
    }
}

/// The sides of the image where a change of canvas from `from` to `to` around `anchor` adds
/// room, and the sides where it cuts.
fn sides(from: [u32; 2], to: [u32; 2], anchor: Anchor) -> (Vec<&'static str>, Vec<&'static str>) {
    const NAMES: [[&str; 2]; 2] = [["à esquerda", "à direita"], ["em cima", "embaixo"]];
    let offset = resize::canvas_offset(from, to, anchor);
    let (mut grown, mut cut) = (Vec::new(), Vec::new());
    for axis in 0..2 {
        // What the canvas gains before the picture and after it; negative where it cuts.
        let before = offset[axis];
        let after = i64::from(to[axis]) - i64::from(from[axis]) - before;
        for (side, change) in [before, after].into_iter().enumerate() {
            if change > 0 {
                grown.push(NAMES[axis][side]);
            } else if change < 0 {
                cut.push(NAMES[axis][side]);
            }
        }
    }
    (grown, cut)
}

/// One sentence for what Mudar a área does to a texture of `from` pixels.
pub(crate) fn sentence(from: [u32; 2], to: [u32; 2], anchor: Anchor) -> String {
    let around = |sides: &[&str]| {
        if sides.len() == 4 {
            "em toda a volta".to_owned()
        } else {
            listed(sides)
        }
    };
    let (grown, cut) = sides(from, to, anchor);
    match (grown.is_empty(), cut.is_empty()) {
        (true, true) => "O tamanho é o mesmo: nada muda.".into(),
        (false, true) => format!(
            "A pintura fica no lugar e sobra área vazia {}.",
            around(&grown)
        ),
        (true, false) => format!("A pintura fica no lugar e é cortada {}.", around(&cut)),
        (false, false) => format!(
            "A pintura fica no lugar: sobra área vazia {} e ela é cortada {}.",
            around(&grown),
            around(&cut)
        ),
    }
}

/// What the dialog asks for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ResizeDialog {
    texture: Id,
    /// The size of the texture when the dialog opened.
    from: [u32; 2],
    pub(crate) size: [u32; 2],
    pub(crate) mode: Mode,
    pub(crate) anchor: Anchor,
    /// Why the change was refused. When a yes lets it through, the main button gives it.
    refused: Option<(String, bool)>,
}
impl ResizeDialog {
    pub(crate) fn new(texture: Id, size: [u32; 2]) -> Self {
        Self {
            texture,
            from: size,
            size,
            mode: Mode::Stretch,
            anchor: Anchor::TopLeft,
            refused: None,
        }
    }
    /// Whether Aplicar has anything to do.
    fn changes(&self) -> bool {
        self.size != self.from
    }
    /// Whether the last refusal only waits for a yes.
    fn asks_yes(&self) -> bool {
        self.refused.as_ref().is_some_and(|(_, yes)| *yes)
    }
}

/// Why a texture did not change size.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Refusal {
    /// It would change what a piece shows: the person may say yes to that.
    NeedsYes(String),
    Never(String),
}

/// A texture in its new size.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Resized {
    pub(crate) image: PaintImage,
    /// The ready-made shapes that became editable meshes to take new UVs.
    pub(crate) converted: Vec<String>,
}

/// The texture `id` of `project`, whose pixels are `image`, in the `size` and the way the
/// dialog asks for. Changing the area also gives the pieces that show the texture their new
/// UVs, in `project`; `allow_loss` is the yes to a change that alters what a piece shows.
pub(crate) fn resized(
    project: &mut Project,
    id: &str,
    image: &PaintImage,
    size: [u32; 2],
    mode: Mode,
    anchor: Anchor,
    allow_loss: bool,
) -> Result<Resized, Refusal> {
    if mode == Mode::Stretch {
        return image
            .scaled(size)
            .map(|image| Resized {
                image,
                converted: Vec::new(),
            })
            .map_err(Refusal::Never);
    }
    match resize::change_texture_canvas(project, id, image, size, anchor, allow_loss) {
        Ok(change) => Ok(Resized {
            image: change.image,
            converted: change.converted,
        }),
        // Only what a yes lets through is worth asking about.
        Err(error)
            if !allow_loss
                && resize::change_texture_canvas(
                    &mut project.clone(),
                    id,
                    image,
                    size,
                    anchor,
                    true,
                )
                .is_ok() =>
        {
            Err(Refusal::NeedsYes(error))
        }
        Err(error) => Err(Refusal::Never(error)),
    }
}

/// What the Console tells of the shapes a change of area made into meshes.
pub(crate) fn converted_note(names: &[String]) -> Option<String> {
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    match names.as_slice() {
        [] => None,
        [one] => Some(format!(
            "{one} virou malha editável para manter a pintura no lugar."
        )),
        many => Some(format!(
            "{} viraram malha editável para manter a pintura no lugar.",
            listed(many)
        )),
    }
}

/// What the person did in the dialog this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Apply,
    Cancel,
}

/// The nine anchors as a square of small buttons.
fn anchor_grid(ui: &mut Ui, anchor: &mut Anchor) {
    const CELL: f32 = 18.;
    const GAP: f32 = 3.;
    let side = 3. * CELL + 2. * GAP;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    for (index, (value, name)) in ANCHORS.into_iter().enumerate() {
        let at = Vec2::new((index % 3) as f32, (index / 3) as f32) * (CELL + GAP);
        let cell = Rect::from_min_size(rect.min + at, Vec2::splat(CELL));
        let response = ui.interact(cell, ui.id().with(("anchor", index)), Sense::click());
        let label = anchor_label(name);
        icons::register_qa(ui, &label, cell);
        let active = *anchor == value;
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                ui.is_enabled(),
                active,
                &label,
            )
        });
        let fill = if active {
            theme::ACCENT_BRIGHT
        } else if response.hovered() {
            theme::BORDER
        } else {
            theme::BG_HEADER
        };
        ui.painter().rect_filled(cell, 3., fill);
        if response.on_hover_text(name).clicked() {
            *anchor = value;
        }
    }
}

/// The contents of the dialog. `shared` is how many pieces and images show the texture, when
/// more than one.
pub(crate) fn contents(ui: &mut Ui, dialog: &mut ResizeDialog, shared: usize) -> Option<Answer> {
    let asked = (dialog.size, dialog.mode, dialog.anchor);
    let mut answer = None;
    if widgets::dialog_header(ui, TITLE) {
        answer = Some(Answer::Cancel);
    }
    let column = 70.;
    let caption = |ui: &mut Ui, text: &str| {
        ui.allocate_ui_with_layout(
            Vec2::new(column, theme::CONTROL_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(column);
                ui.label(
                    RichText::new(text)
                        .size(theme::LABEL_SIZE)
                        .color(theme::TEXT_MUTED),
                );
            },
        );
    };
    ui.horizontal(|ui| {
        caption(ui, "Tamanho");
        let gap = ui.spacing().item_spacing.x;
        let times = 12.;
        let field = ((ui.available_width() - times - 2. * gap) / 2.).max(40.);
        let [width, height] = &mut dialog.size;
        for (index, side) in [width, height].into_iter().enumerate() {
            if index == 1 {
                ui.add_sized(
                    [times, theme::CONTROL_HEIGHT],
                    egui::Label::new(RichText::new("×").color(theme::TEXT_MUTED)),
                );
            }
            ui.add_sized(
                [field, theme::CONTROL_HEIGHT],
                egui::DragValue::new(side).range(1..=MAX_SIDE).speed(1.),
            )
            .on_hover_text(format!("De 1 a {MAX_SIDE} pixels."));
        }
    });
    ui.add_space(6.);
    widgets::segmented_columns(
        ui,
        &mut dialog.mode,
        &[(Mode::Stretch, STRETCH), (Mode::Canvas, CANVAS)],
        ui.available_width(),
    );
    if dialog.mode == Mode::Canvas {
        ui.add_space(6.);
        ui.horizontal(|ui| {
            caption(ui, "Manter em");
            anchor_grid(ui, &mut dialog.anchor);
            ui.add(
                egui::Label::new(
                    RichText::new(sentence(dialog.from, dialog.size, dialog.anchor))
                        .size(12.)
                        .color(theme::PALETTE_NOTE),
                )
                .wrap(),
            );
        });
    }
    if shared > 1 {
        ui.add_space(4.);
        widgets::hint(
            ui,
            &format!("Vale para as {shared} peças ou imagens que usam esta textura."),
        );
    }
    if asked != (dialog.size, dialog.mode, dialog.anchor) {
        // Another request: what was refused was the one before.
        dialog.refused = None;
    }
    if let Some((why, yes)) = &dialog.refused {
        ui.add_space(6.);
        if *yes {
            widgets::callout(ui, true, why);
        } else {
            ui.add(egui::Label::new(RichText::new(why).size(12.).color(theme::ERROR)).wrap());
        }
    }
    widgets::dialog_footer(ui, |ui| {
        let label = if dialog.asks_yes() {
            APPLY_ANYWAY
        } else {
            APPLY
        };
        if widgets::primary_button(ui, label, dialog.changes())
            .on_disabled_hover_text("O tamanho é o mesmo.")
            .clicked()
        {
            answer = Some(Answer::Apply);
        }
        if widgets::secondary_button(ui, "Cancelar").clicked() {
            answer = Some(Answer::Cancel);
        }
    });
    answer
}

impl Editor {
    /// Opens Tamanho da textura for the texture of the selected piece.
    pub(crate) fn open_texture_size(&mut self) {
        let Some(id) = self.texture_id() else {
            return;
        };
        if !self.ensure_texture(&id) {
            return;
        }
        if let Some(image) = self.state.images.get(&id) {
            self.studio.resize = Some(ResizeDialog::new(id, [image.width, image.height]));
        }
    }
    /// Tamanho da textura, while it is open.
    pub(crate) fn texture_size_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.studio.resize.take() else {
            return;
        };
        // The texture left the project, say by an undo: there is nothing to resize.
        if self.state.project.asset(&dialog.texture).is_none() {
            return;
        }
        let shared = self.texture_uses(&dialog.texture);
        let mut answer = None;
        let response = egui::Modal::new("texture_size".into()).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 48.).clamp(160., 340.));
            answer = contents(ui, &mut dialog, shared);
        });
        if response.should_close() {
            answer = Some(Answer::Cancel);
        }
        match answer {
            Some(Answer::Cancel) => {}
            Some(Answer::Apply) => {
                if let Err(refusal) = self.resize_texture(&dialog) {
                    dialog.refused = Some(match refusal {
                        Refusal::NeedsYes(why) => (why, true),
                        Refusal::Never(why) => (why, false),
                    });
                    self.studio.resize = Some(dialog);
                }
            }
            None => self.studio.resize = Some(dialog),
        }
    }
    /// Gives the texture the size the dialog asks for, in one step of the undo: its pixels and
    /// the UVs of the pieces that show it.
    fn resize_texture(&mut self, dialog: &ResizeDialog) -> Result<(), Refusal> {
        let id = dialog.texture.clone();
        if !self.ensure_texture(&id) {
            return Err(Refusal::Never(
                "Não foi possível ler os pixels desta textura.".into(),
            ));
        }
        let allow_loss = dialog.asks_yes();
        let mut refusal = None;
        let converted = self.own_step(STEP, |editor| {
            let image = editor
                .state
                .images
                .get(&id)
                .ok_or("Não foi possível ler os pixels desta textura.")?;
            let resized = resized(
                &mut editor.state.project,
                &id,
                image,
                dialog.size,
                dialog.mode,
                dialog.anchor,
                allow_loss,
            )
            .map_err(|why| {
                let text = match &why {
                    Refusal::NeedsYes(text) | Refusal::Never(text) => text.clone(),
                };
                refusal = Some(why);
                text
            })?;
            *editor
                .state
                .images
                .get_mut(&id)
                .ok_or("Não foi possível ler os pixels desta textura.")? = resized.image;
            Ok(resized.converted)
        });
        match converted {
            Ok(converted) => {
                // The last stroke was on an image of another size.
                self.studio.forget_stroke();
                self.refresh_texture(&id);
                if let Some(note) = converted_note(&converted) {
                    self.log(note);
                }
                Ok(())
            }
            Err(error) => Err(refusal.unwrap_or(Refusal::Never(error))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::document::{Asset, AssetKind, Entity, Primitive, SceneKind};

    #[test]
    fn the_sentence_says_where_the_room_comes_and_what_is_cut() {
        let from = [256, 256];
        // The prototype's: wider, held by the top left corner.
        assert_eq!(
            sentence(from, [512, 256], Anchor::TopLeft),
            "A pintura fica no lugar e sobra área vazia à direita."
        );
        assert_eq!(
            sentence(from, [512, 512], Anchor::TopLeft),
            "A pintura fica no lugar e sobra área vazia à direita e embaixo."
        );
        assert_eq!(
            sentence(from, [512, 512], Anchor::BottomRight),
            "A pintura fica no lugar e sobra área vazia à esquerda e em cima."
        );
        assert_eq!(
            sentence(from, [512, 256], Anchor::Center),
            "A pintura fica no lugar e sobra área vazia à esquerda e à direita."
        );
        assert_eq!(
            sentence(from, [512, 512], Anchor::Center),
            "A pintura fica no lugar e sobra área vazia em toda a volta."
        );
        assert_eq!(
            sentence(from, [512, 300], Anchor::Top),
            "A pintura fica no lugar e sobra área vazia à esquerda, à direita e embaixo."
        );
        assert_eq!(
            sentence(from, [128, 256], Anchor::Right),
            "A pintura fica no lugar e é cortada à esquerda."
        );
        assert_eq!(
            sentence(from, [128, 128], Anchor::Center),
            "A pintura fica no lugar e é cortada em toda a volta."
        );
        assert_eq!(
            sentence(from, [512, 128], Anchor::BottomLeft),
            "A pintura fica no lugar: sobra área vazia à direita e ela é cortada em cima."
        );
        assert_eq!(
            sentence(from, from, Anchor::Center),
            "O tamanho é o mesmo: nada muda."
        );
        // One odd pixel around the centre goes to the far side, as the core puts it.
        assert_eq!(
            sentence(from, [257, 256], Anchor::Center),
            "A pintura fica no lugar e sobra área vazia à direita."
        );
    }

    #[test]
    fn the_nine_anchors_are_laid_out_as_the_picture_is() {
        let anchors = ANCHORS.map(|(anchor, _)| anchor);
        assert_eq!(
            anchors,
            [
                Anchor::TopLeft,
                Anchor::Top,
                Anchor::TopRight,
                Anchor::Left,
                Anchor::Center,
                Anchor::Right,
                Anchor::BottomLeft,
                Anchor::Bottom,
                Anchor::BottomRight
            ]
        );
        // Each one keeps the corner of the picture where its place in the square says.
        for (index, anchor) in anchors.into_iter().enumerate() {
            let offset = resize::canvas_offset([10, 10], [30, 50], anchor);
            assert_eq!(
                offset,
                [(index % 3) as i64 * 10, (index / 3) as i64 * 20],
                "{anchor:?}"
            );
        }
        let names: std::collections::HashSet<_> = ANCHORS.iter().map(|(_, name)| *name).collect();
        assert_eq!(names.len(), 9);
        assert_eq!(
            anchor_label(ANCHORS[0].1),
            "Manter em: Canto de cima à esquerda"
        );
    }

    #[test]
    fn the_dialog_opens_on_the_size_the_texture_has() {
        let dialog = ResizeDialog::new("atlas".into(), [256, 128]);
        assert_eq!(dialog.size, [256, 128]);
        assert_eq!(
            (dialog.mode, dialog.anchor),
            (Mode::Stretch, Anchor::TopLeft)
        );
        assert!(!dialog.changes() && !dialog.asks_yes());
        let mut wider = dialog.clone();
        wider.size[0] = 512;
        assert!(wider.changes());
        wider.refused = Some(("perderia pixels".into(), true));
        assert!(wider.asks_yes());
        wider.refused = Some(("tamanho recusado".into(), false));
        assert!(!wider.asks_yes());
    }

    /// A project with one cube that shows the texture "atlas".
    fn project() -> Project {
        let mut project = oxy_core::editing::blank_project("Tamanho", SceneKind::ThreeD).unwrap();
        project.assets.push(Asset {
            id: "atlas".into(),
            name: "Atlas".into(),
            path: "Atlas.png".into(),
            kind: AssetKind::Texture,
            model: None,
        });
        let mut piece = Entity::new("Caixa", Some(Primitive::Cube));
        piece.material.texture = Some("atlas".into());
        project.scenes[0].entities.push(piece);
        project
    }
    fn image() -> PaintImage {
        let mut image = PaintImage::new(8, 8, [10, 20, 30, 255]).unwrap();
        image.set_pixel(0, 0, [200, 0, 0, 255]);
        image.set_pixel(7, 7, [0, 200, 0, 255]);
        image
    }

    #[test]
    fn stretching_scales_the_pixels_and_leaves_every_piece_alone() {
        let mut project = project();
        let before = project.clone();
        let image = image();
        let done = resized(
            &mut project,
            "atlas",
            &image,
            [16, 4],
            Mode::Stretch,
            Anchor::Center,
            false,
        )
        .unwrap();
        assert_eq!(done.image, image.scaled([16, 4]).unwrap());
        assert!(done.converted.is_empty());
        assert_eq!(project, before);
        // A size the core refuses is told in its words, and no yes changes that.
        for allow_loss in [false, true] {
            let refused = resized(
                &mut project,
                "atlas",
                &image,
                [0, 4],
                Mode::Stretch,
                Anchor::Center,
                allow_loss,
            )
            .unwrap_err();
            let Refusal::Never(why) = refused else {
                panic!("{refused:?}");
            };
            assert!(why.contains("de 1 a 8192 pixels"), "{why}");
        }
    }

    #[test]
    fn changing_the_area_moves_the_uvs_and_asks_before_losing_pixels() {
        let mut project = project();
        let before = project.clone();
        let image = image();
        let grown = resized(
            &mut project,
            "atlas",
            &image,
            [16, 8],
            Mode::Canvas,
            Anchor::TopLeft,
            false,
        )
        .unwrap();
        assert_eq!(
            grown.image,
            image.with_canvas([16, 8], Anchor::TopLeft).unwrap()
        );
        // The shape became a mesh whose faces show the same pixels, on half the width now.
        assert_eq!(grown.converted, ["Caixa"]);
        let piece = &project.scenes[0].entities[0];
        let mesh = piece.mesh.as_ref().unwrap();
        assert!(piece.primitive.is_none());
        let widest = mesh
            .data()
            .faces
            .iter()
            .flat_map(|face| &face.corners)
            .map(|corner| corner.uv[0])
            .fold(0., f32::max);
        assert!((widest - 0.5).abs() < 1e-6, "{widest}");

        // The cube shows the whole image: a cut needs a yes, and until then nothing changes.
        let mut project = before.clone();
        let refused = resized(
            &mut project,
            "atlas",
            &image,
            [4, 8],
            Mode::Canvas,
            Anchor::TopLeft,
            false,
        )
        .unwrap_err();
        let Refusal::NeedsYes(why) = refused else {
            panic!("{refused:?}");
        };
        assert!(why.contains("cortaria pixels que a peça mostra"), "{why}");
        assert_eq!(project, before);
        let cut = resized(
            &mut project,
            "atlas",
            &image,
            [4, 8],
            Mode::Canvas,
            Anchor::TopLeft,
            true,
        )
        .unwrap();
        assert_eq!([cut.image.width, cut.image.height], [4, 8]);
        assert_ne!(project, before);
        // What no yes lets through is not asked about.
        let mut project = before.clone();
        let refused = resized(
            &mut project,
            "atlas",
            &image,
            [9000, 8],
            Mode::Canvas,
            Anchor::TopLeft,
            false,
        )
        .unwrap_err();
        assert!(matches!(refused, Refusal::Never(_)), "{refused:?}");
        assert_eq!(project, before);
    }

    #[test]
    fn the_console_names_the_shapes_that_became_meshes() {
        assert_eq!(converted_note(&[]), None);
        assert_eq!(
            converted_note(&["Caixa".into()]).unwrap(),
            "Caixa virou malha editável para manter a pintura no lugar."
        );
        assert_eq!(
            converted_note(&["Caixa".into(), "Roda".into(), "Teto".into()]).unwrap(),
            "Caixa, Roda e Teto viraram malha editável para manter a pintura no lugar."
        );
    }

    /// The texts of the dialog and the width it takes.
    fn drawn(dialog: &mut ResizeDialog, shared: usize) -> (f32, Vec<String>) {
        use egui::{Pos2, Shape, vec2};
        fn texts(shape: &Shape, found: &mut Vec<String>) {
            match shape {
                Shape::Text(text) => found.push(text.galley.text().to_owned()),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, found)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut width = 0.;
        let mut output = None;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
                ..Default::default()
            };
            output = Some(ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.allocate_ui(vec2(340., 500.), |ui| {
                        ui.set_width(340.);
                        assert_eq!(contents(ui, dialog, shared), None);
                        width = ui.min_rect().width();
                    });
                });
            }));
        }
        let mut found = Vec::new();
        for shape in &output.unwrap().shapes {
            texts(&shape.shape, &mut found);
        }
        (width, found)
    }

    #[test]
    fn the_dialog_shows_the_anchor_only_when_the_area_changes() {
        let mut dialog = ResizeDialog::new("atlas".into(), [256, 256]);
        dialog.size = [512, 256];
        let (width, texts) = drawn(&mut dialog, 1);
        assert!(width <= 340.5, "{width}");
        for text in [
            TITLE, "Tamanho", "512", "×", "256", STRETCH, CANVAS, APPLY, "Cancelar",
        ] {
            assert!(texts.iter().any(|found| found == text), "{text}: {texts:?}");
        }
        assert!(!texts.iter().any(|found| found == "Manter em"));
        assert!(!texts.iter().any(|found| found.contains("Vale para")));

        dialog.mode = Mode::Canvas;
        let (width, texts) = drawn(&mut dialog, 3);
        assert!(width <= 340.5, "{width}");
        assert!(texts.iter().any(|found| found == "Manter em"));
        assert!(
            texts
                .iter()
                .any(|found| found == "A pintura fica no lugar e sobra área vazia à direita."),
            "{texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|found| found == "Vale para as 3 peças ou imagens que usam esta textura.")
        );
        // A refusal that waits for a yes changes the main button; drawing keeps it.
        dialog.refused = Some(("O novo tamanho cortaria pixels.".into(), true));
        let (_, texts) = drawn(&mut dialog, 1);
        assert!(texts.iter().any(|found| found == APPLY_ANYWAY));
        assert!(
            texts
                .iter()
                .any(|found| found == "O novo tamanho cortaria pixels.")
        );
        assert!(dialog.asks_yes());
    }
}
