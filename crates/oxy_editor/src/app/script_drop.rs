//! Attaching a script by dropping it: a script dragged from the Library (its [`LibraryDrag`],
//! when it carries one script alone) or a `.luau` file dragged in from another program lands on
//! an object of the scene view, on a row of the Hierarchy or on the Properties panel, which
//! stands for the selected objects. While it is dragged the target under the pointer is
//! outlined and a label at the pointer says what dropping does; the drop attaches through the
//! command the Library's Anexar runs, as one undo step. A file from outside is first copied into
//! the folder the Library has open, never over a file that is there (a dialog then offers the
//! one that exists); on the Library it is only copied, and images and sounds dropped there are
//! imported. Each panel offers its rectangles as it draws them; the frame ends by doing the
//! drop, and what it outlines is the target the frame before found.
use super::library::{Key, LibraryDrag};
use super::script_status::file_name;
use super::*;
use crate::theme;
use std::collections::VecDeque;

/// What the view's status line says while a script is dragged.
pub(crate) const HINT: &str =
    "solte num objeto da cena, na Hierarquia ou nas Propriedades · Esc cancela";
/// Why a drop on the scene waits.
const MESH_OPERATION: &str = "Termine ou cancele a operação em curso.";

/// Where what is dragged may land.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// An object of the scene, in the view or on its row of the Hierarchy.
    Object(Id),
    /// The Properties panel: the selected objects.
    Properties,
    /// The Library: a file from outside is copied or imported, and nothing is attached.
    Library,
}

/// What dropping a script on a target does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// Attaches it to the objects `to`, which the labels call `name` ("Chão", "3 objetos").
    Attach { to: Vec<Id>, name: String },
    /// Nothing, and the notices say why.
    Told(String),
}

/// Whether attaching the script `path` to `e` changes it: `e` lacks the script, or has it and
/// lacks an attribute of `declared`, the names the script declares, which attaching it again
/// creates (see `oxy_core::script::give_declared`).
pub(crate) fn attach_changes(e: &Entity, path: &str, declared: &[String]) -> bool {
    !e.scripts.iter().any(|s| s.path == path)
        || declared.iter().any(|name| !e.attributes.contains_key(name))
}

/// The objects of `selection` in `scene` that attaching the script `path` changes (see
/// [`attach_changes`]): what the Library's Anexar and a drop on the Properties attach to.
pub(crate) fn attach_targets(
    scene: &Scene,
    selection: &[Id],
    path: &str,
    declared: &[String],
) -> Vec<Id> {
    selection
        .iter()
        .filter(|id| {
            scene
                .entity(id)
                .is_some_and(|e| attach_changes(e, path, declared))
        })
        .cloned()
        .collect()
}

/// What dropping the script `path` on `target` does in `scene`, with `selection` selected; none
/// where the target takes no script (the Library, the Properties with nothing selected, an
/// object that is gone). `declared` are the attributes the script declares: an object that has
/// it is left out unless it lacks some of them (see [`attach_changes`]). `blocked` is why the
/// scene cannot be edited now, if so.
pub(crate) fn plan(
    scene: &Scene,
    selection: &[Id],
    target: &Target,
    (path, declared): (&str, &[String]),
    blocked: Option<&str>,
) -> Option<Plan> {
    let objects: Vec<&Entity> = match target {
        Target::Object(id) => scene.entity(id).into_iter().collect(),
        Target::Properties => selection.iter().filter_map(|id| scene.entity(id)).collect(),
        Target::Library => return None,
    };
    if objects.is_empty() {
        return None;
    }
    if let Some(why) = blocked {
        return Some(Plan::Told(why.to_owned()));
    }
    let script = file_name(path);
    let to: Vec<Id> = match target {
        Target::Properties => attach_targets(scene, selection, path, declared),
        _ => objects
            .iter()
            .filter(|e| attach_changes(e, path, declared))
            .map(|e| e.id.clone())
            .collect(),
    };
    Some(match (objects.as_slice(), to.is_empty()) {
        ([one], true) => Plan::Told(format!("{script} já está anexado a {}.", one.name)),
        (_, true) => Plan::Told(format!(
            "{script} já está anexado aos objetos selecionados."
        )),
        ([one], false) => Plan::Attach {
            to,
            name: one.name.clone(),
        },
        (many, false) => Plan::Attach {
            to,
            name: format!("{} objetos", many.len()),
        },
    })
}

/// The label at the pointer over an object: "Soltar anexa contagem.luau a Chão", in the parts
/// before, of and after the script's name.
pub(crate) fn pointer_line(object: &str) -> (&'static str, String) {
    ("Soltar anexa ", format!(" a {object}"))
}

/// What the drop area says: "Solte para anexar a Chão".
pub(crate) fn area_line(object: &str) -> String {
    format!("Solte para anexar a {object}")
}

/// What the drop area says of a file from outside: where its copy goes.
pub(crate) fn copy_line(folder: &str) -> String {
    match file_name(folder) {
        "" => "Copiado para a pasta do projeto.".to_owned(),
        name => format!("Copiado para a pasta {name} do projeto."),
    }
}

/// What the Console keeps of a copy made.
fn copied_line(name: &str, folder: &str) -> String {
    match file_name(folder) {
        "" => format!("{name} foi copiado para a pasta do projeto."),
        folder => format!("{name} foi copiado para a pasta {folder} do projeto."),
    }
}

/// "em Pista" or "na pasta do projeto": the folder `folder` of the project in a sentence.
fn place(folder: &str) -> String {
    match file_name(folder) {
        "" => "na pasta do projeto".to_owned(),
        name => format!("em {name}"),
    }
}

/// What a file dragged in from outside the engine becomes in the project saved in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Incoming {
    /// A script that is in the project's folder already, by its path there: attached as it is.
    Inside(String),
    /// A script copied to this path of the project.
    Copy(String),
    /// A script whose name the folder has already, on the script at this path: nothing is
    /// replaced.
    Taken(String),
    /// An image or a sound, which the Library imports.
    Asset(AssetKind),
    /// Not taken: why.
    Refused(String),
}

