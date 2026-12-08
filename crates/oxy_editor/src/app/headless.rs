//! The whole editor without a window nor a GPU, for tests of what a frame of it does with the
//! keys and the mouse: `Editor::update` runs as in the window, over wgpu's noop backend, which
//! takes every call and draws nothing. No suite opens a window here, and no driver is used.
use super::*;
use eframe::egui_wgpu::{RenderState, RendererOptions, WgpuConfiguration, WgpuSetup};
use egui::{Event, Key, Modifiers};
use std::{collections::HashMap, sync::Arc};

/// The size of the window the tests start with, in points: the one the editor opens with.
pub(crate) const WINDOW: Vec2 = Vec2::new(1440., 900.);

pub(crate) struct Headless {
    pub(crate) editor: Editor,
    pub(crate) ctx: egui::Context,
    time: f64,
    /// The size of the window, in points: [`WINDOW`] unless a test changes it.
    pub(crate) window: Vec2,
    pub(crate) focused: bool,
    /// The person asks the window to close in the next frames.
    pub(crate) close: bool,
    pub(crate) modifiers: Modifiers,
    /// The last frame's texts, in the order they were drawn.
    pub(crate) texts: Vec<String>,
    pub(crate) shapes: Vec<egui::epaint::ClippedShape>,
    /// How long after the last frame the editor asked for the next one.
    pub(crate) repaint: std::time::Duration,
    /// The pointer the last frame asked the window for.
    pub(crate) cursor: egui::CursorIcon,
    /// The last text the editor put in the clipboard of the system.
    pub(crate) clipboard: Option<String>,
    controls: Vec<(String, Rect)>,
    /// The pixels last sent to the screen for each texture of the interface.
    uploads: HashMap<egui::TextureId, Arc<egui::ColorImage>>,
}

/// A device that does nothing.
fn render_state() -> RenderState {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::NOOP,
        backend_options: wgpu::BackendOptions {
            noop: wgpu::NoopBackendOptions { enable: true },
            ..Default::default()
        },
        ..Default::default()
    });
    let mut config = WgpuConfiguration::default();
    if let WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup {
        setup.instance_descriptor.backends = wgpu::Backends::NOOP;
    }
    let state = RenderState::create(&config, &instance, None, RendererOptions::default());
    ready(state).expect("the noop device")
}

/// The answer of a future with nothing to wait for, as the noop backend's are.
fn ready<T>(future: impl Future<Output = T>) -> T {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match std::pin::pin!(future).poll(&mut context) {
        std::task::Poll::Ready(value) => value,
        std::task::Poll::Pending => panic!("the noop backend waits for nothing"),
    }
}

