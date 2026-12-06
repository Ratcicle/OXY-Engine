//! Local channel that lets the OXY MCP server (oxy-mcp) talk to this editor while it is open.
//!
//! When "Permitir agentes de IA" is on, the editor listens on 127.0.0.1 at a random port and
//! writes `editor-<pid>.json` (port, token, project) to the agents folder under
//! `%LOCALAPPDATA%\OXY Engine`. A client sends one JSON line `{"token": "..."}`, then
//! requests `{"id": 1, "method": "...", "params": {...}}`, one per line, and receives
//! `{"id": 1, "result": ...}` or `{"id": 1, "error": "..."}`. Requests run on the UI thread
//! in the next frame, and edits wait while a person is dragging or typing. Besides edits and
//! reads, an agent can import PNGs and WAVs (`import`), read, check and write the project's
//! scripts (`scripts`, on the disk at once, a test running or not), read the console
//! (`console`), play a test of the game (`play`), read what one object's scripts keep and cost
//! in the running test (`test_object`), save when the person allowed it (`save`) and
//! export the game (`export`, answered when the export, on its own thread, is over), and
//! `status` says whether the game is being tested, and by whom.
use super::*;
use oxy_core::{command, query};
use serde_json::{Value as Json, json};
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

/// The script errors a running test told, as oxy_simulate reports them (with the stack and the
/// untranslated text of the first one), capped as its lists are: `script_errors` and
/// `script_errors_truncated` (how many were left out), each only when there is something. They
/// are the runtime's current ones: a reload that renews a script forgets its errors, as the end
/// of a simulation run does. An object gone from the scene, which its errors leave with, is never
/// named by its ID.
pub(crate) fn test_script_errors(runtime: &Runtime) -> serde_json::Map<String, Json> {
    use oxy_core::headless::{MAX_ENTRIES, Named, ScriptErrorReport};
    let errors = runtime.script_error_counts();
    let left_out = errors.len().saturating_sub(MAX_ENTRIES);
    let name = |id: &str| {
        runtime
            .scene()
            .entity(id)
            .or_else(|| runtime.project().scenes.iter().find_map(|s| s.entity(id)))
            .map_or_else(|| "objeto removido".to_owned(), |e| e.name.clone())
    };
    let reports: Vec<ScriptErrorReport> = errors
        .into_iter()
        .take(MAX_ENTRIES)
        .map(|error| {
            ScriptErrorReport::new(error, |id| Named {
                id: id.into(),
                name: name(id),
            })
        })
        .collect();
    let mut fields = serde_json::Map::new();
    if !reports.is_empty() {
        fields.insert("script_errors".into(), json!(reports));
    }
    if left_out > 0 {
        fields.insert("script_errors_truncated".into(), json!(left_out));
    }
    fields
}

/// Adds to the play state `play` the script errors of `runtime` (see [`test_script_errors`]):
/// the running test's, or those of the test an agent's stop just ended.
pub(crate) fn add_script_errors(play: &mut Json, runtime: &Runtime) {
    if let Some(play) = play.as_object_mut() {
        play.extend(test_script_errors(runtime));
    }
}

/// The `test_object` read (oxy_play inspect): one object of the running test `runtime`, by its
/// ID or name in the test's scene (copies the game made included), with what its scripts keep
/// and cost now (see [`oxy_core::headless::object_state`]); with no object, what every script
/// file of the test cost (see [`oxy_core::headless::test_cost`]). Worked out only when asked,
/// never in the status the other tools read to find editors. Any test, the person's too.
pub(crate) fn test_object(runtime: Option<&Runtime>, params: &Json) -> Result<Json, String> {
    let runtime = runtime.ok_or(super::agent::NO_TEST)?;
    let answer = match &params["entity"] {
        Json::Null => serde_json::to_value(oxy_core::headless::test_cost(runtime)),
        Json::String(entity) => {
            serde_json::to_value(oxy_core::headless::object_state(runtime, entity)?)
        }
        _ => return Err("entity precisa ser um texto (ID ou nome)".into()),
    };
    answer.map_err(|e| e.to_string())
}