/// What `file`, dragged in from outside, becomes in the project saved in the folder `root`,
/// whose Library has `folder` open ("" is the root). Reads the disk and changes nothing.
pub(crate) fn incoming(root: &Path, folder: &str, file: &Path) -> Incoming {
    let name = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| file.display().to_string());
    let refused = || {
        Incoming::Refused(format!(
            "Só se importam arquivos .luau, .png e .wav, não {name}."
        ))
    };
    if !file.is_file() {
        return refused();
    }
    let extension = file
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase());
    match extension.as_deref() {
        Some("png") => return Incoming::Asset(AssetKind::Texture),
        Some("wav") => return Incoming::Asset(AssetKind::Audio),
        Some("luau") => {}
        _ => return refused(),
    }
    let checked =
        |path: String, taken: fn(String) -> Incoming| match oxy_core::script::normalize_path(&path)
        {
            Ok(_) => taken(path),
            Err(why) => Incoming::Refused(format!("{name}: {why}.")),
        };
    if let Some(inside) = inside(root, file) {
        return checked(inside, Incoming::Inside);
    }
    let to = match folder {
        "" => name.clone(),
        folder => format!("{folder}/{name}"),
    };
    match taken(root, folder, &name) {
        None => checked(to, Incoming::Copy),
        Some((existing, true)) => checked(
            match folder {
                "" => existing,
                folder => format!("{folder}/{existing}"),
            },
            Incoming::Taken,
        ),
        Some((_, false)) => Incoming::Refused(format!(
            "{name} não foi copiado: já existe uma pasta com esse nome {}.",
            place(folder)
        )),
    }
}

/// What the folder `folder` of the project in `root` has under the name `name`, in any case:
/// the name as the disk writes it and whether it is a file.
fn taken(root: &Path, folder: &str, name: &str) -> Option<(String, bool)> {
    let place = match folder {
        "" => root.to_owned(),
        folder => oxy_core::names::resolve(root, folder).ok()?,
    };
    std::fs::read_dir(place)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|entry| {
            let known = entry.file_name().to_string_lossy().into_owned();
            oxy_core::names::same_name(&known, name).then(|| (known, entry.path().is_file()))
        })
}

/// The path of `file` from the project's folder `root`, with `/`, when it is inside it.
fn inside(root: &Path, file: &Path) -> Option<String> {
    let root = std::fs::canonicalize(root).ok()?;
    let file = std::fs::canonicalize(file).ok()?;
    let rest = file.strip_prefix(&root).ok()?;
    let parts: Vec<String> = rest
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Copies `file` as the new file `to` of the project in `root`, whose folder exists. Only
/// creates: a file there already is an error and stays as it was.
pub(crate) fn copy_in(root: &Path, file: &Path, to: &str) -> Result<(), String> {
    let target = oxy_core::names::resolve(root, to).map_err(|error| error.to_string())?;
    oxy_core::fs_ops::copy_new(file, &target)
        .map(drop)
        .map_err(|error| error.to_string())
}

/// The script being dragged.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Dragged {
    /// Its file name, as the labels show it.
    name: String,
    /// The path it has, or will have, in the project: what an object attaches.
    path: String,
    /// For a file from outside that the drop copies: where to, as the labels say it.
    copied: Option<String>,
    /// It comes from outside the engine.
    outside: bool,
}

/// A script from outside whose name the open folder has already: the question the dialog asks.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Clash {
    name: String,
    /// The script of the project with that name.
    existing: String,
    /// Where the file was dropped.
    target: Target,
}

/// The state of a drag that may attach a script, kept from frame to frame.
#[derive(Default)]
pub(crate) struct ScriptDrop {
    dragged: Option<Dragged>,
    /// Something that may land is dragged or was just dropped: the targets are looked for.
    active: bool,
    /// Where the pointer is while it is over a panel, not over a window or a menu.
    pointer: Option<Pos2>,
    /// Whether this frame knows where the pointer is at all.
    located: bool,
    /// The target the pointer is over, as the panels of this frame offered it.
    hover: Option<Target>,
    /// The target the frame before found, when dropping there attaches, and how the labels name
    /// the objects: what this frame outlines.
    shown: Option<(Target, String)>,
    /// Where the Library was drawn this frame.
    library: Option<Rect>,
    /// The files dropped from outside, until the frame that knows where the pointer is.
    waiting: Vec<PathBuf>,
    /// What the file hovering was last worked out to be, for the folder open then.
    seen: Option<(PathBuf, Option<PathBuf>, String, Option<Dragged>)>,
    /// The scripts dropped whose names are taken, asked about one at a time.
    clashes: VecDeque<Clash>,
}

impl ScriptDrop {
    /// Whether the dialog about a taken name is open.
    pub(crate) fn dialog_open(&self) -> bool {
        !self.clashes.is_empty()
    }
}

/// Where the mouse is over the window, in points. A file dragged from another program holds
/// the mouse there, and winit tells no position during it nor at the drop, so Windows is asked.
#[cfg(all(windows, not(test)))]
fn outside_pointer(ctx: &egui::Context) -> Option<Pos2> {
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetCursorPos(point: *mut Point) -> i32;
    }
    let mut point = Point { x: 0, y: 0 };
    // `point` is a POINT alive for this synchronous call, which only writes to it.
    if unsafe { GetCursorPos(&mut point) } == 0 {
        return None;
    }
    // Both are pixels of the screen; the window's corner comes divided by the same scale.
    let window = ctx.input(|i| i.viewport().inner_rect)?;
    let scale = ctx.pixels_per_point();
    Some(egui::pos2(point.x as f32 / scale, point.y as f32 / scale) - window.min.to_vec2())
}
/// Where the pointer was last seen: other systems, and the tests, which script their pointer.
#[cfg(not(all(windows, not(test))))]
fn outside_pointer(ctx: &egui::Context) -> Option<Pos2> {
    ctx.input(|i| i.pointer.latest_pos())
}

/// Why files dropped from outside on `target` are not taken now, if so. During a mesh operation
/// nothing is taken, the Library included: an import is a step of the undo, and the operation
/// (Desenhar curva, the creation card) owns the step still pending.
fn drop_refusal(target: &Target, playing: bool, operation: bool) -> Option<&'static str> {
    if playing {
        Some(if *target == Target::Library {
            library::PLAYING
        } else {
            library::EDIT_DURING_TEST
        })
    } else if operation {
        Some(MESH_OPERATION)
    } else {
        None
    }
}