impl Headless {
    /// The editor with `project` open, with `images` as the pixels of its textures. Saved when
    /// `path` is its file.
    pub(crate) fn new(project: Project, images: TextureCache, path: Option<PathBuf>) -> Self {
        let ctx = egui::Context::default();
        let mut cc = eframe::CreationContext::_new_kittest(ctx.clone());
        cc.wgpu_render_state = Some(render_state());
        // The first question turns the registry of the controls on.
        let _ = crate::icons::qa_controls(&ctx);
        let mut editor = Editor::new(&cc);
        editor.home.visible = false;
        editor.state = Snapshot { project, images };
        editor.path = path;
        editor.reset_context();
        Self {
            editor,
            ctx,
            time: 0.,
            window: WINDOW,
            focused: true,
            close: false,
            modifiers: Modifiers::NONE,
            texts: Vec::new(),
            shapes: Vec::new(),
            repaint: Default::default(),
            controls: Vec::new(),
            uploads: HashMap::new(),
            cursor: egui::CursorIcon::Default,
            clipboard: None,
        }
    }
    /// One frame with these events.
    pub(crate) fn frame(&mut self, events: Vec<Event>) {
        self.frame_after(1. / 60., events);
    }
    /// One frame with these events, `seconds` after the last.
    pub(crate) fn frame_after(&mut self, seconds: f64, events: Vec<Event>) {
        self.time += seconds;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.window)),
            time: Some(self.time),
            focused: self.focused,
            modifiers: self.modifiers,
            events,
            ..Default::default()
        };
        if self.close {
            let window = input.viewports.entry(input.viewport_id).or_default();
            window.events.push(egui::ViewportEvent::Close);
        }
        let editor = &mut self.editor;
        eframe::App::raw_input_hook(editor, &self.ctx, &mut input);
        let mut frame = eframe::Frame::_new_kittest();
        let controls = &mut self.controls;
        let output = self.ctx.clone().run(input, |ctx| {
            eframe::App::update(editor, ctx, &mut frame);
            *controls = crate::icons::qa_controls(ctx);
        });
        fn read(shape: &egui::Shape, texts: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => texts.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| read(shape, texts)),
                _ => {}
            }
        }
        self.texts.clear();
        for shape in &output.shapes {
            read(&shape.shape, &mut self.texts);
        }
        for (id, delta) in output.textures_delta.set {
            let egui::ImageData::Color(pixels) = delta.image;
            if delta.pos.is_none() {
                self.uploads.insert(id, pixels);
            }
        }
        self.shapes = output.shapes;
        self.cursor = output.platform_output.cursor_icon;
        for command in output.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                self.clipboard = Some(text);
            }
        }
        let window = output.viewport_output.get(&egui::ViewportId::ROOT);
        self.repaint = window.map_or(std::time::Duration::MAX, |window| window.repaint_delay);
    }
    /// A key pressed and released, each in its frame, with these modifiers.
    pub(crate) fn key(&mut self, key: Key, modifiers: Modifiers) {
        let before = std::mem::replace(&mut self.modifiers, modifiers);
        for pressed in [true, false] {
            self.frame(vec![self.key_event(key, pressed)]);
        }
        self.modifiers = before;
    }
    /// The event of a key, with the modifiers held now.
    pub(crate) fn key_event(&self, key: Key, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: self.modifiers,
        }
    }
    /// The event of the primary button at `pos`, with the modifiers held now.
    pub(crate) fn button(&self, pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: self.modifiers,
        }
    }
    /// Whether a control has the focus of the keyboard.
    pub(crate) fn keyboard_on_control(&self) -> bool {
        self.ctx.memory(|m| m.focused().is_some())
    }
    /// Whether what the person does now holds the requests of the agents.
    pub(crate) fn person_editing(&self) -> bool {
        self.editor.person_editing(&self.ctx)
    }
    /// The answer to a request of an agent, as the channel gives it.
    pub(crate) fn agent(
        &mut self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.editor.agent_answer(&self.ctx, method, &params)
    }
    /// Where the last frame drew the control with this name.
    pub(crate) fn control(&self, name: &str) -> Option<Rect> {
        let mut drawn = self.controls.iter().rev();
        drawn
            .find(|(label, _)| label == name)
            .map(|(_, rect)| *rect)
    }
    pub(crate) fn shows(&self, text: &str) -> bool {
        self.texts.iter().any(|drawn| drawn == text)
    }
    /// Shows another scene, as the Hierarchy does.
    pub(crate) fn show_scene(&mut self, id: Id) {
        self.editor.set_scene(id);
    }
    /// Ends the test of the game.
    pub(crate) fn stop_test(&mut self) {
        self.editor.stop();
    }
    /// Início, with the question about what was not saved when there is something.
    pub(crate) fn go_home(&mut self) {
        self.editor.transition(Transition::Home);
    }
    /// Projeto → Exportar jogo…
    pub(crate) fn open_export(&mut self) {
        self.editor.open_export();
    }
    /// Whether the editor let the window close without asking.
    pub(crate) fn closes(&self) -> bool {
        self.editor.allow_close
    }
    /// Religar: the asset `id` takes the file `path` of the project, as the Library does.
    pub(crate) fn relink(&mut self, id: &str, path: &str) {
        self.editor.relink(&library::Key::Asset(id.into()), path);
    }
    /// Aplicar, in the Library: the selected object takes the texture `id`.
    pub(crate) fn apply_texture(&mut self, id: &str) {
        let asset = self.editor.state.project.asset(id).unwrap().clone();
        self.editor.apply_texture_asset(&asset);
    }
    /// Colocar na cena, in the Library: the click opens the step and its release closes it.
    pub(crate) fn place_model(&mut self, id: &str) {
        let editor = &mut self.editor;
        let state = &editor.state;
        let history = &mut editor.history;
        history.begin("Editar projeto", &state.project, &state.images);
        editor.place_model(id);
        self.frame(Vec::new());
    }
    /// The card of the parameters of a shape is open.
    pub(crate) fn shape_card(&self) -> bool {
        self.editor.modeling.creation.is_some()
    }
    /// The name of the step Ctrl+Z undoes.
    pub(crate) fn undo_label(&self) -> Option<&str> {
        self.editor.history.undo_label()
    }
    /// Whether the Hierarchy is asking for a name.
    pub(crate) fn renames(&self) -> bool {
        self.editor.hierarchy_ui.rename.is_some()
    }
    /// The pixels the screen has of a texture of the interface.
    pub(crate) fn uploaded(&self, id: egui::TextureId) -> Option<&egui::ColorImage> {
        self.uploads.get(&id).map(|pixels| &**pixels)
    }
    /// The notices in Avisos, read or not.
    pub(crate) fn notices(&self) -> impl Iterator<Item = &str> {
        self.editor.notices.texts()
    }
    /// Whether the editor has something to save.
    pub(crate) fn unsaved(&self) -> bool {
        self.editor.dirty()
    }
    /// The question of what was not saved is on the screen.
    pub(crate) fn asks_to_save(&self) -> bool {
        self.editor.pending.is_some()
    }
    /// How many steps Ctrl+Z has, and whether one is open.
    pub(crate) fn steps(&self) -> (usize, bool) {
        (
            self.editor.history.undo_len(),
            self.editor.history.is_pending(),
        )
    }
}

#[test]
fn the_editor_runs_its_frames_without_a_window() {
    let mut editor = Headless::new(Project::new("Sem janela"), TextureCache::default(), None);
    for _ in 0..3 {
        editor.frame(Vec::new());
    }
    assert!(editor.shows("Estúdio"), "{:?}", editor.texts);
    assert_eq!(editor.steps(), (0, false));
    assert!(
        editor.editor.console.messages.len() < 3,
        "{:?}",
        editor.editor.console.messages
    );
}
