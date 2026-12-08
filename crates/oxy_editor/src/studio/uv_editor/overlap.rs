//! The warning of islands that lie on one another: what it is found from, kept from frame to
//! frame, and the strip that tells it over the texture panel.
use crate::{icons, theme, widgets};
use egui::{Color32, RichText, Sense, Stroke, Ui, Vec2};
use oxy_core::{
    document::{Entity, Id, Primitive},
    geometry::{
        ComponentId, EditableMesh,
        primitives::Parameters,
        uv::{self, Island},
    },
};
use std::sync::Arc;

pub(crate) const SHOW: &str = "Mostrar";
pub(crate) const SEPARATE: &str = "Separar";

/// What the overlaps were found from: the UVs of the piece and the size of the image. While it
/// is the same, so are they.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OverlapKey {
    piece: Id,
    /// The revision of the piece's mesh, or what a ready-made shape is generated from.
    revision: u64,
    shape: Option<(Primitive, u32, [u32; 11])>,
    size: [u32; 2],
}
impl OverlapKey {
    pub(crate) fn new(piece: &Entity, size: [u32; 2]) -> Self {
        Self {
            piece: piece.id.clone(),
            revision: piece.mesh.as_ref().map_or(0, EditableMesh::revision),
            shape: piece
                .primitive
                .filter(|_| piece.mesh.is_none())
                .map(|primitive| {
                    (
                        primitive,
                        piece.segments,
                        Parameters::for_entity(piece).bits(),
                    )
                }),
            size,
        }
    }
}

/// The islands of `mesh` that lie on one another on an image of `size`, in groups; none when
/// the image has no pixels.
pub(crate) fn groups(mesh: &EditableMesh, size: [u32; 2]) -> Vec<Vec<Island>> {
    uv::overlapping_faces(mesh, size)
        .map(|overlaps| uv::overlap_groups(mesh, &overlaps))
        .unwrap_or_default()
}

/// The groups of islands that lie on one another, kept from frame to frame: found again only
/// when the UVs of the piece or the size of its image change.
#[derive(Default)]
pub(crate) struct OverlapCache {
    cached: Option<(OverlapKey, Arc<Vec<Vec<Island>>>)>,
    /// How many times the overlaps were looked for.
    #[cfg(test)]
    pub(crate) builds: u64,
}
impl OverlapCache {
    /// Whether what is kept was found for `key`.
    pub(crate) fn holds(&self, key: &OverlapKey) -> bool {
        self.cached.as_ref().is_some_and(|(old, _)| old == key)
    }
    /// Keeps the groups of `key`, found by `find` when the last ones were of another key.
    pub(crate) fn refresh(&mut self, key: OverlapKey, find: impl FnOnce() -> Vec<Vec<Island>>) {
        if self.holds(&key) {
            return;
        }
        #[cfg(test)]
        {
            self.builds += 1;
        }
        self.cached = Some((key, Arc::new(find())));
    }
    /// There is no piece with an image to look at.
    pub(crate) fn clear(&mut self) {
        self.cached = None;
    }
    pub(crate) fn groups(&self) -> Arc<Vec<Vec<Island>>> {
        self.cached
            .as_ref()
            .map(|(_, groups)| groups.clone())
            .unwrap_or_default()
    }
}

/// How many islands lie on another.
pub(crate) fn island_count(groups: &[Vec<Island>]) -> usize {
    groups.iter().map(Vec::len).sum()
}

/// Every face of the islands that lie on another, which Mostrar selects.
pub(crate) fn faces(groups: &[Vec<Island>]) -> Vec<ComponentId> {
    groups
        .iter()
        .flatten()
        .flat_map(|island| island.faces.iter().copied())
        .collect()
}

/// What the warning says of `islands` islands on one another.
pub(crate) fn sentence(islands: usize) -> String {
    format!("{islands} ilhas ocupam os mesmos pixels: pintar numa pinta a outra.")
}

/// What the person asked of the warning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Select the islands that lie on another.
    Show,
    /// Take them apart.
    Separate,
}

