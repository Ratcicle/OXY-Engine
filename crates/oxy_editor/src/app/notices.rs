//! Bounded UI-only notices. Logging runtime diagnostics never opens a panel.
use super::*;

/// What a notice is about besides a failure, which is what most of them tell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum About {
    #[default]
    Failure,
    /// Something that went well, such as a project organized in folders.
    Done,
    /// A name two files share (see `persistence::shared_names`).
    SharedName,
    /// A file that is not in the project's folder (see `persistence::missing_file`).
    MissingFile,
}
#[derive(Clone)]
struct Notice {
    text: String,
    count: u32,
    about: About,
    persistent: bool,
    unread: bool,
    expires: f64,
    last_seen: f64,
}
impl Notice {
    /// The colour of its mark, on the screen and in Avisos.
    fn color(&self) -> Color32 {
        use crate::theme;
        if self.about == About::Done {
            theme::ACCENT_BRIGHT
        } else if self.persistent {
            theme::ERROR
        } else {
            theme::WARNING
        }
    }
}
/// A toast that only tells: no failure, so it is not logged, not kept in Avisos and not
/// counted as unread. It goes by itself.
#[derive(Clone)]
struct Info {
    text: String,
    expires: f64,
}
/// How the notice of a project that did not open starts.
pub(super) const OPEN_FAILED: &str = "Não foi possível abrir";
/// How long an informative toast stays.
const INFO_SECONDS: f64 = 3.;
#[derive(Default)]
pub(super) struct Notices {
    entries: Vec<Notice>,
    info: Option<Info>,
}
impl Notices {
    fn inform(&mut self, text: String, now: f64) {
        self.info = Some(Info {
            text,
            expires: now + INFO_SECONDS,
        });
    }
    /// Rewrites the informative toast still showing at `now` that starts with `prefix`, so it
    /// never contradicts what changed since; it keeps its time.
    fn revise_info(&mut self, prefix: &str, text: String, now: f64) {
        if let Some(info) = self
            .info
            .as_mut()
            .filter(|info| now < info.expires && info.text.starts_with(prefix))
        {
            info.text = text;
        }
    }
    /// Takes off the screen what starts with `prefix`, notices and toast: the notices stay in
    /// Avisos, read.
    fn retire(&mut self, prefix: &str) {
        for entry in &mut self.entries {
            entry.unread &= !entry.text.starts_with(prefix);
        }
        self.info = self
            .info
            .take()
            .filter(|info| !info.text.starts_with(prefix));
    }
    /// Tells what the notice with this text is about.
    fn mark(&mut self, text: &str, about: About) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.text == text) {
            entry.about = about;
        }
    }
    /// Brings the notices of shared names not read yet up to date with `shared`, the lines that
    /// are true now: one still true of other files, or of fewer, tells them instead, and one of
    /// a name no longer shared leaves the screen and stays in Avisos, read.
    fn follow_shared_names(&mut self, shared: impl FnOnce() -> Vec<String>) {
        let waits = |entry: &Notice| entry.unread && entry.about == About::SharedName;
        if !self.entries.iter().any(waits) {
            return;
        }
        let shared = shared();
        for index in 0..self.entries.len() {
            let entry = &self.entries[index];
            if !waits(entry) || shared.contains(&entry.text) {
                continue;
            }
            // The text up to how many files: the name.
            let name = entry.text.split(" é de ").next().unwrap_or_default();
            let start = format!("{name} é de ");
            let now = shared.iter().find(|line| {
                line.starts_with(&start) && !self.entries.iter().any(|e| e.text == **line)
            });
            match now {
                Some(line) => self.entries[index].text = line.clone(),
                None => self.entries[index].unread = false,
            }
        }
    }
    /// Takes off the screen the notices of missing files not read yet that `missing` says are
    /// no longer so: the file came back, or the asset has another one. They stay in Avisos.
    fn follow_missing_files(&mut self, missing: impl Fn(&str) -> bool) {
        for entry in &mut self.entries {
            if entry.unread && entry.about == About::MissingFile {
                entry.unread = missing(&entry.text);
            }
        }
    }
    /// Takes off the screen what starts with `prefix` and was raised before `now`: the notices
    /// stay in Avisos, read.
    fn retire_before(&mut self, prefix: &str, now: f64) {
        for entry in &mut self.entries {
            entry.unread &= entry.last_seen >= now || !entry.text.starts_with(prefix);
        }
        self.info = self
            .info
            .take()
            .filter(|info| info.expires - INFO_SECONDS >= now || !info.text.starts_with(prefix));
    }
    /// The informative toast shown at `now`, when no notice is.
    fn info_shown(&self, now: f64) -> Option<&Info> {
        self.info
            .as_ref()
            .filter(|info| now < info.expires && self.shown(now).is_none())
    }
    /// Texts of the notices still in the history.
    pub(super) fn texts(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|e| e.text.as_str())
    }
    pub(super) fn unread(&self) -> usize {
        self.entries.iter().filter(|e| e.unread).count()
    }
    /// The notice shown at `now`: the last unread one, a timed one only until it expires.
    fn shown(&self, now: f64) -> Option<usize> {
        self.entries
            .iter()
            .rposition(|e| e.unread && (e.persistent || now < e.expires))
    }
    fn push(&mut self, text: String, persistent: bool, now: f64) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.text == text) {
            if now - entry.last_seen > 1. {
                entry.expires = now + 7.;
            }
            entry.last_seen = now;
            entry.count = entry.count.saturating_add(1);
            entry.about = About::Failure;
            entry.persistent |= persistent;
            entry.unread = true;
            // A held invalid gesture must not renew a toast indefinitely.
        } else {
            self.entries.push(Notice {
                text,
                count: 1,
                about: About::Failure,
                persistent,
                unread: true,
                expires: now + 7.,
                last_seen: now,
            });
            if self.entries.len() > 64 {
                self.entries.remove(0);
            }
        }
    }
}
impl Editor {
    pub(super) fn notice_last(&mut self, persistent: bool) {
        if let Some(text) = self.console.messages.last() {
            let now = raised_at(self.context.input(|i| i.time), self.frame.started);
            self.notices.push(text.clone(), persistent, now);
        }
    }
    /// [`Self::notice_last`] for a notice `about` something in particular.
    pub(super) fn notice_last_about(&mut self, persistent: bool, about: About) {
        self.notice_last(persistent);
        if let Some(text) = self.console.messages.last() {
            self.notices.mark(text, about);
        }
    }
    /// What a warning of the project's files is about.
    pub(super) fn about_file(&self, warning: &str) -> About {
        if persistence::missing_file(&self.state.project, warning).is_some() {
            About::MissingFile
        } else {
            About::Failure
        }
    }
    /// Another project takes the place of the open one: what was told of it leaves the screen.
    /// What this frame told stays, since nobody saw it yet: the save or the discard that let the
    /// project go. So does what OXY told before any project, in the home screen, but for a
    /// project that did not open.
    pub(super) fn leave_notices(&mut self) {
        let now = self.context.input(|i| i.time);
        let about = if self.home.visible { OPEN_FAILED } else { "" };
        self.notices.retire_before(about, now);
    }
    /// Notices not yet seen in the Avisos tab.
    pub(crate) fn unread_notices(&self) -> usize {
        self.notices.unread()
    }
    pub(crate) fn warn(&mut self, text: impl Into<String>) {
        self.log(text);
        self.notice_last(false);
    }
    /// A short toast that only tells something, such as a switch turned on: it stays out of
    /// the Console and the Avisos, and a newer one replaces it.
    pub(crate) fn inform(&mut self, text: impl Into<String>) {
        let now = raised_at(self.context.input(|i| i.time), self.frame.started);
        self.notices.inform(text.into(), now);
    }
    /// Takes off the screen the notices and the toast that start with `prefix`: what they told
    /// of an action is old once the action is made again, and would hide what it tells now.
    pub(crate) fn retire_notices(&mut self, prefix: &str) {
        self.notices.retire(prefix);
    }
    /// Rewrites the informative toast still showing, if it starts with `prefix`, as `text`:
    /// for a value it said that has changed since.
    pub(crate) fn revise_inform(&mut self, prefix: &str, text: impl Into<String>) {
        let now = raised_at(self.context.input(|i| i.time), self.frame.started);
        self.notices.revise_info(prefix, text.into(), now);
    }
    /// What a rename or a deletion of the person's checks the scripts against: the project as
    /// it is before the edit and the scripts of its folder; none without a folder or scripts.
    pub(crate) fn script_names_before(&self) -> Option<(Project, ScriptSources)> {
        let root = self.project_root()?;
        let sources = persistence::load_scripts(&root).ok()?;
        (!sources.files.is_empty()).then(|| (self.state.project.clone(), sources))
    }
    /// Warns in the Console of the names of `kinds` the scripts give with literal texts that the
    /// edit since `before` (see [`Self::script_names_before`]) took away, with the line and the
    /// new name, as an agent's batch tells them: the game would stop those calls.
    pub(crate) fn warn_script_names(
        &mut self,
        before: Option<(Project, ScriptSources)>,
        kinds: &[oxy_core::script::NameKind],
    ) {
        let Some((before, sources)) = before else {
            return;
        };
        let broken =
            oxy_core::script::broken_citations(&before, &self.state.project, &sources, kinds);
        for broken in broken {
            self.warn(broken.warning.to_string());
        }
    }
    /// Notice history, shown in the dock's Avisos tab. Viewing it marks entries as read.
    pub(crate) fn notices_body(&mut self, ui: &mut egui::Ui) {
        if self.notices.entries.is_empty() {
            crate::widgets::hint(
                ui,
                "Nenhum aviso. Operações recusadas e falhas aparecem aqui com o motivo.",
            );
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for entry in self.notices.entries.iter_mut().rev() {
                entry.unread = false;
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(entry.color(), "●");
                    ui.label(&entry.text);
                    if entry.count > 1 {
                        ui.weak(format!("{} ocorrências", entry.count));
                    }
                });
            }
        });
    }
    pub(super) fn notices_ui(&mut self, ctx: &egui::Context) {
        let (now, frame) = ctx.input(|i| (i.time, i.predicted_dt));
        // A relink, a rename, an undo: the files may no longer share the name.
        let project = &self.state.project;
        self.notices
            .follow_shared_names(|| persistence::shared_names(project));
        let files = self.tree_scan.as_ref().map(|tree| &tree.files);
        self.notices.follow_missing_files(|line| {
            persistence::missing_file(project, line).is_some_and(|path| {
                !files.is_some_and(|files| {
                    let mut files = files.iter();
                    files.any(|file| oxy_core::names::same_name(&file.path, path))
                })
            })
        });
        if let Some(info) = self.notices.info_shown(now).cloned() {
            use crate::theme;
            ctx.request_repaint_after(until_expiry(info.expires - now, frame));
            egui::Area::new("operation_info".into())
                .order(egui::Order::Middle)
                .interactable(false)
                .anchor(
                    egui::Align2::RIGHT_BOTTOM,
                    [-12., -(theme::STATUS_HEIGHT + 10.)],
                )
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(theme::BG_RAISED)
                        .stroke(egui::Stroke::new(1., theme::BORDER))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (dot, _) =
                                    ui.allocate_exact_size(Vec2::splat(8.), Sense::hover());
                                ui.painter()
                                    .circle_filled(dot.center(), 4., theme::ACCENT_BRIGHT);
                                ui.label(
                                    egui::RichText::new(&info.text)
                                        .size(12.5)
                                        .color(theme::TEXT),
                                );
                            });
                        });
                });
        } else if self
            .notices
            .info
            .as_ref()
            .is_some_and(|info| now >= info.expires)
        {
            self.notices.info = None;
        }
        if let Some(index) = self.notices.shown(now) {
            let entry = self.notices.entries[index].clone();
            if !entry.persistent {
                ctx.request_repaint_after(until_expiry(entry.expires - now, frame));
            }
            {
                use crate::theme;
                // Keep the buttons registered on both press and release. Omitting the area
                // while a pointer is down prevents Dismiss/Details from receiving a click.
                egui::Area::new("operation_notice".into())
                    // Above the scene, below modal dialogs and their input-blocking backdrop.
                    // A long notice must never cover Cancel/Apply in a small scaled window,
                    // nor the status bar: it sits just above it.
                    .order(egui::Order::Middle)
                    .anchor(
                        egui::Align2::RIGHT_BOTTOM,
                        [-12., -(theme::STATUS_HEIGHT + 10.)],
                    )
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(theme::BG_RAISED)
                            .stroke(egui::Stroke::new(1., theme::BORDER))
                            .corner_radius(8)
                            .inner_margin(egui::Margin::same(10))
                            .shadow(egui::epaint::Shadow {
                                offset: [0, 6],
                                blur: 20,
                                spread: 0,
                                color: egui::Color32::from_black_alpha(110),
                            })
                            .show(ui, |ui| {
                                let width = (ctx.content_rect().width() - 40.).clamp(100., 340.);
                                ui.set_max_width(width);
                                ui.horizontal_top(|ui| {
                                    let (icon, _) =
                                        ui.allocate_exact_size(Vec2::splat(16.), Sense::hover());
                                    if entry.about == About::Done {
                                        // The dot of the informative toast.
                                        let dot = icon.center();
                                        ui.painter().circle_filled(dot, 4., entry.color());
                                    } else {
                                        crate::widgets::warning_icon(ui, icon, entry.color());
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&entry.text)
                                                .size(12.5)
                                                .color(theme::TEXT),
                                        )
                                        .wrap(),
                                    );
                                });
                                ui.add_space(4.);
                                ui.horizontal(|ui| {
                                    if entry.count > 1 {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} ocorrências",
                                                entry.count
                                            ))
                                            .size(11.5)
                                            .color(theme::TEXT_MUTED),
                                        );
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.button("Ver detalhes").clicked() {
                                                self.show_dock(DockTab::Notices);
                                                self.notices.entries[index].unread = false;
                                            }
                                            if ui
                                                .add(egui::Button::new("Dispensar").frame(false))
                                                .clicked()
                                            {
                                                self.notices.entries[index].unread = false;
                                            }
                                        },
                                    );
                                });
                            });
                    });
            }
        }
    }
}
/// The egui time of a notice raised now in the frame whose time is `time`, taken when it
/// `started`: a file dialog or a project loading earlier in the frame (Abrir projeto…) must not
/// take a timed notice's seconds.
fn raised_at(time: f64, started: Instant) -> f64 {
    time + started.elapsed().as_secs_f64()
}
/// The wait for the frame that takes away a timed notice `remaining` seconds from its expiry.
/// egui brings a timed repaint one predicted frame (`frame`) early; asked for the expiry
/// itself, the last frame before it would be drawn again and again until it passes.
pub(crate) fn until_expiry(remaining: f64, frame: f32) -> std::time::Duration {
    std::time::Duration::from_secs_f64(remaining.max(0.01) + f64::from(frame.max(0.)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notices_group_expire_and_bound_retention() {
        let mut notices = Notices::default();
        for i in 0..100 {
            notices.push("Recusada".into(), false, i as f64);
        }
        assert_eq!(notices.entries.len(), 1);
        assert_eq!(notices.entries[0].count, 100);
        assert_eq!(notices.entries[0].expires, 7.);
        notices.push("Falha ao salvar".into(), true, 200.);
        assert!(notices.entries[1].persistent);
        for i in 0..80 {
            notices.push(format!("Aviso {i}"), false, 300.);
        }
        assert_eq!(notices.entries.len(), 64);
    }

    /// A toast that only tells (the switch of the edição proporcional) is not a failure: it is
    /// not kept in Avisos, not counted as unread, goes by itself, and gives way to a notice.
    #[test]
    fn an_informative_toast_stays_out_of_the_history() {
        let mut notices = Notices::default();
        for i in 0..5 {
            notices.inform(format!("Edição proporcional ligada · raio 0,{i}0 m"), 10.);
        }
        assert_eq!(notices.unread(), 0);
        assert_eq!(notices.texts().count(), 0);
        assert_eq!(
            notices.info_shown(12.).map(|info| info.text.as_str()),
            Some("Edição proporcional ligada · raio 0,40 m")
        );
        assert!(notices.info_shown(10. + INFO_SECONDS + 0.1).is_none());
        notices.inform("Edição proporcional desligada".into(), 20.);
        notices.push("Recusada".into(), false, 20.5);
        assert!(notices.info_shown(21.).is_none());
        assert_eq!(notices.unread(), 1);
    }

    /// A timed notice wakes the editor once, at its expiry: egui's repaint comes no earlier, so
    /// the frames before it are not drawn back to back until the expiry passes.
    #[test]
    fn a_timed_notice_wakes_the_editor_at_its_expiry() {
        let ctx = egui::Context::default();
        let frame = 1. / 60.;
        let delay = |remaining: Option<f64>| {
            let input = egui::RawInput {
                predicted_dt: frame,
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                if let Some(remaining) = remaining {
                    ctx.request_repaint_after(until_expiry(remaining, frame));
                }
            });
            output.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        // The first frames settle.
        assert!((0..8).any(|_| delay(None) == std::time::Duration::MAX));
        for remaining in [6.5, 0.5, 0.004] {
            let after = delay(Some(remaining)).as_secs_f64();
            assert!(after >= remaining.max(0.01) - 1e-6, "{remaining}: {after}");
        }
    }

    /// Opening a project of the old layout tells what its first save will do in a notice that
    /// goes away by itself, as the other timed notices, while the Library's banner keeps saying
    /// it; why a project stays in the old layout waits to be dismissed. Both stay in Avisos.
    #[test]
    fn the_old_layout_notice_goes_by_itself_unless_the_project_stays_old() {
        let root = std::env::temp_dir().join(format!("oxy-editor-old-layout-{}", new_id()));
        std::fs::create_dir_all(&root).unwrap();
        let project = editing::blank_project("Antigo", SceneKind::TwoD).unwrap();
        for (file, stays) in [(persistence::PROJECT_FILE, false), ("meu.json", true)] {
            let told = conversion::preview(&root.join(file), &project);
            assert!(told.text.contains("formato antigo"), "{told:?}");
            assert_eq!(told.informational, !stays, "{told:?}");
            let mut notices = Notices::default();
            // As opening the project raises it.
            notices.push(told.text, !told.informational, 10.);
            assert_eq!(notices.shown(16.9), Some(0));
            assert_eq!(notices.shown(17.1), stays.then_some(0), "{file}");
            assert_eq!(notices.unread(), 1);
            assert_eq!(notices.texts().count(), 1);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// What an agent's write that organized the project in folders did is told when the project
    /// opens, under the Agente mark, in a notice that goes away by itself; it stays in Avisos.
    /// When the agent's save goes through the editor, its note goes by itself too, while what
    /// the save warns of waits; a person's save raises every line as before.
    #[test]
    fn the_agents_note_goes_by_itself() {
        let root = std::env::temp_dir().join(format!("oxy-editor-agent-note-{}", new_id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join(persistence::PROJECT_FILE);
        let mut project = editing::blank_project("Antigo", SceneKind::TwoD).unwrap();
        project.layout = Layout::Legacy;
        persistence::save_project(&file, &project).unwrap();
        let mut done = conversion::convert(
            &file,
            &project,
            None,
            &mut persistence::KnownFiles::default(),
            conversion::Who::Agent,
        )
        .unwrap();
        // Opening: as `open_project` raises the note.
        let opened = agent_note_notices(&root);
        assert_eq!(opened.len(), 1, "{opened:?}");
        let mut notices = Notices::default();
        for (line, stays) in &opened {
            notices.push(line.clone(), *stays, 10.);
        }
        assert_eq!(notices.shown(16.9), Some(0));
        assert_eq!(notices.shown(17.1), None);
        assert_eq!(notices.unread(), 1);
        assert_eq!(notices.texts().collect::<Vec<_>>(), [opened[0].0.as_str()]);
        // A failure raised with it still waits to be dismissed.
        notices.push("Falha ao salvar".into(), true, 10.);
        assert_eq!(notices.shown(17.1), Some(1));
        let _ = std::fs::remove_dir_all(&root);

        // Saving: as the save loop raises the lines, the agent's note first.
        done.notes.push("Um nome foi ajustado.".into());
        done.warnings.push("Um aviso do salvamento.".into());
        let told: Vec<String> = done.lines().cloned().collect();
        let raised = |agent_lines: usize| {
            let mut sizes = SizesTold::default();
            told.iter()
                .enumerate()
                .map(|(index, line)| told_notice(index, agent_lines, line, &[], &mut sizes))
                .collect::<Vec<_>>()
        };
        assert_eq!(done.note_lines(), 2);
        let agents = raised(done.note_lines());
        assert_eq!(agents, [Some(false), Some(false), Some(true)]);
        let mut notices = Notices::default();
        for (line, raised) in told.iter().zip(&agents) {
            notices.push(line.clone(), raised.unwrap(), 10.);
        }
        assert_eq!(notices.shown(17.1), Some(2), "the warning waits");
        notices.entries[2].unread = false;
        assert_eq!(notices.shown(17.1), None, "the note went by itself");
        assert_eq!(notices.texts().count(), 3);
        // A person's save: every line waits.
        assert_eq!(raised(0), [Some(true); 3]);
    }

    /// A file near the limit is told in the Console on every save, but in a notice only when it
    /// is news: the first time this session, or once it grew a step past the size last told.
    #[test]
    fn a_files_size_raises_a_notice_only_when_it_is_news() {
        let half = persistence::DOCUMENT_LIMIT / 2;
        let size = |bytes: u64| persistence::ToldSize {
            file: persistence::PROJECT_FILE.into(),
            bytes,
            line: format!("O arquivo do projeto ficou com {bytes} bytes"),
        };
        let mut told = SizesTold::default();
        let mut save = |bytes: u64| {
            let sizes = [size(bytes)];
            let lines = ["Outro aviso".to_owned(), sizes[0].line.clone()];
            lines
                .iter()
                .enumerate()
                .map(|(index, line)| told_notice(index, 0, line, &sizes, &mut told))
                .collect::<Vec<_>>()
        };
        assert_eq!(save(half), [Some(true), Some(true)], "the first time");
        assert_eq!(
            save(half),
            [Some(true), None],
            "the same size: only the Console"
        );
        assert_eq!(
            save(half + 1_048_576),
            [Some(true), None],
            "grew less than a step"
        );
        assert_eq!(
            save(half + persistence::NEWS_STEP),
            [Some(true), Some(true)],
            "grew a step"
        );
        assert_eq!(save(half + persistence::NEWS_STEP + 1), [Some(true), None]);
    }

    /// A notice raised after a file dialog held the frame (Abrir projeto…, then the old layout's
    /// notice) counts its seconds from when it is raised, not from when the frame started: the
    /// next frame still shows it, for the whole 7 s.
    #[test]
    fn a_notice_raised_late_in_a_frame_keeps_its_seconds() {
        let held = std::time::Duration::from_secs(9);
        let Some(started) = Instant::now().checked_sub(held) else {
            return;
        };
        let now = raised_at(10., started);
        assert!(now >= 19., "{now}");
        let mut notices = Notices::default();
        notices.push("Formato antigo".into(), false, now);
        // The frame after the dialog.
        assert_eq!(notices.shown(19.02), Some(0));
        assert_eq!(notices.shown(now + 6.9), Some(0));
        assert_eq!(notices.shown(now + 7.1), None);
    }

    /// What went well waits as any notice of a person's save, with the mark of what only tells.
    #[test]
    fn a_notice_of_something_done_is_no_error() {
        let mut notices = Notices::default();
        notices.push("Projeto organizado".into(), true, 10.);
        notices.mark("Projeto organizado", About::Done);
        notices.push("Falha ao salvar".into(), true, 10.);
        let colors: Vec<Color32> = notices.entries.iter().map(Notice::color).collect();
        assert_eq!(colors, [crate::theme::ACCENT_BRIGHT, crate::theme::ERROR]);
        assert_eq!(notices.unread(), 2);
        notices.entries[1].unread = false;
        assert_eq!(notices.shown(1000.), Some(0));
    }

    /// The notice of a name two files share goes once they do not, and tells the files of now
    /// while they do.
    #[test]
    fn a_notice_of_a_shared_name_goes_with_it() {
        let mut project = editing::blank_project("Nomes", SceneKind::TwoD).unwrap();
        for path in ["Largada.wav", "Pista/Largada.wav", "Sons/Largada.wav"] {
            project.assets.push(Asset {
                id: new_id(),
                name: "Largada".into(),
                path: path.into(),
                kind: AssetKind::Audio,
                model: None,
            });
        }
        let mut notices = Notices::default();
        let [line] = &persistence::shared_names(&project)[..] else {
            panic!("one name");
        };
        notices.push(line.clone(), true, 10.);
        notices.mark(line, About::SharedName);
        notices.push("Falha ao salvar".into(), true, 10.);
        notices.follow_shared_names(|| persistence::shared_names(&project));
        assert_eq!(notices.unread(), 2, "still true");
        assert!(notices.entries[0].text.contains("3 sons"));
        project.assets.remove(0);
        notices.follow_shared_names(|| persistence::shared_names(&project));
        assert_eq!(notices.unread(), 2, "true of two");
        assert!(notices.entries[0].text.contains("2 sons"));
        project.assets.last_mut().unwrap().name = "Chegada".into();
        notices.follow_shared_names(|| persistence::shared_names(&project));
        assert_eq!(notices.unread(), 1);
        assert_eq!(notices.texts().count(), 2, "it stays in Avisos");
        assert_eq!(notices.shown(1000.), Some(1));
        notices.follow_shared_names(|| panic!("nothing to look up"));
    }

    /// Another project leaves what was told of the one before in Avisos, but not what the frame
    /// that opened it told; the same project opened again, or a screen with no project yet,
    /// keeps its notices.
    #[test]
    fn another_project_drops_the_notices_of_the_last() {
        use super::super::headless::Headless;
        let root = std::env::temp_dir().join(format!("oxy-editor-notices-{}", new_id()));
        let [one, two] = ["um", "dois"].map(|name| {
            let mut project = editing::blank_project(name, SceneKind::TwoD).unwrap();
            project.layout = Layout::Tree;
            let file = root.join(name).join(persistence::PROJECT_FILE);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            persistence::save_project(&file, &project).unwrap();
            file
        });
        let mut h = Headless::new(Project::new("Vazio"), Default::default(), None);
        h.editor.home.visible = true;
        let shown = |h: &Headless, text: &str| {
            let mut entries = h.editor.notices.entries.iter();
            entries.any(|e| e.unread && e.text.starts_with(text))
        };
        h.frame(Vec::new());
        h.editor.warn("Preferências ilegíveis");
        h.editor
            .open(root.join("nenhum").join(persistence::PROJECT_FILE));
        let failed = h.editor.console.messages.last().unwrap().clone();
        assert_eq!(failed.matches(OPEN_FAILED).count(), 1, "{failed}");
        assert!(failed.starts_with("Não foi possível abrir "), "{failed}");
        assert!(shown(&h, OPEN_FAILED));
        h.frame(Vec::new());
        h.editor.open(one.clone());
        assert!(!h.editor.home.visible);
        assert!(shown(&h, "Preferências") && !shown(&h, OPEN_FAILED));
        h.editor.warn("Aviso do um");
        h.frame(Vec::new());
        h.frame(Vec::new());
        h.editor.open(one);
        assert!(shown(&h, "Aviso do um"), "the same project");
        h.frame(Vec::new());
        h.editor.warn("Descartar: um arquivo ficou");
        h.editor.open(two);
        assert!(!shown(&h, "Aviso do um") && !shown(&h, "Preferências"));
        assert!(shown(&h, "Descartar"), "told in this frame");
        assert!(h.notices().any(|text| text == "Aviso do um"), "in Avisos");
        h.frame(Vec::new());
        h.frame(Vec::new());
        h.go_home();
        h.frame(Vec::new());
        assert!(!shown(&h, "Descartar"));
        drop(h);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The notice of a file missing from the folder goes when the asset gets another file, and
    /// when the file comes back.
    #[test]
    fn a_notice_of_a_missing_file_goes_with_it() {
        use super::super::headless::Headless;
        for relinked in [true, false] {
            let root = std::env::temp_dir().join(format!("oxy-editor-missing-{}", new_id()));
            std::fs::create_dir_all(root.join("Pista")).unwrap();
            let mut wav = Vec::new();
            let spec = hound::WavSpec {
                channels: 1,
                sample_rate: 8000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut writer = hound::WavWriter::new(std::io::Cursor::new(&mut wav), spec).unwrap();
            writer.write_sample(0i16).unwrap();
            writer.finalize().unwrap();
            let [here, there] = ["Pista/Largada.wav", "Largada.wav"].map(|path| root.join(path));
            std::fs::write(&here, &wav).unwrap();
            let mut project = editing::blank_project("Som", SceneKind::TwoD).unwrap();
            project.layout = Layout::Tree;
            project.assets.push(Asset {
                id: "largada".into(),
                name: "Largada".into(),
                path: "Pista/Largada.wav".into(),
                kind: AssetKind::Audio,
                model: None,
            });
            let file = root.join(persistence::PROJECT_FILE);
            persistence::save_project(&file, &project).unwrap();
            let mut h = Headless::new(Project::new("Vazio"), Default::default(), None);
            h.editor.open(file);
            h.frame(Vec::new());
            std::fs::remove_file(&here).unwrap();
            std::fs::write(&there, &wav).unwrap();
            h.editor.scan_project();
            let waits = |h: &Headless| {
                let mut entries = h.editor.notices.entries.iter();
                entries.any(|e| e.unread && e.text.contains("não está mais na pasta"))
            };
            for _ in 0..3 {
                h.frame(Vec::new());
            }
            assert!(waits(&h), "{:?}", h.editor.console.messages);
            if relinked {
                h.relink("largada", "Largada.wav");
            } else {
                std::fs::write(&here, &wav).unwrap();
                h.editor.scan_project();
            }
            h.frame(Vec::new());
            assert!(!waits(&h), "{relinked}");
            assert!(
                h.notices()
                    .any(|text| text.contains("não está mais na pasta"))
            );
            drop(h);
            std::fs::remove_dir_all(&root).unwrap();
        }
    }
}