impl Editor {
    /// Why the scene takes no script now, if so.
    fn drop_blocked(&self) -> Option<&'static str> {
        if self.playing() {
            Some(library::EDIT_DURING_TEST)
        } else if self.mesh_operation_active() {
            Some(MESH_OPERATION)
        } else {
            None
        }
    }

    /// Before the panels: what is dragged in this frame and where the pointer is.
    pub(crate) fn script_drop_begin(&mut self, ctx: &egui::Context) {
        let (hovered, dropped): (Vec<PathBuf>, Vec<PathBuf>) = ctx.input(|i| {
            let hovered = i.raw.hovered_files.iter();
            let dropped = i.raw.dropped_files.iter();
            (
                hovered.filter_map(|file| file.path.clone()).collect(),
                dropped.filter_map(|file| file.path.clone()).collect(),
            )
        });
        self.script_drop.hover = None;
        self.script_drop.library = None;
        self.script_drop.waiting.extend(dropped);
        let library = egui::DragAndDrop::payload::<LibraryDrag>(ctx).and_then(|drag| {
            match drag.items.as_slice() {
                [Key::Script(path)] => Some(Dragged {
                    name: file_name(path).to_owned(),
                    path: path.clone(),
                    copied: None,
                    outside: false,
                }),
                _ => None,
            }
        });
        let outside = !hovered.is_empty() || !self.script_drop.waiting.is_empty();
        let pointer = if outside {
            outside_pointer(ctx)
        } else {
            ctx.input(|i| i.pointer.latest_pos())
        };
        self.script_drop.located = pointer.is_some();
        // Panels have no layer of their own: a window, a menu or a dialog over them takes
        // nothing.
        self.script_drop.pointer = pointer.filter(|p| {
            matches!(
                ctx.layer_id_at(*p).map(|layer| layer.order),
                None | Some(egui::Order::Background)
            )
        });
        let script = |file: &&PathBuf| {
            file.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("luau"))
        };
        let dragged = match library {
            Some(script) => Some(script),
            None => hovered
                .iter()
                .find(script)
                .and_then(|file| self.hovering(file)),
        };
        self.script_drop.dragged = dragged;
        self.script_drop.active = self.script_drop.dragged.is_some() || outside;
        if !hovered.is_empty() {
            // The pointer is asked for, not told: the frames come by themselves.
            ctx.request_repaint();
        }
    }

    /// The script the file `file`, hovering from outside, would be; none for what is no script
    /// or is refused. Worked out again when the file or the open folder changes.
    fn hovering(&mut self, file: &Path) -> Option<Dragged> {
        let root = self.project_root();
        let folder = self.open_folder();
        if let Some((seen, at, open, dragged)) = &self.script_drop.seen
            && seen == file
            && *at == root
            && *open == folder
        {
            return dragged.clone();
        }
        let name = file.file_name()?.to_string_lossy().into_owned();
        let script = |path: String, copied: Option<String>| Dragged {
            name: name.clone(),
            path,
            copied,
            outside: true,
        };
        let dragged = match &root {
            Some(root) => match incoming(root, &folder, file) {
                Incoming::Inside(path) | Incoming::Taken(path) => Some(script(path, None)),
                Incoming::Copy(path) => Some(script(path, Some(copy_line(&folder)))),
                Incoming::Asset(_) | Incoming::Refused(_) => None,
            },
            // Saved first, in the folder the person picks at the drop.
            None => Some(script(name.clone(), None)),
        };
        self.script_drop.seen = Some((file.to_owned(), root, folder, dragged.clone()));
        dragged
    }

    /// The file name of the script being dragged, for the view's status line.
    pub(crate) fn dragged_script(&self) -> Option<&str> {
        self.script_drop.dragged.as_ref().map(|d| d.name.as_str())
    }

    /// Offers `rect` as where `target` is, to what is dragged. Answers whether a drop there
    /// attaches the script: the target then shows that it takes the drop.
    pub(crate) fn offer_drop(&mut self, rect: Rect, target: Target) -> bool {
        if !self.script_drop.active {
            return false;
        }
        let takes = matches!(&self.script_drop.shown, Some((shown, _)) if *shown == target);
        if self.script_drop.pointer.is_some_and(|p| rect.contains(p)) {
            self.script_drop.hover = Some(target);
        }
        takes
    }

    /// The Library's dock was drawn at `rect`: a file from outside dropped there is copied.
    pub(crate) fn offer_library_drop(&mut self, rect: Rect) {
        self.script_drop.library = Some(rect);
    }

    /// The scene view at `rect`: the object under the pointer is offered what is dragged, and
    /// the one that takes it is outlined.
    pub(crate) fn viewport_drop(
        &mut self,
        ui: &egui::Ui,
        scene: &Scene,
        rect: Rect,
        size: [u32; 2],
    ) {
        if !self.script_drop.active {
            return;
        }
        if let Some((Target::Object(id), _)) = &self.script_drop.shown
            && let Some(outline) = self.screen_bounds(scene, id, rect, size)
        {
            ui.painter_at(rect).rect(
                outline.expand(4.),
                4.,
                theme::ACCENT_FILL,
                egui::Stroke::new(2., theme::ACCENT_BRIGHT),
                egui::StrokeKind::Outside,
            );
        }
        let Some(p) = self
            .script_drop
            .pointer
            .filter(|p| self.viewport_free_at(rect, *p))
        else {
            return;
        };
        let picked = oxy_render::pick_ui(scene, rect, p).or_else(|| {
            oxy_render::pick(
                scene,
                &self.camera,
                size,
                [p.x - rect.min.x, p.y - rect.min.y],
            )
            .map(|hit| hit.entity)
        });
        if let Some(id) = picked {
            self.offer_drop(rect, Target::Object(id));
        }
    }

    /// Where the object `id` of `scene` shows in the view at `rect`: its interface element, or
    /// the box around its shape as the camera sees it.
    fn screen_bounds(&self, scene: &Scene, id: &str, rect: Rect, size: [u32; 2]) -> Option<Rect> {
        let entity = scene.entity(id)?;
        if let Some(element) = &entity.ui {
            return Some(oxy_render::game_ui::element_rect(element, rect));
        }
        if !entity.has_geometry() {
            return None;
        }
        let world = scene.world_matrix(id).ok()?;
        let half = Vec3::from(entity.dimensions) * 0.5;
        let (min, max) = entity
            .mesh
            .as_ref()
            .and_then(|mesh| mesh.prepared().bounds)
            .unwrap_or((-half, half));
        let mut bounds = Rect::NOTHING;
        for corner in 0..8 {
            let local = Vec3::new(
                if corner & 1 == 0 { min.x } else { max.x },
                if corner & 2 == 0 { min.y } else { max.y },
                if corner & 4 == 0 { min.z } else { max.z },
            );
            let p = self
                .camera
                .world_to_screen(world.transform_point3(local), size)?;
            bounds.extend_with(rect.min + Vec2::from(p));
        }
        bounds.is_positive().then_some(bounds)
    }

    /// The Properties panel at `rect`: it stands for the selected objects, and shows the drop
    /// area over itself while what is dragged over it would be attached to them.
    pub(crate) fn properties_drop(&mut self, ctx: &egui::Context, rect: Rect) {
        if !self.offer_drop(rect, Target::Properties) {
            return;
        }
        let (Some(dragged), Some((_, object))) =
            (&self.script_drop.dragged, &self.script_drop.shown)
        else {
            return;
        };
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(rect);
        painter.rect_filled(rect, 0., theme::BG_PANEL.gamma_multiply(0.55));
        let area = Rect::from_min_max(
            egui::pos2(rect.left() + 6., rect.top() + theme::PANEL_HEADER_HEIGHT),
            rect.max - Vec2::splat(6.),
        );
        drop_area(&painter, area);
        let note = dragged.copied.as_deref().filter(|_| dragged.outside);
        drop_texts(&painter, area, &dragged.name, &area_line(object), note);
    }

    /// After the panels: does the drop made in this frame, shows the label at the pointer and
    /// keeps the target the next frame outlines.
    pub(crate) fn script_drop_end(&mut self, ctx: &egui::Context) {
        let pointer = self.script_drop.pointer;
        let target = self.script_drop.hover.take().or_else(|| {
            let library = self.script_drop.library?;
            pointer
                .is_some_and(|p| library.contains(p))
                .then_some(Target::Library)
        });
        self.script_drop.shown = None;
        if !self.script_drop.waiting.is_empty() {
            // Where the files fell is known once the pointer is.
            if self.script_drop.located {
                let files = std::mem::take(&mut self.script_drop.waiting);
                self.drop_files(files, target);
            } else {
                ctx.request_repaint();
            }
            return;
        }
        let Some(dragged) = self.script_drop.dragged.clone() else {
            return;
        };
        if !dragged.outside && ctx.input(|i| i.pointer.any_released()) {
            if let Some(target) = target {
                self.drop_script(&dragged.path, &target);
            }
            return;
        }
        let attaches = target.as_ref().and_then(|target| {
            match plan(
                self.scene(),
                &self.selection.ids,
                target,
                (&dragged.path, self.script_status.declared(&dragged.path)),
                self.drop_blocked(),
            ) {
                Some(Plan::Attach { name, .. }) => Some(name),
                _ => None,
            }
        });
        if let Some(p) = pointer {
            match (&target, &attaches) {
                (Some(Target::Object(_)), Some(object)) => pointer_label(ctx, p, &dragged, object),
                (Some(Target::Library), _) if dragged.outside && dragged.copied.is_some() => {
                    pointer_label(ctx, p, &dragged, "")
                }
                _ => {}
            }
        }
        self.script_drop.shown = target.zip(attaches);
    }

    /// The script `path` of the project dropped on `target`: attached to the objects it stands
    /// for, the object dropped on selected so that its card shows; a drop that attaches nothing
    /// says why in the notices. Answers whether it attached.
    fn drop_script(&mut self, path: &str, target: &Target) -> bool {
        let blocked = self.drop_blocked();
        let declared = self.script_status.declared(path);
        match plan(
            self.scene(),
            &self.selection.ids,
            target,
            (path, declared),
            blocked,
        ) {
            Some(Plan::Attach { to, .. }) => {
                if let Target::Object(id) = target
                    && !self.selection.ids.contains(id)
                {
                    self.select(Some(id.clone()));
                }
                // As after the Library's Anexar, the keys go back to the scene.
                self.library.focus = false;
                self.attach_script(path, &to)
            }
            Some(Plan::Told(why)) => {
                self.warn(why);
                false
            }
            None => false,
        }
    }

    /// The files `files`, dragged in from outside, dropped on `target`: a script is copied into
    /// the folder the Library has open (one of the project's folder stays where it is) and
    /// attached to what `target` stands for; on the Library it is only copied, and images and
    /// sounds are imported there. Nothing is replaced, and what is not taken is told.
    fn drop_files(&mut self, files: Vec<PathBuf>, target: Option<Target>) {
        let Some(target) = target else {
            return;
        };
        // Properties that show no object, or an object that is gone: nothing to attach to, so
        // nothing is copied either.
        let nowhere = target != Target::Library
            && plan(self.scene(), &self.selection.ids, &target, ("", &[]), None).is_none();
        if nowhere {
            return;
        }
        if let Some(why) = drop_refusal(&target, self.playing(), self.mesh_operation_active()) {
            self.warn(why);
            return;
        }
        // As the Library's Importar: a project never saved is saved first, in the folder the
        // files go to.
        if self.path.is_none() && !self.save() {
            return;
        }
        let Some(root) = self.project_root() else {
            return;
        };
        let folder = self.open_folder();
        let mut assets = Vec::new();
        for file in files {
            let name = file
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            match incoming(&root, &folder, &file) {
                Incoming::Asset(kind) if target == Target::Library => assets.push((file, kind)),
                Incoming::Asset(_) => self.warn(format!(
                    "{name}: imagens e sons são soltos na Biblioteca; num objeto, só scripts .luau."
                )),
                Incoming::Refused(why) => self.warn(why),
                Incoming::Inside(path) => self.script_arrived(&path, &target),
                Incoming::Copy(to) => match copy_in(&root, &file, &to) {
                    Ok(()) => {
                        self.log(copied_line(&name, &folder));
                        // OXY's own file is no change from outside, and the Library marks it.
                        self.rebase_scan();
                        self.script_status.look_again();
                        self.library.new.insert(Key::Script(to.clone()));
                        self.script_arrived(&to, &target);
                    }
                    Err(error) => self.warn(format!("{name} não foi copiado: {error}")),
                },
                Incoming::Taken(existing) if target == Target::Library => {
                    self.warn(format!(
                        "{name} não foi copiado: já existe um script com esse nome {}.",
                        place(&folder)
                    ));
                    self.show_script(&existing);
                }
                Incoming::Taken(existing) => self.script_drop.clashes.push_back(Clash {
                    name,
                    existing,
                    target: target.clone(),
                }),
            }
        }
        if !assets.is_empty() {
            let imported = self.import_files(&assets, &folder, false);
            if !imported.is_empty() {
                self.library.selection = imported.into_iter().map(Key::Asset).collect();
            }
        }
    }

    /// The script `path` of the project, just dropped from outside on `target`: shown in the
    /// Library, or attached to what the target stands for.
    fn script_arrived(&mut self, path: &str, target: &Target) {
        if *target == Target::Library {
            self.show_script(path);
        } else {
            self.drop_script(path, target);
        }
    }

    /// Selects the script `path` in the Library.
    fn show_script(&mut self, path: &str) {
        self.library.selection = vec![Key::Script(path.to_owned())];
    }

    /// The dialog about a script from outside whose name the open folder has: attach the one
    /// that exists, or leave everything as it is.
    pub(crate) fn script_drop_dialog(&mut self, ctx: &egui::Context) {
        let Some(clash) = self.script_drop.clashes.front().cloned() else {
            return;
        };
        let folder = clash
            .existing
            .rsplit_once('/')
            .map_or("", |(folder, _)| folder);
        let mut close = false;
        let mut attach = false;
        let response = egui::Modal::new("script_drop_clash".into()).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 48.).clamp(160., 420.));
            close = crate::widgets::dialog_header(
                ui,
                &format!("Já existe {} {}", clash.name, place(folder)),
            );
            crate::widgets::hint(
                ui,
                "Nada foi copiado nem substituído. Anexar o script que já está no projeto?",
            );
            crate::widgets::dialog_footer(ui, |ui| {
                attach =
                    crate::widgets::primary_button(ui, "Anexar o que já existe", true).clicked();
                close |= crate::widgets::secondary_button(ui, "Cancelar").clicked();
            });
        });
        if attach {
            self.script_drop.clashes.pop_front();
            self.drop_script(&clash.existing, &clash.target);
        } else if close || response.should_close() {
            self.script_drop.clashes.pop_front();
        }
    }
}