/// The warning over the texture panel: the sentence, wrapped to the width of the panel, and
/// under it Mostrar and Separar at the right.
pub(crate) fn warning(ui: &mut Ui, islands: usize) -> Option<Asked> {
    let mut asked = None;
    egui::Frame::new()
        .fill(Color32::from_rgb(51, 41, 26))
        .stroke(Stroke::new(1., Color32::from_rgb(107, 83, 38)))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(8, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let (icon, _) = ui.allocate_exact_size(Vec2::splat(15.), Sense::hover());
                widgets::warning_icon(ui, icon, theme::WARNING);
                ui.add(
                    egui::Label::new(
                        RichText::new(sentence(islands))
                            .size(12.5)
                            .color(theme::TEXT),
                    )
                    .wrap(),
                );
            });
            // Side by side while the panel has the width for the two, one over the other below.
            let wide = |ui: &Ui, text: &str| {
                let font = egui::FontId::proportional(12.5);
                let text = ui
                    .painter()
                    .layout_no_wrap(text.to_owned(), font, Color32::WHITE);
                text.size().x + 2. * ui.spacing().button_padding.x
            };
            let both = wide(ui, SEPARATE) + ui.spacing().item_spacing.x + wide(ui, SHOW);
            // The row has a height of its own, for the two texts to stand on the same line.
            let (layout, height) = if both <= ui.available_width() {
                let row = egui::Layout::right_to_left(egui::Align::Center);
                (row, theme::CONTROL_HEIGHT)
            } else {
                (egui::Layout::top_down(egui::Align::Max), 0.)
            };
            let size = Vec2::new(ui.available_width(), height);
            ui.allocate_ui_with_layout(size, layout, |ui| {
                let separate = ui
                    .add(egui::Button::new(RichText::new(SEPARATE).size(12.5)))
                    .on_hover_text(
                        "Leva cada ilha que está sobre outra para um espaço livre da textura, \
                         sem mudar a forma dela.",
                    );
                icons::register_qa(ui, SEPARATE, separate.rect);
                if separate.clicked() {
                    asked = Some(Asked::Separate);
                }
                let show = ui
                    .add(egui::Button::new(RichText::new(SHOW).size(12.5)).frame(false))
                    .on_hover_text("Seleciona as ilhas que estão umas sobre as outras.");
                icons::register_qa(ui, SHOW, show.rect);
                if show.clicked() {
                    asked = Some(Asked::Show);
                }
            });
        });
    ui.add_space(4.);
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2 as Uv;
    use oxy_core::geometry::{primitives, uv::UvSelection};

    const SIZE: [u32; 2] = [96, 64];

    fn piece() -> Entity {
        let mut piece = Entity::new("Peça", Some(Primitive::Cube));
        primitives::convert(&mut piece).unwrap();
        piece
    }
    /// The cube with one of its faces moved onto the face beside it on the image.
    fn stacked(piece: &Entity) -> Entity {
        let mesh = piece.mesh.as_ref().unwrap();
        let last = mesh.data().faces[5].id;
        let selection = UvSelection::from_faces(mesh, &[last]);
        let mut stacked = piece.clone();
        stacked.mesh = Some(uv::translate(mesh, &selection, Uv::new(-1. / 3., 0.), SIZE).unwrap());
        stacked
    }

    #[test]
    fn the_warning_counts_the_islands_and_names_their_faces() {
        let piece = piece();
        assert!(groups(piece.mesh.as_ref().unwrap(), SIZE).is_empty());
        let stacked = stacked(&piece);
        let found = groups(stacked.mesh.as_ref().unwrap(), SIZE);
        assert_eq!(found.len(), 1);
        assert_eq!(island_count(&found), 2);
        let all = faces(&found);
        assert!(all.contains(&stacked.mesh.as_ref().unwrap().data().faces[5].id));
        assert_eq!(
            sentence(2),
            "2 ilhas ocupam os mesmos pixels: pintar numa pinta a outra."
        );
        // An image without pixels has nothing to tell.
        assert!(groups(stacked.mesh.as_ref().unwrap(), [0, 64]).is_empty());
        assert_eq!(island_count(&[]), 0);
    }

    #[test]
    fn the_overlaps_are_looked_for_once_for_the_same_uvs_and_image() {
        let piece = piece();
        let stacked = stacked(&piece);
        let mut cache = OverlapCache::default();
        assert!(cache.groups().is_empty());
        for _ in 0..3 {
            let key = OverlapKey::new(&stacked, SIZE);
            cache.refresh(key, || groups(stacked.mesh.as_ref().unwrap(), SIZE));
        }
        assert_eq!(cache.builds, 1);
        assert_eq!(island_count(&cache.groups()), 2);
        cache.refresh(OverlapKey::new(&stacked, SIZE), || panic!("the same piece"));
        // Another image size of the same piece, and the piece before the move.
        cache.refresh(OverlapKey::new(&stacked, [192, 128]), || {
            groups(stacked.mesh.as_ref().unwrap(), [192, 128])
        });
        assert_eq!(cache.builds, 2);
        cache.refresh(OverlapKey::new(&piece, SIZE), Vec::new);
        assert_eq!(cache.builds, 3);
        assert!(cache.groups().is_empty());
        cache.clear();
        cache.refresh(OverlapKey::new(&piece, SIZE), Vec::new);
        assert_eq!(cache.builds, 4);
    }

    #[test]
    fn the_key_follows_the_uvs_the_piece_and_the_size_of_the_image() {
        let piece = piece();
        let base = OverlapKey::new(&piece, SIZE);
        assert_eq!(base, OverlapKey::new(&piece.clone(), SIZE));
        assert_ne!(base, OverlapKey::new(&piece, [128, 64]));
        // The same piece with other UVs: its mesh is another revision.
        assert_ne!(base, OverlapKey::new(&stacked(&piece), SIZE));
        let mut other = piece.clone();
        other.id = "outra peça".into();
        assert_ne!(base, OverlapKey::new(&other, SIZE));
        // What the material looks like and where the piece is do not count.
        let mut moved = piece.clone();
        moved.transform.position = [3., 0., 0.];
        moved.material.nearest = !moved.material.nearest;
        assert_eq!(base, OverlapKey::new(&moved, SIZE));
        // A ready-made shape is told by what generates it.
        let shape = Entity::new("Forma", Some(Primitive::Cylinder));
        let mut more = shape.clone();
        more.segments += 4;
        assert_ne!(OverlapKey::new(&shape, SIZE), OverlapKey::new(&more, SIZE));
        assert_eq!(
            OverlapKey::new(&shape, SIZE),
            OverlapKey::new(&shape.clone(), SIZE)
        );
    }

    /// The right edge of what the warning draws in a panel `width` points wide, and its texts.
    fn drawn(width: f32) -> (f32, Vec<String>) {
        use egui::{Pos2, Rect, Shape, vec2};
        fn texts(shape: &Shape, found: &mut Vec<String>) {
            match shape {
                Shape::Text(text) => found.push(text.galley.text().to_owned()),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, found)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut used = 0.;
        let mut output = None;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 600.))),
                ..Default::default()
            };
            output = Some(ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        ui.allocate_ui(vec2(width, 300.), |ui| {
                            ui.set_max_width(width);
                            assert_eq!(warning(ui, 2), None);
                            used = ui.min_rect().width();
                        });
                    });
            }));
        }
        let mut found = Vec::new();
        for shape in &output.unwrap().shapes {
            texts(&shape.shape, &mut found);
        }
        (used, found)
    }

    #[test]
    fn the_warning_keeps_to_the_width_of_the_panel() {
        // From the narrowest the texture panel gets, less its own margins.
        for width in (84..=520).step_by(4).map(|width| width as f32) {
            let (used, texts) = drawn(width);
            assert!(used <= width + 0.5, "{width}: took {used}");
            for text in [SHOW, SEPARATE] {
                assert!(
                    texts.iter().any(|found| found == text),
                    "{width}: {texts:?}"
                );
            }
            let told: String = texts
                .iter()
                .filter(|text| text.contains("ilhas") || text.contains("pinta"))
                .cloned()
                .collect();
            assert!(told.contains("2 ilhas"), "{width}: {texts:?}");
        }
    }

    #[test]
    fn mostrar_and_separar_stand_on_the_same_line() {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let mut output = None;
        for _ in 0..2 {
            output = Some(ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_max_width(400.);
                    warning(ui, 2);
                });
            }));
        }
        let shapes = output.unwrap().shapes;
        let [show, separate] = [SHOW, SEPARATE].map(|wanted| {
            let mut texts = shapes.iter().filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == wanted => Some(text.pos),
                _ => None,
            });
            texts.next().expect(wanted)
        });
        assert!(show.x < separate.x);
        assert!((show.y - separate.y).abs() < 0.6, "{show:?} {separate:?}");
    }
}
