//! Velocidade…: the whole animation, or only the selected keys, played faster or slower, as
//! one step of the undo once Aplicar is pressed.
use super::keys_menu::KeyOp;
use crate::{app::Editor, icons, theme, widgets};
use egui::RichText;
use oxy_core::animation::{
    keys::{MAX_DURATION, MIN_DURATION},
    snap,
};

/// The slider's range, in percent; the typed field goes further.
pub(crate) const SLIDER: std::ops::RangeInclusive<f32> = 10.0..=400.0;
pub(crate) const TYPED: std::ops::RangeInclusive<f32> = 10.0..=1000.0;
/// The QA names of the two controls of the percentage.
pub(crate) const SLIDER_LABEL: &str = "Velocidade em porcentagem";
pub(crate) const FIELD_LABEL: &str = "Porcentagem da velocidade";

/// The dialog while it is open.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SpeedDialog {
    pub percent: f32,
    pub selection_only: bool,
    /// Whether there is a selection to change alone.
    pub can_select: bool,
}

impl SpeedDialog {
    pub(crate) fn new(can_select: bool) -> Self {
        Self {
            percent: 100.,
            selection_only: false,
            can_select,
        }
    }
    /// What Aplicar asks.
    pub(crate) fn op(&self) -> KeyOp {
        KeyOp::Speed {
            percent: self.percent.clamp(*TYPED.start(), *TYPED.end()),
            selection_only: self.selection_only && self.can_select,
        }
    }
}

/// How long a clip of `duration` lasts at `percent` of its speed, on the frame grid, as
/// `change_speed` makes it.
pub(crate) fn new_duration(duration: f32, percent: f32) -> f32 {
    snap(duration / (percent / 100.))
}

/// The line that tells what Aplicar will do: the clip's duration, or the selection's length,
/// before and after.
pub(crate) fn summary(
    duration: f32,
    span: Option<(f32, f32)>,
    percent: f32,
    selection: bool,
) -> String {
    match span.filter(|_| selection) {
        Some((first, last)) => {
            let length = last - first;
            format!(
                "Trecho: {length:.2} s → {:.2} s",
                snap(length / (percent / 100.))
            )
        }
        None => format!(
            "Duração: {duration:.2} s → {:.2} s",
            new_duration(duration, percent)
        ),
    }
}

/// Why Aplicar would be refused for the whole clip, before trying.
pub(crate) fn refusal(duration: f32, percent: f32, selection: bool) -> Option<&'static str> {
    if selection {
        return None;
    }
    let after = new_duration(duration, percent);
    if after > MAX_DURATION {
        Some("A animação passaria de 3600 s.")
    } else if after < MIN_DURATION - 1e-5 {
        Some("A animação ficaria com menos de 0,1 s.")
    } else {
        None
    }
}

impl Editor {
    /// The Velocidade dialog, when open. Aplicar queues the change for the end of the frame.
    pub(crate) fn animation_speed_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.studio.animation.speed.take() else {
            return;
        };
        let Some(clip) = self.chosen_animation() else {
            return;
        };
        let duration = clip.duration;
        let span = self.studio.animation.selection.span(clip);
        let mut close = false;
        let mut apply = false;
        let response = egui::Modal::new("animation_speed".into()).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 48.).clamp(160., 340.));
            close = widgets::dialog_header(ui, "Velocidade");
            ui.add_space(4.);
            ui.horizontal(|ui| {
                ui.spacing_mut().slider_width = (ui.available_width() - 90.).max(80.);
                let slider = ui.add(
                    egui::Slider::new(&mut dialog.percent, SLIDER)
                        .show_value(false)
                        .clamping(egui::SliderClamping::Edits),
                );
                icons::register_qa(ui, SLIDER_LABEL, slider.rect);
                let field = ui.add(
                    egui::DragValue::new(&mut dialog.percent)
                        .range(TYPED)
                        .speed(1.)
                        .max_decimals(0)
                        .suffix("%"),
                );
                icons::register_qa(ui, FIELD_LABEL, field.rect);
            });
            ui.label(
                RichText::new(summary(
                    duration,
                    span,
                    dialog.percent,
                    dialog.selection_only && dialog.can_select,
                ))
                .size(12.5)
                .color(theme::TEXT),
            );
            ui.add_enabled_ui(dialog.can_select, |ui| {
                crate::studio::check(ui, &mut dialog.selection_only, "Só os quadros selecionados")
                    .on_disabled_hover_text("Selecione dois quadros ou mais primeiro.");
            });
            let refused = refusal(
                duration,
                dialog.percent,
                dialog.selection_only && dialog.can_select,
            );
            if let Some(why) = refused {
                widgets::hint(ui, why);
            }
            widgets::dialog_footer(ui, |ui| {
                apply = widgets::primary_button(ui, "Aplicar", refused.is_none()).clicked();
                close |= widgets::secondary_button(ui, "Cancelar").clicked();
            });
        });
        if apply {
            self.studio.animation.queued.push(dialog.op());
        } else if !close && !response.should_close() {
            self.studio.animation.speed = Some(dialog);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twice_as_fast_halves_the_clip_on_the_frame_grid() {
        assert!((new_duration(1., 200.) - 0.5).abs() < 1e-6);
        assert!((new_duration(1., 50.) - 2.).abs() < 1e-6);
        // 1 s at 300% is 20 frames.
        assert!((new_duration(1., 300.) - 20. / 60.).abs() < 1e-6);
        assert_eq!(summary(1., None, 200., false), "Duração: 1.00 s → 0.50 s");
        assert_eq!(
            summary(1., Some((0.25, 0.75)), 200., true),
            "Trecho: 0.50 s → 0.25 s"
        );
        // Without a selection the line speaks of the whole clip, whatever the box says.
        assert_eq!(
            summary(1., Some((0.25, 0.75)), 200., false),
            "Duração: 1.00 s → 0.50 s"
        );
    }

    #[test]
    fn aplicar_asks_for_the_speed_the_dialog_shows_within_its_range() {
        let mut dialog = SpeedDialog::new(false);
        assert_eq!(dialog.percent, 100.);
        dialog.percent = 200.;
        dialog.selection_only = true;
        // No selection to change alone: the whole clip.
        assert_eq!(
            dialog.op(),
            KeyOp::Speed {
                percent: 200.,
                selection_only: false
            }
        );
        let mut dialog = SpeedDialog::new(true);
        dialog.selection_only = true;
        dialog.percent = 5000.;
        assert_eq!(
            dialog.op(),
            KeyOp::Speed {
                percent: 1000.,
                selection_only: true
            }
        );
        assert!(SLIDER.contains(&400.) && !SLIDER.contains(&1000.));
        assert!(TYPED.contains(&1000.));
    }

    #[test]
    fn the_dialog_tells_a_duration_out_of_bounds_before_aplicar() {
        assert_eq!(refusal(1., 200., false), None);
        assert_eq!(
            refusal(0.15, 1000., false),
            Some("A animação ficaria com menos de 0,1 s.")
        );
        assert_eq!(
            refusal(3000., 10., false),
            Some("A animação passaria de 3600 s.")
        );
        assert_eq!(
            refusal(0.15, 1000., true),
            None,
            "the selection keeps the clip"
        );
    }
}