/// How long a connection waits for the editor to answer one request.
const REPLY_TIMEOUT: Duration = Duration::from_secs(60);
/// An export copies the game and runs it before it answers.
const EXPORT_TIMEOUT: Duration = Duration::from_secs(300);

pub(crate) struct Incoming {
    method: String,
    params: Json,
    reply: mpsc::Sender<Result<Json, String>>,
}

pub(crate) struct AgentChannel {
    requests: mpsc::Receiver<Incoming>,
    queue: VecDeque<Incoming>,
    connections: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    port: u16,
    token: String,
    discovery: Option<PathBuf>,
    advertised: Option<Json>,
}

/// Folder where open editors announce their channel. Tests point it elsewhere.
pub(crate) fn discovery_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("OXY_AGENT_DIR") {
        return Some(PathBuf::from(dir));
    }
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("OXY Engine").join("agents"))
}

impl AgentChannel {
    pub(crate) fn start(ctx: &egui::Context) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let token = new_id();
        let (sender, requests) = mpsc::channel();
        let connections = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        {
            let (ctx, token, connections, stop) = (
                ctx.clone(),
                token.clone(),
                connections.clone(),
                stop.clone(),
            );
            std::thread::Builder::new()
                .name("oxy-agent-listener".into())
                .spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        match listener.accept() {
                            Ok((stream, _)) => {
                                let (ctx, token, connections, sender, stop) = (
                                    ctx.clone(),
                                    token.clone(),
                                    connections.clone(),
                                    sender.clone(),
                                    stop.clone(),
                                );
                                let _ = std::thread::Builder::new()
                                    .name("oxy-agent-connection".into())
                                    .spawn(move || {
                                        serve(stream, &token, &ctx, &connections, &sender, &stop)
                                    });
                            }
                            Err(_) => std::thread::sleep(Duration::from_millis(100)),
                        }
                    }
                })?;
        }
        Ok(Self {
            requests,
            queue: VecDeque::new(),
            connections,
            stop,
            port,
            token,
            discovery: None,
            advertised: None,
        })
    }
    pub(crate) fn connected(&self) -> bool {
        self.connections.load(Ordering::Relaxed) > 0
    }
    /// Writes or refreshes the discovery file when the open project changes.
    fn advertise(&mut self, project: Option<(&str, Option<&Path>)>) {
        let info = json!({
            "pid": std::process::id(),
            "port": self.port,
            "token": self.token,
            "version": env!("OXY_APP_VERSION"),
            "project_name": project.map(|(name, _)| name),
            "project_path": project.and_then(|(_, path)| path).map(|p| p.display().to_string()),
        });
        if self.advertised.as_ref() == Some(&info) {
            return;
        }
        let Some(dir) = discovery_dir() else {
            return;
        };
        let path = dir.join(format!("editor-{}.json", std::process::id()));
        let written = serde_json::to_vec_pretty(&info)
            .map_err(|e| e.to_string())
            .and_then(|bytes| persistence::safe_write(&path, &bytes).map_err(|e| e.to_string()));
        if written.is_ok() {
            self.discovery = Some(path);
            self.advertised = Some(info);
        }
    }
}
impl Drop for AgentChannel {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(path) = &self.discovery {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// One client connection: token handshake, then request/response lines.
fn serve(
    stream: TcpStream,
    token: &str,
    ctx: &egui::Context,
    connections: &AtomicUsize,
    sender: &mpsc::Sender<Incoming>,
    stop: &AtomicBool,
) {
    let _ = stream.set_nonblocking(false);
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut lines = BufReader::new(stream).lines();
    let authorized = lines
        .next()
        .and_then(Result::ok)
        .and_then(|line| serde_json::from_str::<Json>(&line).ok())
        .is_some_and(|hello| hello["token"].as_str() == Some(token));
    if !authorized {
        let _ = writeln!(writer, "{}", json!({"error": "Token inválido."}));
        return;
    }
    let _ = writeln!(
        writer,
        "{}",
        json!({"ok": true, "editor": env!("OXY_APP_VERSION")})
    );
    connections.fetch_add(1, Ordering::Relaxed);
    ctx.request_repaint();
    for line in lines {
        let Ok(line) = line else {
            break;
        };
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        let request: Json = match serde_json::from_str(&line) {
            Ok(request) => request,
            Err(error) => {
                let _ = writeln!(
                    writer,
                    "{}",
                    json!({"error": format!("JSON inválido: {error}")})
                );
                continue;
            }
        };
        let id = request["id"].clone();
        let (reply, answer) = mpsc::channel();
        let incoming = Incoming {
            method: request["method"].as_str().unwrap_or_default().to_owned(),
            params: request.get("params").cloned().unwrap_or(Json::Null),
            reply,
        };
        let timeout = if incoming.method == "export" {
            EXPORT_TIMEOUT
        } else {
            REPLY_TIMEOUT
        };
        if sender.send(incoming).is_err() {
            break;
        }
        ctx.request_repaint();
        let response = match answer.recv_timeout(timeout) {
            Ok(Ok(result)) => json!({"id": id, "result": result}),
            Ok(Err(error)) => json!({"id": id, "error": error}),
            Err(_) => json!({"id": id, "error": "O editor não respondeu a tempo."}),
        };
        if writeln!(writer, "{response}").is_err() {
            break;
        }
    }
    connections.fetch_sub(1, Ordering::Relaxed);
    ctx.request_repaint();
}

/// Requests that change the project or the editor's state, or take the project as it is
/// (`save`, `export`), and therefore wait for a person's gesture to end. Of the scripts, only
/// renaming and deleting do, which are the project's commands; the others touch files alone.
fn edits(method: &str, params: &Json) -> bool {
    match method {
        "scripts" => matches!(params["action"].as_str(), Some("rename" | "delete")),
        "apply" | "import" | "undo" | "redo" | "select" | "frame" | "play" | "save" | "export" => {
            true
        }
        _ => false,
    }
}

impl Editor {
    /// Starts or stops the channel with the preference, advertises the open project and
    /// answers queued requests. Called once per frame.
    pub(crate) fn agent_frame(&mut self, ctx: &egui::Context) {
        // Before anything else this frame, so the lines of the last frame's test are kept.
        self.sync_console_feed();
        // Answered even after agents are turned off, for the Console line.
        self.poll_agent_export(ctx);
        if self.preferences.allow_agents != self.agents.is_some() {
            self.agents = if self.preferences.allow_agents {
                match AgentChannel::start(ctx) {
                    Ok(channel) => Some(channel),
                    Err(error) => {
                        self.warn(format!(
                            "Não foi possível abrir o canal para agentes de IA: {error}"
                        ));
                        self.preferences.allow_agents = false;
                        None
                    }
                }
            } else {
                None
            };
            // The project's lock says whether agents may reach it live.
            if let Some(lock) = &mut self.lock {
                let _ = lock.set_agents(self.preferences.allow_agents);
            }
        }
        let project = (!self.home.visible).then(|| {
            (
                self.state.project.name.clone(),
                self.path.clone().filter(|_| !self.home.example_copy),
            )
        });
        let Some(channel) = self.agents.as_mut() else {
            return;
        };
        channel.advertise(project.as_ref().map(|(n, p)| (n.as_str(), p.as_deref())));
        while let Ok(request) = channel.requests.try_recv() {
            channel.queue.push_back(request);
        }
        loop {
            let Some(front) = self.agents.as_ref().and_then(|c| c.queue.front()) else {
                break;
            };
            if edits(&front.method, &front.params) && self.person_editing(ctx) {
                ctx.request_repaint_after(Duration::from_millis(100));
                break;
            }
            let request = self.agents.as_mut().unwrap().queue.pop_front().unwrap();
            if request.method == "export" {
                // It answers when the export is over, while requests go on.
                self.agent_export(ctx, &request.params, request.reply);
                continue;
            }
            let result = self.agent_answer(ctx, &request.method, &request.params);
            let _ = request.reply.send(result);
        }
    }
    pub(crate) fn agent_connected(&self) -> bool {
        self.agents.as_ref().is_some_and(AgentChannel::connected)
    }
    /// The scene a request names by its ID or name, else the one open in the editor.
    fn agent_scene(&self, params: &Json) -> Result<Id, String> {
        if self.home.visible {
            return Err("Nenhum projeto aberto no editor.".into());
        }
        match params["scene"].as_str() {
            Some(scene) => Ok(self.state.project.find_scene(scene, "scene")?.id.clone()),
            None => Ok(self.scene_id.clone()),
        }
    }
    /// The test of the game as agents read it, in `status` and in answers to `play`; with
    /// `errors`, the test's script errors too (see [`test_script_errors`]), which only
    /// oxy_status and oxy_play ask for: the other tools read the status to find editors.
    pub(crate) fn play_status(&self, errors: bool) -> Json {
        let Some(runtime) = &self.play.runtime else {
            return self.play.stopped_status();
        };
        let mut play = json!({
            "running": true,
            "paused": runtime.paused,
            // The game's own pause (its menu), apart from the test's.
            "game_paused": runtime.game_paused(),
            "driven_by": match self.play.driver {
                Driver::Person => "person",
                Driver::Agent => "agent",
            },
            "mouse_captured": self.play.capture
                && !self.play.unfocused
                && self.showing_game()
                && runtime.wants_relative_mouse(),
            // What the game asks, whoever plays: a person's cursor would be free.
            "cursor_free": !runtime.wants_relative_mouse(),
            // Game time goes on only while the game view is drawn.
            "advancing": self.showing_game() && !runtime.paused,
            "scene": {"id": runtime.scene_id(), "name": runtime.scene().name},
            "time": runtime.time,
            "seed": self.play.seed,
        });
        if let Some(until) = self.play.queued_until() {
            play["queued_until"] = json!(until);
        }
        // Capped like a simulation report's variables.
        let (variables, left_out) = runtime.variable_values(oxy_core::headless::MAX_ENTRIES);
        if !variables.is_empty() {
            play["variables"] = json!(variables);
        }
        if left_out > 0 {
            play["variables_truncated"] = json!(left_out);
        }
        if errors {
            add_script_errors(&mut play, runtime);
        }
        play
    }
    /// [`Self::agent_request`], and the area of the Pintura follows what it did: the next
    /// request, in the same frame, may put back the piece or the size this one changed.
    pub(super) fn agent_answer(
        &mut self,
        ctx: &egui::Context,
        method: &str,
        params: &Json,
    ) -> Result<Json, String> {
        let answer = self.agent_request(ctx, method, params);
        self.follow_paint_area();
        answer
    }
    fn agent_request(
        &mut self,
        ctx: &egui::Context,
        method: &str,
        params: &Json,
    ) -> Result<Json, String> {
        match method {
            "status" => {
                let save_refusal = self.save_refusal();
                let mut status = json!({
                    "editor": env!("OXY_APP_VERSION"),
                    "project": (!self.home.visible).then(|| json!({
                        "name": self.state.project.name,
                        "path": self.path.as_ref().map(|p| p.display().to_string()),
                        "unsaved_changes": self.dirty(),
                    })),
                    "active_scene": (!self.home.visible).then(|| self.scene_id.clone()),
                    "mode": match self.tab {
                        Tab::Scene => "scene",
                        Tab::Studio => "studio",
                        Tab::Logic => "logic",
                    },
                    "selection": self.selection.ids,
                    "busy": self.agent_busy(),
                    "undo": self.history.undo_label(),
                    "redo": self.history.redo_label(),
                    // While a test runs, edits are refused until it stops.
                    "play": self.play_status(params["script_errors"] == true),
                    "can_save": save_refusal.is_none(),
                });
                if let Some(reason) = save_refusal {
                    status["save_refusal"] = json!(reason);
                }
                if !self.home.visible {
                    let project = &self.state.project;
                    let root = self.path.as_deref().and_then(std::path::Path::parent);
                    status["project"]["layout"] = json!(query::layout_name(project.layout));
                    if project.layout == Layout::Legacy && root.is_some() {
                        // The next save, the person's or an agent's, organizes it in folders.
                        status["project"]["conversion_pending"] = json!(true);
                    }
                    // Only oxy_status asks: the other tools read the status to find editors.
                    if let (true, Some(root)) = (params["scripts"] == true, root) {
                        status["project"]["scripts"] = query::scripts_status(project, root);
                    }
                }
                Ok(status)
            }
            "play" => self.agent_play(params),
            "test_object" => {
                if self.home.visible {
                    return Err("Nenhum projeto aberto no editor.".into());
                }
                test_object(self.play.runtime.as_ref(), params)
            }
            "save" => self.agent_save(),
            "scripts" => self.agent_script_files(params),
            "console" => self.console_answer(params),
            // With textures: "dirty", the pixels painted and not saved yet that the scene
            // shows go along, for the MCP server's captures to draw them.
            "document" => {
                self.agent_scene(params)?;
                let project =
                    serde_json::to_value(&self.state.project).map_err(|e| e.to_string())?;
                if params["textures"] != "dirty" {
                    return Ok(project);
                }
                let mut answer = oxy_core::studio::shot::textures_json(
                    &self.state.project,
                    &self.state.images,
                    params["scene"].as_str(),
                )?;
                answer["project"] = project;
                Ok(answer)
            }
            // The same answers, with the same arguments, as the MCP server gives on files; the
            // summary with what the project's folder holds.
            "summary" => {
                self.agent_scene(params)?;
                let root = self.path.as_deref().and_then(std::path::Path::parent);
                let images = &self.state.images;
                query::summary_in(&self.state.project, root, params, &|id| images.is_dirty(id))
            }
            "scene_tree" | "entity" | "find" => {
                let scene = self.agent_scene(params)?;
                let mut answer = query::answer(&self.state.project, &scene, method, params)?;
                if method == "entity"
                    && let Some(root) = self.path.as_deref().and_then(std::path::Path::parent)
                {
                    query::describe_scripts(&mut answer, &self.state.project, &scene, root);
                }
                Ok(answer)
            }
            // oxy_studio: exact reads of meshes, UVs, textures and clips, with the pixels the
            // person painted and has not saved yet.
            // With image: "uv", oxy_screenshot's picture of a piece's UVs instead.
            "studio" if params["image"] == "uv" => {
                let scene = self.agent_scene(params)?;
                oxy_core::studio::shot::uv_answer(
                    &self.state.project,
                    &self.state.images,
                    &scene,
                    params,
                )
            }
            "studio" => {
                let scene = self.agent_scene(params)?;
                oxy_core::studio::read::answer(
                    &self.state.project,
                    &self.state.images,
                    &scene,
                    params,
                )
            }
            "catalog" => query::catalog_query(params),
            "validate" => {
                self.agent_scene(params)?;
                let root = self.path.as_deref().and_then(std::path::Path::parent);
                let images = &self.state.images;
                Ok(query::validation_with(&self.state.project, root, &|id| {
                    images.is_dirty(id)
                }))
            }
            "apply" => {
                let commands = command::parse(&params["commands"])?;
                self.execute_agent(&commands)
            }
            "import" => {
                let scene = self.agent_scene(params)?;
                if let Some(model) = oxy_core::model_import::ModelImportRequest::parse(params)? {
                    return self.import_model_agent(model);
                }
                let batch = oxy_core::asset_import::ImportBatch::parse(params)?;
                self.import_agent(&batch, &scene)
            }
            "undo" | "redo" => {
                let label = self.agent_undo(method == "redo")?;
                Ok(json!({"done": label.is_some(), "label": label}))
            }
            "select" => {
                let scene = self.agent_scene(params)?;
                if let Some(reason) = self.agent_busy() {
                    return Err(reason.into());
                }
                let ids: Vec<Id> = serde_json::from_value(params["ids"].clone())
                    .map_err(|_| "Informe ids como uma lista de IDs".to_owned())?;
                if scene != self.scene_id {
                    if self.state.project.scene(&scene).is_none() {
                        return Err(format!("Cena {scene} não existe"));
                    }
                    self.set_scene(scene);
                }
                if let Some(missing) = ids.iter().find(|id| self.scene().entity(id).is_none()) {
                    return Err(format!("Objeto {missing} não existe nesta cena"));
                }
                self.select(ids.last().cloned());
                self.selection.ids = ids;
                Ok(json!({"selected": self.selection.ids}))
            }
            "screenshot" => {
                self.agent_scene(params)?;
                let colliders = params["colliders"].as_bool() == Some(true);
                let own = if self.showing_game() {
                    oxy_render::Display::default()
                } else {
                    self.studio_display()
                };
                let display = display_asked(params, own)?;
                let (pixels, size) = if colliders || display.is_some() || self.showing_game() {
                    self.agent_capture(ctx.pixels_per_point(), colliders, display)?
                } else {
                    self.renderer.read_pixels(&self.render_state)?
                };
                let png = oxy_render::offscreen::encode_png(pixels, size)?;
                Ok(json!({
                    "png_base64": oxy_core::encoding::base64(&png),
                    "width": size[0],
                    "height": size[1],
                    "view": if self.showing_game() { "game" } else { "editor_viewport" },
                    "colliders": colliders,
                    "display": display.map(|asked| json!({
                        "mode": asked.mode.name(),
                        "edges": asked.edges,
                    })),
                }))
            }
            "frame" => {
                self.agent_scene(params)?;
                self.frame_selection();
                Ok(json!({"done": true}))
            }
            other => Err(format!("Pedido desconhecido: {other}")),
        }
    }
    /// The view on screen drawn again, with the collider view on top when `colliders` is set,
    /// as with the debug view on: while the game shows, the game camera with the game
    /// interface, as the person sees them; otherwise the editor camera (without the Studio's
    /// modeling marks). Interface images come from the project files, so an image painted
    /// and not yet saved shows as saved. `display` draws the pieces in place of the view's own
    /// way (the game's, or the Studio's display mode). The frame shown to the person is not
    /// touched.
    fn agent_capture(
        &mut self,
        pixels_per_point: f32,
        colliders: bool,
        display: Option<oxy_render::Display>,
    ) -> Result<(Vec<u8>, [u32; 2]), String> {
        use oxy_render::offscreen::{ColliderOverlay, Overlays};
        let size = self.renderer.target_size();
        let root = self.root();
        let show_disabled = self.view.show_disabled_colliders;
        if self.showing_game()
            && let Some(runtime) = &self.play.runtime
        {
            self.renderer.show_grid = false;
            self.renderer.display = display.unwrap_or_default();
            let capture = self.renderer.capture(
                &self.render_state,
                &self.state.project,
                runtime.scene(),
                &root,
                &CameraState::for_runtime(runtime),
                size,
                None,
                Overlays {
                    interface: true,
                    colliders: colliders.then(|| ColliderOverlay {
                        selected: &[],
                        show_disabled,
                        runtime_world: runtime.physics_world(),
                    }),
                    components: None,
                    pixels_per_point,
                },
            );
            self.renderer.display = Default::default();
            return capture;
        }
        let scene = self.view_scene();
        self.renderer.show_grid = self.grid_shown();
        self.renderer.hide_selection_behind = self.studio_box_is_solid();
        // The stage the person sees in the Studio, with its display mode, its reference
        // picture and the area of the Pintura tab, only around this capture as in `viewport`.
        self.renderer
            .set_background_override(self.studio_backdrop());
        self.renderer.display = display.unwrap_or_else(|| self.studio_display());
        self.renderer.reference = self.studio_reference();
        self.renderer.marked_area = self.area_on_piece();
        let capture = self.renderer.capture(
            &self.render_state,
            &self.state.project,
            &scene,
            &root,
            &self.camera,
            size,
            self.selected.clone(),
            Overlays {
                interface: false,
                colliders: colliders.then(|| ColliderOverlay {
                    selected: &self.selection.ids,
                    show_disabled,
                    runtime_world: None,
                }),
                components: None,
                pixels_per_point,
            },
        );
        self.renderer.set_background_override(None);
        self.renderer.hide_selection_behind = false;
        self.renderer.display = Default::default();
        self.renderer.reference = None;
        self.renderer.marked_area = None;
        capture
    }
}

/// The display an agent asks a capture of the editor view for (`display` and `edges`), each
/// over `own`, the view's own, when left out; none when it asks for neither.
fn display_asked(
    params: &Json,
    own: oxy_render::Display,
) -> Result<Option<oxy_render::Display>, String> {
    let mode = match &params["display"] {
        Json::Null => None,
        Json::String(name) => Some(name.as_str()),
        _ => return Err("display precisa ser textured, solid ou wireframe".into()),
    };
    let edges = match &params["edges"] {
        Json::Null => None,
        Json::Bool(edges) => Some(*edges),
        _ => return Err("edges precisa ser true ou false".into()),
    };
    if mode.is_none() && edges.is_none() {
        return Ok(None);
    }
    oxy_render::Display::asked(own, mode, edges).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxy_core::runtime::FIXED_DT;
    use oxy_core::script::ScriptRef;

    const DOOR: &str = "Pista/porta.luau";

    /// A test of `count` objects named Porta 1, Porta 2… running `door`.
    fn scripted(door: &str, count: usize) -> Runtime {
        let mut project = Project::new("Erros");
        for n in 1..=count {
            let mut entity = Entity::new(format!("Porta {n}"), None);
            entity.scripts = vec![ScriptRef::new(DOOR)];
            project.scenes[0].entities.push(entity);
        }
        let options = RuntimeOptions {
            scripts: Arc::new(ScriptSources::from_texts([(DOOR, door)])),
            ..Default::default()
        };
        Runtime::with_options(&project, &project.start_scene, options).unwrap()
    }

    #[test]
    fn the_tests_script_errors_come_as_oxy_simulate_reports_them_capped() {
        // No errors: nothing is added to the play state.
        let quiet = scripted("local M = {}\nfunction M.on_step(self)\nend\nreturn M\n", 1);
        assert!(test_script_errors(&quiet).is_empty());
        // Luau's error two levels down: the object by name, the stack and the English text.
        let door = "local M = {}\nfunction M.ler(valor)\n    return valor.campo\nend\n\
                    function M.on_step(self)\n    M.ler(nil)\nend\nreturn M\n";
        let mut runtime = scripted(door, 1);
        for _ in 0..2 {
            runtime.advance(FIXED_DT, &InputFrame::default());
        }
        let fields = Json::Object(test_script_errors(&runtime));
        let errors = fields["script_errors"].as_array().unwrap();
        assert_eq!(errors.len(), 1, "{fields}");
        let error = &errors[0];
        assert_eq!(error["object"]["name"], "Porta 1");
        assert_eq!((&error["path"], &error["line"]), (&json!(DOOR), &json!(3)));
        assert_eq!(error["count"], 2);
        assert_eq!(
            error["traceback"],
            json!([
                {"path": DOOR, "line": 3, "function": "ler"},
                {"path": DOOR, "line": 6, "function": "on_step"},
            ])
        );
        assert_eq!(error["original"], "attempt to index nil with 'campo'");
        assert!(fields.get("script_errors_truncated").is_none());
        // Past the cap of a simulation's lists, the rest are counted.
        let many = oxy_core::headless::MAX_ENTRIES + 2;
        let refusing =
            "local M = {}\nfunction M.on_start(self)\n    audio.play(42)\nend\nreturn M\n";
        let runtime = scripted(refusing, many);
        let fields = Json::Object(test_script_errors(&runtime));
        assert_eq!(
            fields["script_errors"].as_array().unwrap().len(),
            oxy_core::headless::MAX_ENTRIES
        );
        assert_eq!(fields["script_errors_truncated"], 2);
        // An API refusal is in Portuguese already: no original.
        assert!(fields["script_errors"][0].get("original").is_none());
    }

    #[test]
    fn an_agents_stop_answers_with_the_script_errors_of_the_test_it_ended() {
        let door = "local M = {}\nfunction M.on_step(self)\n    local x = nil\n    \
                    return x.campo\nend\nreturn M\n";
        let mut runtime = scripted(door, 1);
        for _ in 0..2 {
            runtime.advance(FIXED_DT, &InputFrame::default());
        }
        let mut play = super::super::PlaySession {
            runtime: Some(runtime),
            seed: Some(9),
            mixer: oxy_audio::Mixer::silent(),
            ..Default::default()
        };
        // The stop hands the runtime back as the test goes.
        let ended = play.end().expect("the test's runtime");
        assert!(play.runtime.is_none());
        let mut answer = play.stopped_status();
        add_script_errors(&mut answer, &ended);
        assert_eq!(answer["running"], false);
        assert_eq!(answer["seed"], 9);
        let errors = answer["script_errors"].as_array().unwrap();
        assert_eq!(errors.len(), 1, "{answer}");
        assert_eq!(errors[0]["count"], 2);
        assert_eq!(
            errors[0]["traceback"],
            json!([{"path": DOOR, "line": 4, "function": "on_step"}])
        );
        // Stopped with no errors: the status alone; nothing left to end.
        let mut quiet = scripted("local M = {}\nreturn M\n", 1);
        quiet.advance(FIXED_DT, &InputFrame::default());
        let mut answer = play.stopped_status();
        add_script_errors(&mut answer, &quiet);
        assert_eq!(answer, json!({"running": false, "seed": 9}));
        assert!(play.end().is_none());
    }

    #[test]
    fn renaming_or_deleting_a_script_waits_for_the_persons_gesture() {
        let waits = |action: &str| edits("scripts", &json!({"action": action}));
        assert!(waits("rename") && waits("delete"));
        for action in ["list", "read", "write", "edit", "check", "vscode"] {
            assert!(!waits(action), "{action}");
        }
        assert!(!edits("scripts", &json!({})));
    }

    #[test]
    fn the_live_read_of_a_test_object_needs_a_test_and_names_its_object() {
        let door = "local M = {}\nM.state = { passos = 0 }\nfunction M.on_step(self)\n    \
                    self.state.passos += 1\nend\nreturn M\n";
        // No test: the same refusal as the other actions that need one.
        let asked = json!({"entity": "Porta 1"});
        assert_eq!(
            test_object(None, &asked).unwrap_err(),
            super::super::agent::NO_TEST
        );
        let mut runtime = scripted(door, 2);
        for _ in 0..3 {
            runtime.advance(FIXED_DT, &InputFrame::default());
        }
        // With no object: every file's cost, and the game time.
        let all = test_object(Some(&runtime), &json!({})).unwrap();
        assert_eq!(all["script_time"][0]["path"], DOOR, "{all}");
        assert!(all["time"].as_f64().unwrap() > 0.);
        assert!(all.get("entity").is_none() && all.get("state").is_none());
        assert!(
            test_object(Some(&runtime), &json!({"entity": 3}))
                .unwrap_err()
                .starts_with("entity precisa ser um texto")
        );
        // The live read never waits for a person's drag; play, an edit, does.
        assert!(!edits("test_object", &json!({})) && edits("play", &json!({})));
        // By name: memory, the game time and the script's cost.
        let answer = test_object(Some(&runtime), &asked).unwrap();
        assert_eq!(answer["entity"]["name"], "Porta 1");
        assert_eq!(answer["state"][DOOR]["memory"]["passos"], 3.0, "{answer}");
        assert!(answer["time"].as_f64().unwrap() > 0.);
        assert_eq!(answer["script_time"][0]["path"], DOOR);
        assert!(answer.get("truncated").is_none());
        // By ID, and an unknown one refused by the test's scene.
        let id = runtime.scene().entities_named("Porta 2")[0].id.clone();
        let answer = test_object(Some(&runtime), &json!({"entity": id})).unwrap();
        assert_eq!(answer["entity"]["name"], "Porta 2");
        let refused = test_object(Some(&runtime), &json!({"entity": "Janela"})).unwrap_err();
        assert!(refused.contains("não é o ID nem o nome"), "{refused}");
    }
}
