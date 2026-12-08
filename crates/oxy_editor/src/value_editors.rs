//! The fields that edit a typed value, choose an object and choose collision groups, shared by
//! the cards of the Properties.
use oxy_core::document::{Id, Project, Value};

pub fn value_editor(
    ui: &mut egui::Ui,
    value: &mut Value,
    objects: &[(Id, String)],
    surfaces: &[oxy_core::surface::SurfaceMaterial],
    salt: impl std::hash::Hash,
) {
    match value {
        Value::Number(v) => {
            ui.add(egui::DragValue::new(v).speed(0.1));
        }
        Value::Text(v) => {
            ui.add(egui::TextEdit::singleline(v).desired_width(ui.available_width()));
        }
        Value::Bool(v) => {
            crate::studio::check(ui, v, "Verdadeiro");
        }
        Value::Object(v) => {
            object_picker(ui, v, objects, salt);
        }
        Value::Vector2(v) => {
            ui.horizontal(|ui| {
                for (axis, value) in ["X", "Y"].iter().zip(v) {
                    ui.add(
                        egui::DragValue::new(value)
                            .speed(0.05)
                            .prefix(format!("{axis} ")),
                    );
                }
            });
        }
        Value::Vector3(v) => {
            ui.horizontal_wrapped(|ui| {
                for (axis, value) in ["X", "Y", "Z"].iter().zip(v) {
                    ui.add(
                        egui::DragValue::new(value)
                            .speed(0.05)
                            .prefix(format!("{axis} ")),
                    );
                }
            });
        }
        Value::Surface(value) => {
            egui::ComboBox::from_id_salt(salt)
                .selected_text(
                    value
                        .as_ref()
                        .and_then(|id| surfaces.iter().find(|s| &s.id == id))
                        .map_or("Sem superfície", |s| s.name.as_str()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(value, None, "Sem superfície");
                    for surface in surfaces {
                        ui.selectable_value(value, Some(surface.id.clone()), &surface.name);
                    }
                });
        }
    }
}

pub fn object_picker(
    ui: &mut egui::Ui,
    value: &mut Option<Id>,
    objects: &[(Id, String)],
    salt: impl std::hash::Hash,
) {
    let label = value
        .as_ref()
        .and_then(|id| {
            objects
                .iter()
                .find(|(key, _)| key == id)
                .map(|(_, s)| s.as_str())
        })
        .unwrap_or("Próprio / nenhum");
    egui::ComboBox::from_id_salt(salt)
        .selected_text(label)
        .width(ui.available_width().clamp(80., 220.))
        .truncate()
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, "Próprio / nenhum");
            for (id, name) in objects {
                ui.selectable_value(value, Some(id.clone()), name);
            }
        });
}

/// The persisted mask is unchanged; friendly names are project metadata only.
pub fn collision_filter_picker(ui: &mut egui::Ui, bits: &mut u32, project: &Project, label: &str) {
    ui.menu_button(label, |ui| {
        ui.horizontal(|ui| {
            if ui.button("Todos").clicked() {
                *bits = u32::MAX;
            }
            if ui.button("Nenhum").clicked() {
                *bits = 0;
            }
        });
        egui::ScrollArea::vertical()
            .max_height(250.)
            .show(ui, |ui| {
                for bit in 0..32_u8 {
                    let flag = 1_u32 << bit;
                    let mut selected = (*bits & flag) != 0;
                    if ui
                        .checkbox(&mut selected, project.collision_group_label(bit))
                        .changed()
                    {
                        if selected {
                            *bits |= flag;
                        } else {
                            *bits &= !flag;
                        }
                    }
                }
            });
    })
    .response
    .on_hover_text(
        "Escolha grupos físicos. Os nomes não alteram as regras e não são camadas de desenho.",
    );
}
