use super::*;
/// The space at the sides of the card of a shape, and the least it is wide.
const CARD_MARGIN: f32 = 8.;
const CARD_MIN_WIDTH: f32 = 230.;
impl Editor {
    pub(crate) fn create_primitive(&mut self, primitive: Primitive, name: &str) {
        if self.mesh_operation_active() {
            return;
        }
        if !self.studio.animation.drafts.is_empty() || self.studio.playing {
            self.warn("Pause e grave ou descarte a pose provisória antes de criar uma forma.");
            return;
        }
        // Floating pixels cannot land with the card open.
        self.land_paint_piece();
        self.finish_history(true);
        self.history.begin(
            "Criar forma paramétrica",
            &self.state.project,
            &self.state.images,
        );
        let selection = self.selection.clone();
        let selected = self.selected.clone();
        self.add_entity(Some(primitive), name);
        let id = self.selected.clone().unwrap();
        let entity = self.scene_mut().entity_mut(&id).unwrap();
        let parameters = primitives::Parameters::for_primitive(primitive);
        entity.segments = primitives::default_segments(primitive);
        entity.dimensions = primitives::default_dimensions(primitive, parameters);
        entity.primitive_parameters = Some(parameters);
        // Made inside a model's piece, it is one of the model's pieces too.
        curve::adopt_parent_source(self.scene_mut(), &id);
        let candidate = self.scene().entity(&id).unwrap().clone();
        self.modeling.selection = Components::default();
        self.modeling.creation = Some(Creation {
            candidate,
            original: None,
            selection,
            selected,
            error: None,
            allow_mapping: false,
            last_checked: None,
        });
    }
    pub(crate) fn edit_primitive_parameters(&mut self, id: &str) {
        if self.mesh_operation_active() {
            return;
        }
        let Some(entity) = self.scene().entity(id).cloned() else {
            return;
        };
        if entity.mesh.is_some() || entity.primitive.is_none() {
            self.warn("Esta peça não é uma forma paramétrica. Edite seus componentes.");
            return;
        }
        // Floating pixels cannot land with the card open.
        self.land_paint_piece();
        self.finish_history(true);
        self.history.begin(
            "Ajustar forma paramétrica",
            &self.state.project,
            &self.state.images,
        );
        self.modeling.creation = Some(Creation {
            candidate: entity.clone(),
            original: Some(entity),
            selection: self.selection.clone(),
            selected: self.selected.clone(),
            error: None,
            allow_mapping: false,
            last_checked: None,
        });
    }
    pub(crate) fn mesh_creation_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut creation) = self.modeling.creation.take() else {
            return;
        };
        let mut confirm = false;
        let mut cancel = false;
        let mut frame = false;
        let remapping = creation.original.as_ref().is_some_and(|old| {
            old.material.texture.is_some()
                && (old.segments != creation.candidate.segments
                    || primitives::Parameters::for_entity(old)
                        != primitives::Parameters::for_entity(&creation.candidate))
        });
        let ready = creation.error.is_none() && (!remapping || creation.allow_mapping);
        // Floats over the Properties panel, where the other operations in preview live;
        // a click outside it applies a valid shape.
        let top = crate::theme::TOPBAR_HEIGHT + crate::theme::PANEL_HEADER_HEIGHT + 8.;
        // As wide as the cards of that panel, 8 points from each side of it.
        let panel = egui::containers::panel::PanelState::load(ctx, "properties".into())
            .map_or(290., |panel| panel.rect.width());
        let response = egui::Modal::new(egui::Id::new("primitive_creation"))
            .backdrop_color(Color32::TRANSPARENT)
            .frame(egui::Frame::new())
            .area(
                egui::Area::new(egui::Id::new("primitive_creation_area"))
                    .order(egui::Order::Foreground)
                    .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-CARD_MARGIN, top)),
            )
            .show(ctx, |ui| {
                ui.set_width((panel - 2. * CARD_MARGIN).max(CARD_MIN_WIDTH));
                let kind = creation.candidate.primitive.unwrap();
                let title = super::direct::small_title(
                    if creation.original.is_some() {
                        "Ajustar forma · "
                    } else {
                        "Nova forma · "
                    },
                    oxy_render::labels::primitive(kind),
                );
                // The area remembers the height of the last shape's card, and the scroll area
                // keeps to the height it is given: a longer card would be cut.
                let height = (ctx.content_rect().height() - top - 40.).max(120.);
                ui.set_max_height(height);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .show(ui, |ui| {
                        crate::widgets::panel_card(
                            ui,
                            crate::icons::Icon::Create,
                            title,
                            "Em prévia",
                            true,
                            |ui| {
                                primitive_values(ui, &mut creation.candidate);
                                if remapping {
                                    crate::widgets::callout(
                                        ui,
                                        true,
                                        "A nova topologia pode mudar onde a pintura aparece. \
                                         Os pixels do PNG serão preservados.",
                                    );
                                    crate::studio::check(
                                        ui,
                                        &mut creation.allow_mapping,
                                        "Aceitar mudança do mapeamento",
                                    );
                                }
                                if let Some(error) = &creation.error {
                                    ui.colored_label(crate::theme::WARNING, error);
                                }
                                crate::widgets::hint(
                                    ui,
                                    "Clicar fora da prévia também aplica uma forma válida.",
                                );
                                match crate::widgets::preview_footer(
                                    ui,
                                    ready,
                                    "Corrija os valores da forma primeiro.",
                                    26.,
                                    |ui| {
                                        frame = crate::icons::small(
                                            ui,
                                            crate::icons::Icon::Frame,
                                            "Enquadrar prévia",
                                            26.,
                                        )
                                        .clicked();
                                    },
                                ) {
                                    Some(true) => confirm = true,
                                    Some(false) => cancel = true,
                                    None => {}
                                }
                            },
                        );
                    });
            });
        let parameters = primitives::Parameters::for_entity(&creation.candidate);
        let kind = creation.candidate.primitive.unwrap();
        let key = (kind, creation.candidate.segments, parameters);
        if creation.last_checked != Some(key) {
            creation.error =
                primitives::generate(kind, creation.candidate.segments, parameters).err();
            creation.last_checked = Some(key);
        }
        let remapping = creation.original.as_ref().is_some_and(|old| {
            old.material.texture.is_some()
                && (old.segments != creation.candidate.segments
                    || primitives::Parameters::for_entity(old) != parameters)
        });
        let valid = creation.error.is_none() && (!remapping || creation.allow_mapping);
        if valid {
            let id = creation.candidate.id.clone();
            if let Some(entity) = self.scene_mut().entity_mut(&id) {
                *entity = creation.candidate.clone();
            }
        }
        self.modeling.creation = Some(creation);
        if frame {
            self.frame_selection();
        }
        if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.cancel_mesh_operation();
        } else if valid
            && (confirm
                || response.backdrop_response.clicked()
                || (!response.any_popup_open && ctx.input(|i| i.key_pressed(egui::Key::Enter))))
        {
            self.modeling.creation = None;
            ctx.memory_mut(|memory| {
                if let Some(id) = memory.focused() {
                    memory.surrender_focus(id);
                }
            });
            self.finish_history(true);
        }
    }
}
fn primitive_values(ui: &mut egui::Ui, entity: &mut Entity) {
    use crate::widgets;
    let kind = entity.primitive.unwrap();
    let mut parameters = primitives::Parameters::for_entity(entity);
    let previous = parameters;
    let column = widgets::label_column(
        ui,
        &[
            "Divisões de altura",
            "Espessura da parede",
            "Segmentos do chanfro",
        ],
    );
    let field = |ui: &mut egui::Ui, label: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
        widgets::property_row_with(ui, column, label, "", |ui| add(ui));
    };
    let number = |ui: &mut egui::Ui, label: &str, value: &mut f32| {
        field(ui, label, &mut |ui| {
            ui.add_sized(
                [ui.available_width(), crate::theme::CONTROL_HEIGHT],
                egui::DragValue::new(value)
                    .speed(0.02)
                    .range(0.001..=100_000.),
            );
        });
    };
    let count_to = |ui: &mut egui::Ui, label: &str, value: &mut u32, min: u32, max: u32| {
        field(ui, label, &mut |ui| {
            ui.add_sized(
                [ui.available_width(), crate::theme::CONTROL_HEIGHT],
                egui::DragValue::new(value).range(min..=max),
            );
        });
    };
    let count = |ui: &mut egui::Ui, label: &str, value: &mut u32, min: u32| {
        count_to(ui, label, value, min, 256);
    };
    match kind {
        Primitive::Cube | Primitive::BeveledCube => {
            let sides = entity.dimensions;
            for (i, label) in ["Largura X", "Altura Y", "Profundidade Z"]
                .iter()
                .enumerate()
            {
                number(ui, label, &mut entity.dimensions[i]);
            }
            if kind == Primitive::BeveledCube {
                // The width the card shows is the one along X; set here, it is the same on all.
                let shown = bevel_width(&sides, &parameters);
                let mut width = shown;
                let narrowest = entity
                    .dimensions
                    .iter()
                    .copied()
                    .fold(f32::INFINITY, f32::min);
                field(ui, "Chanfro", &mut |ui| {
                    ui.add_sized(
                        [ui.available_width(), crate::theme::CONTROL_HEIGHT],
                        egui::DragValue::new(&mut width)
                            .speed(0.005)
                            .range(narrowest * 0.001..=narrowest * 0.499),
                    );
                });
                if width != shown || entity.dimensions != sides {
                    set_bevel_width(entity, &mut parameters, width);
                }
                count_to(
                    ui,
                    "Segmentos do chanfro",
                    &mut parameters.bevel_segments,
                    1,
                    primitives::MAX_BEVEL_SEGMENTS,
                );
            }
        }
        Primitive::Plane => {
            number(ui, "Largura", &mut entity.dimensions[0]);
            number(ui, "Profundidade", &mut entity.dimensions[2]);
        }
        Primitive::Rectangle | Primitive::Sprite => {
            number(ui, "Largura", &mut entity.dimensions[0]);
            number(ui, "Altura", &mut entity.dimensions[1]);
        }
        _ => {
            let mut radius = entity.dimensions[0] * 0.5;
            // The tube of a torus keeps its radius in metres while the ring grows or shrinks.
            let tube = entity.dimensions[1] * 0.5;
            number(
                ui,
                if matches!(kind, Primitive::Tube | Primitive::Torus) {
                    "Raio externo"
                } else {
                    "Raio"
                },
                &mut radius,
            );
            let resized = entity.dimensions[0] != radius * 2.;
            if resized {
                entity.dimensions[0] = radius * 2.;
                if matches!(kind, Primitive::Sphere | Primitive::Icosphere) {
                    entity.dimensions = [radius * 2.; 3];
                } else if kind == Primitive::Circle {
                    entity.dimensions[1] = radius * 2.;
                } else {
                    entity.dimensions[2] = radius * 2.;
                }
            }
            if kind == Primitive::Torus {
                let mut wanted = tube;
                field(ui, "Raio do tubo", &mut |ui| {
                    ui.add_sized(
                        [ui.available_width(), crate::theme::CONTROL_HEIGHT],
                        egui::DragValue::new(&mut wanted)
                            .speed(0.01)
                            .range(radius * 0.0005..=radius * 0.4995),
                    );
                });
                if resized || wanted != tube {
                    set_torus_tube(entity, &mut parameters, wanted);
                }
            } else if !matches!(
                kind,
                Primitive::Sphere | Primitive::Circle | Primitive::Icosphere | Primitive::Disc
            ) {
                number(ui, "Altura", &mut entity.dimensions[1]);
            }
        }
    }
    if matches!(
        kind,
        Primitive::Sphere
            | Primitive::Circle
            | Primitive::Cylinder
            | Primitive::Cone
            | Primitive::Pyramid
            | Primitive::Tube
            | Primitive::Torus
            | Primitive::Disc
    ) {
        let label = match kind {
            Primitive::Sphere => "Longitudes",
            Primitive::Torus => "Segmentos",
            _ => "Lados",
        };
        count(ui, label, &mut entity.segments, 3);
    }
    if kind == Primitive::Torus {
        count(ui, "Lados do tubo", &mut parameters.tube_segments, 3);
    }
    if kind == Primitive::Icosphere {
        count_to(
            ui,
            "Subdivisões",
            &mut parameters.subdivisions,
            1,
            primitives::MAX_SUBDIVISIONS,
        );
    }
    if kind == Primitive::Sphere {
        count(ui, "Latitudes", &mut parameters.latitude, 2);
    }
    if matches!(
        kind,
        Primitive::Cylinder | Primitive::Cone | Primitive::Tube
    ) {
        count(
            ui,
            "Divisões de altura",
            &mut parameters.height_divisions,
            1,
        );
    }
    if kind == Primitive::Plane {
        let [x, z] = &mut parameters.plane_divisions;
        count(ui, "Divisões X", x, 1);
        count(ui, "Divisões Z", z, 1);
    }
    if kind == Primitive::Tube {
        let radius = entity.dimensions[0] * 0.5;
        let mut wall = parameters.wall_fraction * radius;
        field(ui, "Espessura da parede", &mut |ui| {
            ui.add_sized(
                [ui.available_width(), crate::theme::CONTROL_HEIGHT],
                egui::DragValue::new(&mut wall)
                    .speed(0.01)
                    .range(radius * 0.001..=radius * 0.999),
            );
        });
        parameters.wall_fraction = wall / radius;
    }
    if parameters != previous {
        entity.primitive_parameters = Some(parameters);
    }
}
/// Gives the tube of a torus `tube` metres of radius, within what its ring allows. The shape
/// fills its dimensions, so the height follows the tube and the tube stays round.
fn set_torus_tube(entity: &mut Entity, parameters: &mut primitives::Parameters, tube: f32) {
    let outer = entity.dimensions[0] * 0.5;
    let tube = tube.clamp(outer * 0.0005, outer * 0.4995);
    entity.dimensions[1] = tube * 2.;
    parameters.wall_fraction = tube * 2. / outer;
}
/// The bevel of a beveled cube in metres, read along X.
fn bevel_width(dimensions: &[f32; 3], parameters: &primitives::Parameters) -> f32 {
    parameters.bevel[0] * dimensions[0]
}
/// Gives a beveled cube a bevel `width` metres wide on every side, under half its narrowest
/// side: the shape keeps the bevel as a part of each side.
fn set_bevel_width(entity: &mut Entity, parameters: &mut primitives::Parameters, width: f32) {
    for (part, side) in parameters.bevel.iter_mut().zip(entity.dimensions) {
        *part = (width / side).clamp(0.001, 0.499);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(primitive: Primitive) -> (Entity, primitives::Parameters) {
        let parameters = primitives::Parameters::for_primitive(primitive);
        let mut entity = Entity::new("Forma", Some(primitive));
        entity.segments = primitives::default_segments(primitive);
        entity.dimensions = primitives::default_dimensions(primitive, parameters);
        entity.primitive_parameters = Some(parameters);
        (entity, parameters)
    }

    #[test]
    fn a_new_torus_is_round_and_stays_round_when_its_radii_change() {
        let (mut torus, mut parameters) = shape(Primitive::Torus);
        // One metre across, its tube a quarter of the outer radius.
        assert_eq!(torus.dimensions, [1., 0.25, 1.]);
        assert_eq!(parameters.wall_fraction, 0.5);
        let round = |entity: &Entity, parameters: &primitives::Parameters| {
            // The tube is as wide across the ring as the piece is tall.
            let across = parameters.wall_fraction * entity.dimensions[0] * 0.5;
            (across - entity.dimensions[1]).abs() < 1e-6
        };
        assert!(round(&torus, &parameters));
        set_torus_tube(&mut torus, &mut parameters, 0.2);
        assert!((torus.dimensions[1] - 0.4).abs() < 1e-6);
        assert!(round(&torus, &parameters));
        // A wider ring keeps the tube's radius in metres.
        torus.dimensions[0] = 4.;
        torus.dimensions[2] = 4.;
        set_torus_tube(&mut torus, &mut parameters, 0.2);
        assert!((torus.dimensions[1] - 0.4).abs() < 1e-6);
        assert!((parameters.wall_fraction - 0.2).abs() < 1e-6);
        assert!(round(&torus, &parameters));
        // A tube wider than the ring allows stops short of closing the hole.
        set_torus_tube(&mut torus, &mut parameters, 50.);
        assert!(parameters.validate().is_ok());
        assert!(torus.dimensions[1] < torus.dimensions[0] * 0.5);
        torus.primitive_parameters = Some(parameters);
        assert!(primitives::for_entity(&torus).is_ok());
    }

    #[test]
    fn the_bevel_keeps_one_width_on_a_box_of_different_sides() {
        let (mut cube, mut parameters) = shape(Primitive::BeveledCube);
        assert!((bevel_width(&cube.dimensions, &parameters) - 0.1).abs() < 1e-6);
        cube.dimensions = [2., 1., 0.5];
        set_bevel_width(&mut cube, &mut parameters, 0.1);
        for (part, side) in parameters.bevel.iter().zip(cube.dimensions) {
            assert!((part * side - 0.1).abs() < 1e-6);
        }
        assert!((bevel_width(&cube.dimensions, &parameters) - 0.1).abs() < 1e-6);
        // Wider than half a side would let two bevels cross: each side stops just short.
        set_bevel_width(&mut cube, &mut parameters, 0.4);
        assert_eq!(parameters.bevel[2], 0.499);
        assert!(parameters.validate().is_ok());
        cube.primitive_parameters = Some(parameters);
        let mut converted = cube.clone();
        primitives::convert(&mut converted).unwrap();
        let (min, max) = converted.mesh.unwrap().prepared().bounds.unwrap();
        assert!(
            (max - min - Vec3::from(cube.dimensions))
                .abs()
                .max_element()
                < 1e-5
        );
    }

    #[test]
    fn every_3d_shape_of_the_menu_has_a_name_and_starts_valid() {
        for primitive in [
            Primitive::Torus,
            Primitive::Disc,
            Primitive::Icosphere,
            Primitive::BeveledCube,
        ] {
            let (entity, _) = shape(primitive);
            assert!(primitives::for_entity(&entity).is_ok(), "{primitive:?}");
            assert!(!oxy_render::labels::primitive(primitive).is_empty());
        }
        assert_eq!(oxy_render::labels::primitive(Primitive::Torus), "Toro");
        assert_eq!(
            oxy_render::labels::primitive(Primitive::BeveledCube),
            "Cubo chanfrado"
        );
    }
}