#[cfg(test)]
impl Editor {
    /// Whether the dialog about a dropped script whose name is taken is open.
    pub(crate) fn qa_drop_dialog(&self) -> bool {
        self.script_drop.dialog_open()
    }
    /// Where a drop made now attaches the script: the object's ID (none for the Properties
    /// panel, which stands for the selection) and how the labels name the objects.
    pub(crate) fn qa_drop_shown(&self) -> Option<(Option<&str>, &str)> {
        let (target, name) = self.script_drop.shown.as_ref()?;
        let object = match target {
            Target::Object(id) => Some(id.as_str()),
            Target::Properties | Target::Library => None,
        };
        Some((object, name.as_str()))
    }
}

/// The chip of a script: its mark and its file name.
fn script_chip(ui: &mut egui::Ui, name: &str) {
    egui::Frame::new()
        .fill(theme::BG_WINDOW)
        .stroke(egui::Stroke::new(1., theme::BORDER))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(9, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (mark, _) = ui.allocate_exact_size(Vec2::new(16., 16.), Sense::hover());
                crate::icons::braces(ui.painter(), mark, theme::ACCENT_BRIGHT);
                ui.label(egui::RichText::new(name).monospace().size(12.));
            });
        });
}

/// The label at the pointer `p` over where `dragged` lands: for a script of the Library, under
/// its own label, "Soltar anexa contagem.luau a Chão"; for a file from outside, its chip, the
/// object it is attached to (none on the Library) and where its copy goes.
fn pointer_label(ctx: &egui::Context, p: Pos2, dragged: &Dragged, object: &str) {
    let offset = if dragged.outside {
        Vec2::new(14., 10.)
    } else {
        Vec2::new(14., 44.)
    };
    egui::Area::new(egui::Id::new("script_drop_label"))
        .order(egui::Order::Tooltip)
        .fixed_pos(p + offset)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme::BG_BASE)
                .stroke(egui::Stroke::new(1., theme::ACCENT))
                .corner_radius(6)
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    if !dragged.outside {
                        let (before, after) = pointer_line(object);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.;
                            ui.label(egui::RichText::new(before).size(12.5).color(theme::TEXT));
                            ui.label(
                                egui::RichText::new(&dragged.name)
                                    .monospace()
                                    .size(12.)
                                    .color(theme::TEXT),
                            );
                            ui.label(egui::RichText::new(after).size(12.5).color(theme::TEXT));
                        });
                        return;
                    }
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.;
                        script_chip(ui, &dragged.name);
                        if !object.is_empty() {
                            ui.label(
                                egui::RichText::new(area_line(object))
                                    .font(theme::medium(13.))
                                    .color(theme::TEXT),
                            );
                        }
                        if let Some(copied) = &dragged.copied {
                            ui.label(
                                egui::RichText::new(copied)
                                    .size(12.)
                                    .color(theme::TEXT_MUTED),
                            );
                        }
                    });
                });
        });
}

