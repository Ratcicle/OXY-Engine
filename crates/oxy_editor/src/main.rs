#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod labels;
#[cfg(test)]
mod native_qa;
mod studio;
mod value_editors;
mod widgets;
pub(crate) use oxy_render::theme;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_icon(oxy_render::branding::oxy_icon())
            .with_title(concat!("OXY Engine ", env!("OXY_APP_VERSION")))
            // The size the window takes when restored: it opens maximized.
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([920.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "OXY Engine",
        options,
        Box::new(|cc| {
            maximize(&cc.egui_ctx);
            Ok(Box::new(app::Editor::new(cc)))
        }),
    )
}

/// Maximizes the window in its first frame. Not `with_maximized`: on Windows, eframe then gives
/// the size above to the window already maximized, which stays that small in the screen's corner
/// and still counts as maximized.
fn maximize(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_first_frame_maximizes_the_window() {
        let ctx = egui::Context::default();
        super::maximize(&ctx);
        let asked = |ctx: &egui::Context| {
            let output = ctx.run(Default::default(), |_| {});
            output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::Maximized(true))
        };
        assert!(asked(&ctx));
        // Once: the person may restore it.
        assert!(!asked(&ctx));
    }
}
mod icons;