/// The drop area over `area`: its tint and its dashed outline.
fn drop_area(painter: &egui::Painter, area: Rect) {
    painter.rect_filled(area, 8., theme::ACCENT_FILL);
    let inner = area.shrink(1.);
    let corners = [
        inner.left_top(),
        inner.right_top(),
        inner.right_bottom(),
        inner.left_bottom(),
        inner.left_top(),
    ];
    painter.extend(egui::Shape::dashed_line(
        &corners,
        egui::Stroke::new(2., theme::ACCENT_BRIGHT),
        6.,
        4.,
    ));
}

/// What the drop area says, centered at its bottom: the script's name with its mark, `line`
/// and, under it, `note`.
fn drop_texts(painter: &egui::Painter, area: Rect, script: &str, line: &str, note: Option<&str>) {
    let width = (area.width() - 28.).max(40.);
    let text = |text: &str, font: egui::FontId, color: Color32| {
        let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width);
        job.halign = egui::Align::Center;
        painter.layout_job(job)
    };
    let mut bottom = area.bottom() - 14.;
    let mut place = |galley: std::sync::Arc<egui::Galley>| {
        let top = bottom - galley.size().y;
        painter.galley(egui::pos2(area.center().x, top), galley, theme::TEXT);
        bottom = top - 6.;
        top
    };
    if let Some(note) = note {
        place(text(
            note,
            egui::FontId::proportional(12.),
            theme::TEXT_MUTED,
        ));
    }
    place(text(line, theme::medium(13.), theme::TEXT));
    // The chip: the braces and the name, in a box of their own.
    let name = painter.layout_no_wrap(script.to_owned(), egui::FontId::monospace(12.), theme::TEXT);
    let size = Vec2::new((name.size().x + 22. + 18.).min(width), name.size().y + 10.);
    let chip = Rect::from_min_size(
        egui::pos2(area.center().x - size.x / 2., bottom - size.y),
        size,
    );
    painter.rect(
        chip,
        6.,
        theme::BG_WINDOW,
        egui::Stroke::new(1., theme::BORDER),
        egui::StrokeKind::Inside,
    );
    let mark = Rect::from_min_size(
        egui::pos2(chip.left() + 9., chip.top()),
        Vec2::new(16., chip.height()),
    );
    crate::icons::braces(painter, mark, theme::ACCENT_BRIGHT);
    painter
        .with_clip_rect(chip.intersect(painter.clip_rect()))
        .galley(
            egui::pos2(mark.right() + 6., chip.center().y - name.size().y / 2.),
            name,
            theme::TEXT,
        );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::properties::scripts::{ATTACH, attach_commands};
    use oxy_core::script::ScriptRef;

    const COUNT: &str = "Pista/contagem.luau";

    /// A scene with Chão, Porta (which attaches the counting script already) and Luz.
    fn scene() -> (Scene, [Id; 3]) {
        let mut scene = Scene::new("Pista", SceneKind::ThreeD);
        let floor = Entity::new("Chão", Some(Primitive::Cube));
        let mut door = Entity::new("Porta", Some(Primitive::Cube));
        door.scripts = vec![ScriptRef::new(COUNT)];
        let light = Entity::new("Luz", None);
        let ids = [floor.id.clone(), door.id.clone(), light.id.clone()];
        scene.entities.extend([floor, door, light]);
        (scene, ids)
    }

    fn attach(to: &[&Id], name: &str) -> Option<Plan> {
        Some(Plan::Attach {
            to: to.iter().map(|id| (*id).clone()).collect(),
            name: name.into(),
        })
    }

    fn told(text: &str) -> Option<Plan> {
        Some(Plan::Told(text.into()))
    }

    #[test]
    fn nothing_dropped_is_taken_while_a_mesh_operation_owns_the_step() {
        // Not even into the Library: its import would take the pending step of the drawing.
        for target in [
            Target::Library,
            Target::Properties,
            Target::Object("Chão".into()),
        ] {
            assert_eq!(drop_refusal(&target, false, true), Some(MESH_OPERATION));
            assert_eq!(drop_refusal(&target, false, false), None);
        }
        assert_eq!(
            drop_refusal(&Target::Library, true, true),
            Some(library::PLAYING)
        );
        assert_eq!(
            drop_refusal(&Target::Properties, true, false),
            Some(library::EDIT_DURING_TEST)
        );
    }

    #[test]
    fn a_drop_on_an_object_attaches_to_it_unless_it_has_the_script() {
        let (scene, [floor, door, _]) = scene();
        let on = |id: &Id| plan(&scene, &[], &Target::Object(id.clone()), (COUNT, &[]), None);
        assert_eq!(on(&floor), attach(&[&floor], "Chão"));
        assert_eq!(on(&door), told("contagem.luau já está anexado a Porta."));
        // Another script goes to the door too, whatever is selected.
        let other = plan(
            &scene,
            std::slice::from_ref(&floor),
            &Target::Object(door.clone()),
            ("Pista/porta.luau", &[]),
            None,
        );
        assert_eq!(other, attach(&[&door], "Porta"));
        // An object that is gone takes nothing, and neither does the Library.
        assert_eq!(on(&"sumiu".to_owned()), None);
        assert_eq!(
            plan(&scene, &[], &Target::Library, (COUNT, &[]), None),
            None
        );
    }

    #[test]
    fn a_drop_on_the_properties_attaches_to_the_selected_objects_that_lack_the_script() {
        let (scene, [floor, door, light]) = scene();
        let on =
            |selection: &[Id]| plan(&scene, selection, &Target::Properties, (COUNT, &[]), None);
        // Nothing selected: the panel shows the project, which attaches nothing.
        assert_eq!(on(&[]), None);
        assert_eq!(on(std::slice::from_ref(&floor)), attach(&[&floor], "Chão"));
        assert_eq!(
            on(std::slice::from_ref(&door)),
            told("contagem.luau já está anexado a Porta.")
        );
        // Several: all that lack it, in one step, named by how many are selected.
        let all = [floor.clone(), door.clone(), light.clone()];
        assert_eq!(on(&all), attach(&[&floor, &light], "3 objetos"));
        let mut every = scene.clone();
        for entity in &mut every.entities {
            entity.scripts = vec![ScriptRef::new(COUNT)];
        }
        assert_eq!(
            plan(&every, &all, &Target::Properties, (COUNT, &[]), None),
            told("contagem.luau já está anexado aos objetos selecionados.")
        );
    }

    #[test]
    fn a_drop_during_a_test_is_refused_with_why() {
        let (scene, [floor, ..]) = scene();
        let why = "Pare o teste para editar a cena.";
        for target in [Target::Object(floor.clone()), Target::Properties] {
            let selection = std::slice::from_ref(&floor);
            assert_eq!(
                plan(&scene, selection, &target, (COUNT, &[]), Some(why)),
                told(why)
            );
        }
        // Where there is nothing to attach to, there is nothing to tell either.
        assert_eq!(
            plan(&scene, &[], &Target::Properties, (COUNT, &[]), Some(why)),
            None
        );
    }

    #[test]
    fn the_labels_read_as_the_boards_do() {
        let (before, after) = pointer_line("Chão");
        assert_eq!(
            format!("{before}contagem.luau{after}"),
            "Soltar anexa contagem.luau a Chão"
        );
        assert_eq!(area_line("Chão"), "Solte para anexar a Chão");
        assert_eq!(copy_line("Pista"), "Copiado para a pasta Pista do projeto.");
        assert_eq!(
            copy_line("Pista/Checkpoints"),
            "Copiado para a pasta Checkpoints do projeto."
        );
        assert_eq!(copy_line(""), "Copiado para a pasta do projeto.");
        assert_eq!(
            copied_line("girar.luau", "Pista"),
            "girar.luau foi copiado para a pasta Pista do projeto."
        );
        assert_eq!(place(""), "na pasta do projeto");
        assert_eq!(place("Pista/Checkpoints"), "em Checkpoints");
    }

    #[test]
    fn a_drop_attaches_in_one_undo_step_and_creates_the_declared_attributes() {
        let mut project = Project::new("Soltar");
        let (scene, [floor, door, light]) = scene();
        let id = scene.id.clone();
        project.scenes = vec![scene];
        project.start_scene = id.clone();
        let sources = ScriptSources::from_texts([(
            COUNT,
            "local M = {}\nM.attributes = { Total = 3 }\nreturn M\n",
        )]);
        let selection = [floor.clone(), door.clone(), light.clone()];
        let Some(Plan::Attach { to, .. }) = plan(
            &project.scenes[0],
            &selection,
            &Target::Properties,
            (COUNT, &[]),
            None,
        ) else {
            panic!("the drop attaches");
        };
        let before = project.clone();
        let mut images = TextureCache::default();
        let mut history = CommandHistory::new();
        history.begin(ATTACH, &project, &images);
        let commands = attach_commands(COUNT, &to);
        oxy_core::command::apply_with_scripts(&mut project, &id, &commands, &sources).unwrap();
        history.commit(&project, &mut images).unwrap();
        for object in [&floor, &light] {
            let entity = project.scenes[0].entity(object).unwrap();
            assert_eq!(entity.scripts, [ScriptRef::new(COUNT)]);
            assert_eq!(entity.attributes.get("Total"), Some(&Value::Number(3.)));
        }
        // The door had it: it stays as it was.
        assert_eq!(
            project.scenes[0].entity(&door),
            before.scenes[0].entity(&door)
        );
        assert_eq!(history.undo_label(), Some("Anexar script"));
        history.undo(&mut project, &mut images).unwrap();
        assert_eq!(project, before);
        assert_eq!(history.undo_label(), None);
    }

    /// An object that has the script and lacks attributes it declares is not refused: the drop
    /// and the Library's Anexar (same rule, `attach_changes`) attach it again, which creates
    /// what is missing in one undo step and leaves its scripts as they were.
    #[test]
    fn a_drop_on_an_object_that_has_the_script_creates_the_attributes_it_lacks() {
        let declared = ["Total".to_owned()];
        let (mut scene, [floor, door, light]) = scene();
        let on = |scene: &Scene, selection: &[Id], target: &Target| {
            plan(scene, selection, target, (COUNT, &declared), None)
        };
        let door_target = Target::Object(door.clone());
        assert_eq!(on(&scene, &[], &door_target), attach(&[&door], "Porta"));
        let all = [floor.clone(), door.clone(), light.clone()];
        assert_eq!(
            on(&scene, &all, &Target::Properties),
            attach(&[&floor, &door, &light], "3 objetos")
        );
        let lacking = scene.entity(&door).unwrap().clone();
        assert!(attach_changes(&lacking, COUNT, &declared));
        assert!(!attach_changes(&lacking, COUNT, &[]));
        // With the attribute, of any type, there is nothing to create: told as before.
        let e = scene.entity_mut(&door).unwrap();
        e.attributes
            .insert("Total".into(), Value::Text("três".into()));
        assert_eq!(
            on(&scene, &[], &door_target),
            told("contagem.luau já está anexado a Porta.")
        );
        attaching_again_fills();
    }

    /// The Library's Anexar attaches to the selected objects that lack the script and to those
    /// that have it and lack an attribute it declares; one that has it all is left out.
    #[test]
    fn the_librarys_anexar_takes_an_object_that_has_the_script_and_lacks_attributes() {
        let declared = ["Total".to_owned()];
        let (mut scene, [floor, door, light]) = scene();
        let selection = [floor.clone(), door.clone(), light.clone()];
        assert_eq!(
            attach_targets(&scene, &selection, COUNT, &declared),
            [floor.clone(), door.clone(), light.clone()]
        );
        // Without declared attributes, the door has nothing to gain.
        assert_eq!(
            attach_targets(&scene, &selection, COUNT, &[]),
            [floor.clone(), light.clone()]
        );
        scene
            .entity_mut(&door)
            .unwrap()
            .attributes
            .insert("Total".into(), Value::Number(0.));
        assert_eq!(
            attach_targets(&scene, &selection, COUNT, &declared),
            [floor.clone(), light.clone()]
        );
        // Only the door selected, now complete: nothing to attach (Anexar warns).
        assert!(attach_targets(&scene, std::slice::from_ref(&door), COUNT, &declared).is_empty());
        // An object that is gone is left out.
        assert!(attach_targets(&scene, &["sumiu".to_owned()], COUNT, &declared).is_empty());
    }

    /// Attaching `COUNT` again to `door`, which has it after another script, creates the
    /// attribute it lacks, keeps the order of its scripts and is one undo step.
    fn attaching_again_fills() {
        let mut project = Project::new("Soltar");
        let (mut scene, [floor, door, _]) = scene();
        let (floor, door) = (&floor, &door);
        let id = scene.id.clone();
        let e = scene.entity_mut(door).unwrap();
        e.scripts = vec![ScriptRef::new("Pista/porta.luau"), ScriptRef::new(COUNT)];
        e.attributes.insert("Aberta".into(), Value::Bool(true));
        project.scenes = vec![scene];
        project.start_scene = id.clone();
        let sources = ScriptSources::from_texts([
            (
                COUNT,
                "local M = {}\nM.attributes = { Total = 3, Aberta = false }\nreturn M\n",
            ),
            ("Pista/porta.luau", "local M = {}\nreturn M\n"),
        ]);
        let before = project.clone();
        let mut images = TextureCache::default();
        let mut history = CommandHistory::new();
        history.begin(ATTACH, &project, &images);
        let commands = attach_commands(COUNT, std::slice::from_ref(door));
        oxy_core::command::apply_with_scripts(&mut project, &id, &commands, &sources).unwrap();
        history.commit(&project, &mut images).unwrap();
        let e = project.scenes[0].entity(door).unwrap();
        assert_eq!(
            e.scripts,
            [ScriptRef::new("Pista/porta.luau"), ScriptRef::new(COUNT)]
        );
        assert_eq!(e.attributes.get("Total"), Some(&Value::Number(3.)));
        // One it had keeps its value.
        assert_eq!(e.attributes.get("Aberta"), Some(&Value::Bool(true)));
        assert_eq!(
            project.scenes[0].entity(floor),
            before.scenes[0].entity(floor)
        );
        assert_eq!(history.undo_label(), Some("Anexar script"));
        history.undo(&mut project, &mut images).unwrap();
        assert_eq!(project, before);
    }

    /// A project's folder with `Pista/contagem.luau`, and a folder outside it with `girar.luau`,
    /// `Contagem.luau`, a picture, a sound and a text.
    fn folders() -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("oxy-editor-script-drop-{}", new_id()));
        let (root, outside) = (base.join("projeto"), base.join("fora"));
        std::fs::create_dir_all(root.join("Pista")).unwrap();
        std::fs::create_dir_all(root.join(".oxy")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root.join(COUNT), "return { dentro = true }\n").unwrap();
        std::fs::write(root.join(".oxy/guardado.luau"), "return {}\n").unwrap();
        for (name, text) in [
            ("girar.luau", "return { fora = true }\n"),
            ("Contagem.luau", "return { fora = true }\n"),
            ("init.luau", "return {}\n"),
            ("Pedra.PNG", "png"),
            ("bipe.wav", "wav"),
            ("notas.txt", "texto"),
        ] {
            std::fs::write(outside.join(name), text).unwrap();
        }
        (root, outside)
    }

    #[test]
    fn a_file_from_outside_is_copied_attached_where_it_is_or_refused() {
        let (root, outside) = folders();
        // Into the folder the Library has open, or the project's root.
        assert_eq!(
            incoming(&root, "Pista", &outside.join("girar.luau")),
            Incoming::Copy("Pista/girar.luau".into())
        );
        assert_eq!(
            incoming(&root, "", &outside.join("girar.luau")),
            Incoming::Copy("girar.luau".into())
        );
        // A file of the project's folder is attached where it is, whatever folder is open.
        assert_eq!(
            incoming(&root, "", &root.join(COUNT)),
            Incoming::Inside(COUNT.into())
        );
        // The name is taken there, in any case: the script that exists, as the disk has it.
        assert_eq!(
            incoming(&root, "Pista", &outside.join("Contagem.luau")),
            Incoming::Taken(COUNT.into())
        );
        assert_eq!(
            incoming(&root, "", &outside.join("Contagem.luau")),
            Incoming::Copy("Contagem.luau".into())
        );
        // Images and sounds are the Library's to import.
        assert_eq!(
            incoming(&root, "Pista", &outside.join("Pedra.PNG")),
            Incoming::Asset(AssetKind::Texture)
        );
        assert_eq!(
            incoming(&root, "Pista", &outside.join("bipe.wav")),
            Incoming::Asset(AssetKind::Audio)
        );
        // Anything else is refused by its name, a folder and a file that is not there too.
        for other in [
            outside.join("notas.txt"),
            outside.clone(),
            outside.join("nada.luau"),
        ] {
            let name = other.file_name().unwrap().to_string_lossy().into_owned();
            assert_eq!(
                incoming(&root, "Pista", &other),
                Incoming::Refused(format!(
                    "Só se importam arquivos .luau, .png e .wav, não {name}."
                ))
            );
        }
        // A name no script of the project may have, and a file of a folder outside the project's
        // tree, are refused with why.
        for (folder, file) in [
            ("Pista", outside.join("init.luau")),
            ("", root.join(".oxy/guardado.luau")),
        ] {
            let Incoming::Refused(why) = incoming(&root, folder, &file) else {
                panic!("{} is taken", file.display());
            };
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            assert!(why.starts_with(&format!("{name}: ")), "{why}");
        }
        // A folder with the script's name is no script to attach.
        std::fs::create_dir_all(root.join("Pista/girar.luau")).unwrap();
        assert_eq!(
            incoming(&root, "Pista", &outside.join("girar.luau")),
            Incoming::Refused(
                "girar.luau não foi copiado: já existe uma pasta com esse nome em Pista.".into()
            )
        );
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }

    #[test]
    fn the_copy_only_creates_and_never_replaces() {
        let (root, outside) = folders();
        let file = outside.join("girar.luau");
        let Incoming::Copy(to) = incoming(&root, "Pista", &file) else {
            panic!("girar.luau is copied");
        };
        copy_in(&root, &file, &to).unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join("Pista/girar.luau")).unwrap(),
            "return { fora = true }\n"
        );
        // The file outside stays, and the one inside is now the project's.
        assert!(file.is_file());
        assert_eq!(
            incoming(&root, "Pista", &file),
            Incoming::Taken("Pista/girar.luau".into())
        );
        assert_eq!(
            incoming(&root, "Pista", &root.join("Pista/girar.luau")),
            Incoming::Inside("Pista/girar.luau".into())
        );
        // A copy over a file that is there fails and leaves it as it was.
        assert!(copy_in(&root, &outside.join("Contagem.luau"), COUNT).is_err());
        assert_eq!(
            std::fs::read_to_string(root.join(COUNT)).unwrap(),
            "return { dentro = true }\n"
        );
        assert!(copy_in(&root, &file, "Pista/girar.luau").is_err());
        // A folder that does not exist is not made by the copy.
        assert!(copy_in(&root, &file, "Menu/girar.luau").is_err());
        assert!(!root.join("Menu").exists());
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }
}
