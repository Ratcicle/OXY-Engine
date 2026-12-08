//! The lanes of the timeline: the ruler, the events and a track for each piece of the model,
//! under the zoom of [`super::view`]. Keys are selected by click and box and dragged or
//! stretched together; what a drag does is worked out again each frame from the clip as it was
//! when it began, so a refused landing keeps the last good one.
use super::keys_menu::{self, KeyOp};
use super::selection::{self, Handle, Join, Row};
use super::view::{self, Mapping};
use super::{hierarchy_depth, track_indent};
use crate::{
    app::Editor,
    icons::{self, Icon},
    theme,
};
use egui::{Color32, Pos2, Rangef, Rect, Sense, Vec2};
use oxy_core::{
    animation::{
        Clip, Snap,
        keys::{KeySelection, move_keys, scale_keys},
    },
    document::Entity,
};

/// The step names of the two drags that change the clip.
const MOVE_STEP: &str = "Mover quadros";
const STRETCH_STEP: &str = "Esticar quadros";
/// How close to an edge of the lanes a box scrolls the view, and how fast (lanes a second).
const EDGE: f32 = 18.;
const EDGE_SPEED: f32 = 1.5;
/// The height of the scroll bar under the lanes.
const BAR: f32 = 8.;
/// The room kept clear of ruler labels around the cursor's chip.
const CHIP_MARGIN: f32 = 4.;

/// A press on the timeline being dragged.
#[derive(Clone, Debug)]
pub(crate) enum Gesture {
    /// The selected keys follow the pointer; `anchor` is the time of the key grabbed.
    Move {
        start: Clip,
        selection: KeySelection,
        anchor: f32,
        origin: f32,
    },
    /// A handle of the selection's span stretches it around its other end.
    Stretch {
        start: Clip,
        selection: KeySelection,
        handle: Handle,
        span: (f32, f32),
        factor: f32,
    },
    /// A box from where the press was (its time and height) to the pointer.
    Box {
        origin: (f32, f32),
        join: Join,
        base: KeySelection,
    },
    /// The middle button pans the lanes.
    Pan,
}

/// What a frame of the timeline found, for the gestures and the box.
struct Frame {
    mapping: Mapping,
    lanes: Rangef,
    rows: Vec<Row>,
    /// The ruler, the events and every track, without the names.
    area: Rect,
}

impl Editor {
    pub(super) fn animation_timeline(&mut self, ui: &mut egui::Ui, clip: &mut Clip) {
        let Some(owner) = self.studio.owner.clone() else {
            return;
        };
        let name_width = (ui.available_width() * 0.32).clamp(120.0, 196.0);
        let scope = self.scene().descendants(&owner);
        let ids: Vec<_> = oxy_core::editing::hierarchy_order(self.scene())
            .into_iter()
            .filter(|id| scope.contains(id))
            .collect();
        let entities: Vec<_> = ids
            .iter()
            .filter_map(|id| self.scene().entity(id).cloned())
            .collect();
        let zoomed = self.studio.animation.view.zoomed();
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("animation_tracks")
            // The default 64-point minimum can exceed the remaining compact timeline.
            // Let the scroll viewport use its actual height so its last row is reachable.
            .min_scrolled_height(0.0)
            .auto_shrink([false, false]);
        if zoomed {
            scroll = scroll.max_height((ui.available_height() - BAR - 6.).max(20.));
        }
        if let Some(offset) = self.studio.animation.scroll_y.1.take() {
            scroll = scroll.vertical_scroll_offset(offset.max(0.));
        }
        let menu = self.menu_state(clip);
        let mut op = None;
        let output = scroll.show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let mut rows = Vec::new();
            let ruler = self.ruler(ui, clip, name_width);
            let lanes = ruler.x_range();
            // The clip or the lanes may have changed under a zoomed view since last frame.
            self.studio.animation.view.settle(lanes, clip.duration);
            let mapping = self.studio.animation.view.mapping(lanes, clip.duration);
            self.ruler_marks(ui, clip, ruler, &mapping);
            if let Some(chosen) = self.events_lane(ui, clip, name_width, &mapping, &mut rows, menu)
            {
                op = Some(chosen);
            }
            let mut last = ruler.bottom();
            for entity in &entities {
                let expanded = self.studio.animation.expanded.contains(&entity.id);
                let depth = hierarchy_depth(self.scene(), &owner, &entity.id);
                let row = ui
                    .horizontal(|ui| {
                        self.track_name(ui, entity, depth, expanded, name_width);
                        let rect = self.lane(ui, clip, &mapping, 28.0, Some(entity), menu, &mut op);
                        if self.selected.as_ref() == Some(&entity.id) {
                            ui.painter().rect_filled(rect, 0.0, theme::ACCENT_FILL);
                        }
                        self.key_lane(ui, clip, entity, rect, &mapping, "pose", menu, &mut op);
                        if let Some(time) = self.studio.animation.draft_time
                            && self.studio.animation.drafts.contains_key(&entity.id)
                            && mapping.shows(time, 6.)
                        {
                            draw_diamond_outline(
                                ui.painter(),
                                Pos2::new(mapping.x(time), rect.center().y),
                            );
                        }
                        rect
                    })
                    .inner;
                rows.push(Row {
                    y: row.y_range(),
                    target: Some(entity.id.clone()),
                });
                last = row.bottom();
                if expanded {
                    for (channel, color) in [
                        ("Posição", Color32::from_rgb(135, 203, 223)),
                        ("Rotação", Color32::from_rgb(203, 158, 222)),
                        ("Escala", Color32::from_rgb(154, 207, 150)),
                    ] {
                        let row = ui
                            .horizontal(|ui| {
                                let (name, _) = ui.allocate_exact_size(
                                    Vec2::new(name_width, 22.0),
                                    Sense::hover(),
                                );
                                let x = name.left() + 30.0 + track_indent(depth, name_width);
                                ui.painter().rect_filled(
                                    Rect::from_center_size(
                                        Pos2::new(x, name.center().y),
                                        Vec2::splat(7.0),
                                    ),
                                    2.0,
                                    color,
                                );
                                ui.painter().text(
                                    Pos2::new(x + 10.0, name.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    channel,
                                    egui::FontId::proportional(12.0),
                                    theme::TEXT_MUTED,
                                );
                                let rect = self.lane(
                                    ui,
                                    clip,
                                    &mapping,
                                    22.0,
                                    Some(entity),
                                    menu,
                                    &mut op,
                                );
                                self.key_lane(
                                    ui, clip, entity, rect, &mapping, channel, menu, &mut op,
                                );
                                rect
                            })
                            .inner;
                        // A channel's row is its track's.
                        rows.push(Row {
                            y: row.y_range(),
                            target: Some(entity.id.clone()),
                        });
                        last = row.bottom();
                    }
                }
            }
            let area = Rect::from_x_y_ranges(lanes, Rangef::new(ruler.top(), last));
            let frame = Frame {
                mapping,
                lanes,
                rows,
                area,
            };
            self.timeline_gestures(ui, clip, &owner, &frame);
            self.draw_cursor(ui, &frame, ruler);
            frame
        });
        self.studio.animation.scroll_y.0 = output.state.offset.y;
        let frame = output.inner;
        self.studio.animation.lanes = Some(frame.lanes);
        self.timeline_view_input(ui, clip, &frame);
        if self.studio.animation.view.zoomed() {
            self.scroll_bar(ui, clip, &frame);
        }
        if let Some(op) = op {
            self.studio.animation.queued.push(op);
        }
        if !ui.input(|input| input.pointer.primary_down()) {
            for track in &mut clip.tracks {
                track.keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
            }
        }
    }
    /// The ruler: a click or a drag moves the cursor. Answers its rect.
    fn ruler(&mut self, ui: &mut egui::Ui, clip: &Clip, name_width: f32) -> Rect {
        ui.horizontal(|ui| {
            let (name, _) = ui.allocate_exact_size(Vec2::new(name_width, 26.0), Sense::hover());
            ui.painter().text(
                Pos2::new(name.left() + 10.0, name.center().y),
                egui::Align2::LEFT_CENTER,
                "Tempo (s)",
                egui::FontId::proportional(11.5),
                theme::TEXT_MUTED,
            );
            let (rect, response) = ui.allocate_exact_size(
                Vec2::new((ui.available_width() - 12.0).max(10.0), 26.0),
                Sense::click_and_drag(),
            );
            icons::register_qa(ui, "Régua do tempo", rect);
            let mapping = self
                .studio
                .animation
                .view
                .mapping(rect.x_range(), clip.duration);
            let free = self.studio.animation.drafts.is_empty();
            if free
                && self.studio.animation.gesture.is_none()
                && (response.clicked() || response.dragged_by(egui::PointerButton::Primary))
                && let Some(pointer) = response.interact_pointer_pos()
            {
                self.studio.animation.time = mapping.time(pointer.x);
                self.studio.animation.preview = true;
                self.studio.playing = false;
            }
            rect
        })
        .inner
    }
    /// The ticks and labels of the ruler, and the span of the selection with its handles.
    fn ruler_marks(&mut self, ui: &mut egui::Ui, clip: &Clip, rect: Rect, mapping: &Mapping) {
        let painter = ui.painter_at(rect.expand2(Vec2::new(24., 0.)));
        let (first, last) = mapping.visible();
        let pps = mapping.pps();
        if view::frame_ticks(pps) {
            for frame in view::label_times(first, last, 1. / 60., clip.duration) {
                let x = mapping.x(frame);
                painter.line_segment(
                    [
                        Pos2::new(x, rect.bottom() - 3.0),
                        Pos2::new(x, rect.bottom()),
                    ],
                    egui::Stroke::new(1.0, Color32::from_gray(62)),
                );
            }
        }
        let step = view::label_step(pps);
        // The cursor's time, and the stretch's percentage beside it, are drawn over the ruler
        // later: the labels under either stay out.
        let cursor = self.studio.animation.time;
        let chip = mapping.shows(cursor, 0.).then(|| {
            let chip = cursor_chip(mapping.x(cursor), rect.top());
            match self.stretch_percent() {
                Some(text) => {
                    let size = painter
                        .layout_no_wrap(text, egui::FontId::monospace(10.5), theme::KEY_SPAN)
                        .size();
                    chip.union(stretch_rect(chip, size))
                }
                None => chip,
            }
        });
        for time in view::label_times(first, last, view::tick_step(step), clip.duration) {
            let x = mapping.x(time);
            let major = ((time / step).round() * step - time).abs() < 1e-4;
            painter.line_segment(
                [
                    Pos2::new(x, rect.bottom() - if major { 7.0 } else { 4.0 }),
                    Pos2::new(x, rect.bottom()),
                ],
                egui::Stroke::new(1.0, Color32::from_gray(if major { 92 } else { 66 })),
            );
            if major {
                let color = Color32::from_gray(150);
                let text = painter.layout_no_wrap(
                    view::label(time, step),
                    egui::FontId::monospace(10.5),
                    color,
                );
                let at = Rect::from_center_size(Pos2::new(x, rect.top() + 8.0), text.size());
                if !under_chip(at, chip) {
                    painter.galley(at.min, text, color);
                }
            }
        }
        painter.hline(
            rect.x_range(),
            rect.bottom(),
            egui::Stroke::new(1.0, theme::BORDER),
        );
        // The span of two keys or more, with a handle at each end that stretches it.
        let selection = self.studio.animation.selection.clone();
        let span = selection.span(clip);
        if !selection::stretchable(&selection, span) || !self.studio.animation.drafts.is_empty() {
            return;
        }
        let (a, b) = span.unwrap();
        let (left, right) = (mapping.x(a), mapping.x(b));
        painter.rect_filled(
            Rect::from_min_max(
                Pos2::new(left, rect.bottom() - 8.),
                Pos2::new(right, rect.bottom() - 4.),
            ),
            2.,
            theme::KEY_SPAN.gamma_multiply(0.55),
        );
        for (handle, x) in [(Handle::Start, left), (Handle::End, right)] {
            let knob = Rect::from_center_size(Pos2::new(x, rect.bottom() - 6.), Vec2::splat(10.));
            let reach = knob.expand(3.);
            icons::register_qa(ui, handle.label(), reach);
            let response = ui
                .interact(
                    reach,
                    ui.id().with(("stretch", handle.label())),
                    Sense::drag(),
                )
                .on_hover_text("Arraste para esticar ou encolher os quadros selecionados.");
            painter.rect_filled(
                knob,
                2.,
                if response.hovered() {
                    theme::HIGHLIGHT
                } else {
                    theme::KEY_SPAN
                },
            );
            if response.drag_started_by(egui::PointerButton::Primary) {
                self.begin_gesture_step(STRETCH_STEP);
                self.studio.animation.gesture_message.clear();
                self.studio.animation.gesture = Some(Gesture::Stretch {
                    start: clip.clone(),
                    selection: selection.clone(),
                    handle,
                    span: (a, b),
                    factor: 1.,
                });
            }
        }
    }
    /// The lane of the events, with its flags. Answers what its menus asked.
    fn events_lane(
        &mut self,
        ui: &mut egui::Ui,
        clip: &Clip,
        name_width: f32,
        mapping: &Mapping,
        rows: &mut Vec<Row>,
        menu: keys_menu::MenuState,
    ) -> Option<KeyOp> {
        let mut op = None;
        let row = ui
            .horizontal(|ui| {
                let (name, _) = ui.allocate_exact_size(Vec2::new(name_width, 28.0), Sense::hover());
                icons::paint(
                    ui,
                    Rect::from_center_size(
                        Pos2::new(name.left() + 16.0, name.center().y),
                        Vec2::splat(13.0),
                    ),
                    Icon::Flag,
                    theme::HIGHLIGHT,
                );
                ui.painter().text(
                    Pos2::new(name.left() + 30.0, name.center().y),
                    egui::Align2::LEFT_CENTER,
                    "Eventos",
                    egui::FontId::proportional(12.5),
                    Color32::from_rgb(232, 210, 160),
                );
                let add = Rect::from_center_size(
                    Pos2::new(name.right() - 16.0, name.center().y),
                    Vec2::splat(22.0),
                );
                let response = ui
                    .interact(add, ui.id().with("animation_event_add"), Sense::click())
                    .on_hover_text("Adiciona um evento no cursor.");
                icons::register_qa(ui, "+ Evento no cursor", add);
                if response.hovered() {
                    ui.painter().rect_filled(add, 4.0, theme::BG_HEADER);
                }
                icons::paint(ui, add.shrink(5.0), Icon::Plus, theme::TEXT_MUTED);
                if response.clicked() && self.studio.animation.drafts.is_empty() {
                    op = Some(KeyOp::AddEvent);
                }
                let rect = self.lane(ui, clip, mapping, 28.0, None, menu, &mut op);
                let free = self.studio.animation.drafts.is_empty();
                let painter = ui.painter_at(rect.expand2(Vec2::new(4., 0.)));
                for (index, event) in clip.events.iter().enumerate() {
                    if !mapping.shows(event.time, 4.) {
                        continue;
                    }
                    let x = mapping.x(event.time);
                    let selected = self
                        .studio
                        .animation
                        .selection
                        .contains_event(event.time, &event.name);
                    draw_flag(
                        &painter,
                        Pos2::new(x, rect.center().y),
                        &event.name,
                        selected,
                    );
                    let reach = Rect::from_center_size(
                        Pos2::new(x + 4.0, rect.center().y),
                        Vec2::new(18.0, 22.0),
                    );
                    icons::register_qa(
                        ui,
                        &format!("Evento {} {:.2}", event.name, event.time),
                        reach,
                    );
                    let response = ui
                        .interact(
                            reach,
                            ui.id()
                                .with(("animation_event", index, event.time.to_bits())),
                            if free {
                                Sense::click_and_drag()
                            } else {
                                Sense::hover()
                            },
                        )
                        .on_hover_text(format!("{} · {:.3} s", event.name, event.time));
                    let one = KeySelection::event(event.time, &event.name);
                    if let Some(chosen) = self
                        .press_on_mark(ui, &response, &one, event.time, None, clip, mapping, menu)
                    {
                        op = Some(chosen);
                    }
                }
                rect
            })
            .inner;
        rows.push(Row {
            y: row.y_range(),
            target: None,
        });
        op
    }
    /// One lane's background: a click moves the cursor and lets go of the selection, a drag
    /// from it draws a box, and its menu pastes there or selects everything.
    #[allow(clippy::too_many_arguments)]
    fn lane(
        &mut self,
        ui: &mut egui::Ui,
        clip: &Clip,
        mapping: &Mapping,
        height: f32,
        entity: Option<&Entity>,
        menu: keys_menu::MenuState,
        op: &mut Option<KeyOp>,
    ) -> Rect {
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new((ui.available_width() - 12.0).max(10.0), height),
            Sense::click_and_drag(),
        );
        if height > 24. {
            let name = entity.map_or("Eventos", |e| e.name.as_str());
            icons::register_qa(ui, &format!("Trilha {name}"), rect);
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect.shrink2(Vec2::new(0.0, 1.0)), 0.0, theme::BG_BASE);
        let step = view::label_step(mapping.pps());
        let (first, last) = mapping.visible();
        for time in view::label_times(first, last, step, clip.duration) {
            let x = mapping.x(time);
            painter.line_segment(
                [
                    Pos2::new(x, rect.top() + 1.0),
                    Pos2::new(x, rect.bottom() - 1.0),
                ],
                egui::Stroke::new(1.0, Color32::from_rgb(46, 46, 50)),
            );
        }
        let free = self.studio.animation.drafts.is_empty();
        let modifiers = ui.input(|i| i.modifiers);
        if response.clicked()
            && free
            && let Some(pointer) = response.interact_pointer_pos()
        {
            self.studio.animation.time = mapping.time(pointer.x);
            self.studio.animation.preview = true;
            self.studio.playing = false;
            if Join::of(modifiers) == Join::Replace {
                self.studio.animation.selection = KeySelection::default();
            }
        }
        if response.drag_started_by(egui::PointerButton::Primary)
            && free
            && let Some(press) = ui.input(|i| i.pointer.press_origin())
        {
            self.studio.animation.gesture = Some(Gesture::Box {
                origin: (mapping.raw_time(press.x), press.y),
                join: Join::of(modifiers),
                base: self.studio.animation.selection.clone(),
            });
        }
        if response.drag_started_by(egui::PointerButton::Middle) {
            self.studio.animation.gesture = Some(Gesture::Pan);
        }
        // The instant right-clicked, kept while its menu stays open: on the frame an entry is
        // clicked the lane holds no pointer position any more.
        if response.secondary_clicked()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            self.studio.animation.menu_at = Some(mapping.time(pointer.x));
        }
        let at = self
            .studio
            .animation
            .menu_at
            .unwrap_or(self.studio.animation.time)
            .clamp(0., clip.duration);
        let onto = entity.map(|e| e.id.clone());
        response.context_menu(|ui| {
            if let Some(chosen) = keys_menu::lane_menu(ui, menu, at, onto.clone()) {
                *op = Some(chosen);
            }
        });
        rect
    }
    /// The keys of `entity` on one lane (its track or one of its channels).
    #[allow(clippy::too_many_arguments)]
    fn key_lane(
        &mut self,
        ui: &mut egui::Ui,
        clip: &Clip,
        entity: &Entity,
        rect: Rect,
        mapping: &Mapping,
        channel: &str,
        menu: keys_menu::MenuState,
        op: &mut Option<KeyOp>,
    ) {
        let target = entity.id.as_str();
        let Some(track) = clip.tracks.iter().find(|track| track.target == target) else {
            return;
        };
        let channel_row = channel != "pose";
        let free = self.studio.animation.drafts.is_empty();
        let painter = ui.painter_at(rect.expand2(Vec2::new(
            if self.studio.animation.view.zoomed() {
                0.
            } else {
                7.
            },
            0.,
        )));
        let times: Vec<f32> = track.keyframes.iter().map(|key| key.time).collect();
        for time in times {
            if !mapping.shows(time, 7.) {
                continue;
            }
            let center = Pos2::new(mapping.x(time), rect.center().y);
            let selected = self.studio.animation.selection.contains(target, time);
            draw_key(&painter, center, selected, channel_row);
            let reach = Rect::from_center_size(center, Vec2::splat(16.0));
            if !channel_row {
                icons::register_qa(ui, &format!("Quadro {} {time:.2}", entity.name), reach);
            }
            let response = ui
                .interact(
                    reach,
                    ui.id()
                        .with(("animation_key", target, channel, time.to_bits())),
                    if free {
                        Sense::click_and_drag()
                    } else {
                        Sense::hover()
                    },
                )
                .on_hover_text(format!("Quadro-chave · {time:.3} s"));
            let one = KeySelection::key(target, time);
            if let Some(chosen) =
                self.press_on_mark(ui, &response, &one, time, Some(target), clip, mapping, menu)
            {
                *op = Some(chosen);
            }
        }
    }
    /// A click, a drag or a right-click on a key or a flag (`one` selects it alone).
    #[allow(clippy::too_many_arguments)]
    fn press_on_mark(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        one: &KeySelection,
        time: f32,
        piece: Option<&str>,
        clip: &Clip,
        mapping: &Mapping,
        menu: keys_menu::MenuState,
    ) -> Option<KeyOp> {
        let modifiers = ui.input(|i| i.modifiers);
        let join = Join::of(modifiers);
        let state = &mut self.studio.animation;
        let selected = if piece.is_some() {
            state.selection.contains(&one.keys()[0].target, time)
        } else {
            let event = &one.events()[0];
            state.selection.contains_event(event.time, &event.name)
        };
        if response.clicked() {
            join.apply(&mut state.selection, one);
            if join.selects_piece() {
                state.time = time;
                state.preview = true;
                self.studio.playing = false;
                if let Some(piece) = piece {
                    self.select(Some(piece.into()));
                }
            }
            self.hierarchy_ui.focus = false;
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            let state = &mut self.studio.animation;
            if !selected {
                join.apply(&mut state.selection, one);
            }
            let selection = state.selection.clone();
            state.time = time;
            state.preview = true;
            self.studio.playing = false;
            if !selected
                && join.selects_piece()
                && let Some(piece) = piece
            {
                self.select(Some(piece.into()));
            }
            let origin = ui
                .input(|i| i.pointer.press_origin())
                .map_or(mapping.x(time), |p| p.x);
            self.begin_gesture_step(MOVE_STEP);
            self.studio.animation.gesture_message.clear();
            self.studio.animation.gesture = Some(Gesture::Move {
                start: clip.clone(),
                selection,
                anchor: time,
                origin,
            });
        }
        if response.secondary_clicked() && !selected {
            self.studio.animation.selection = one.clone();
            if let Some(piece) = piece {
                self.select(Some(piece.into()));
            }
        }
        let mut op = None;
        response.context_menu(|ui| {
            // The menu speaks of the selection as it is now, the right-clicked key included.
            let mut state = menu;
            state.keys = state.keys.max(usize::from(piece.is_some()));
            state.events = state.events.max(usize::from(piece.is_none()));
            op = keys_menu::key_menu(ui, state);
        });
        op
    }
    /// What the drag in progress does this frame.
    fn timeline_gestures(
        &mut self,
        ui: &mut egui::Ui,
        clip: &mut Clip,
        owner: &str,
        frame: &Frame,
    ) {
        let Some(gesture) = self.studio.animation.gesture.clone() else {
            return;
        };
        let (down, pointer, alt) = ui.input(|i| {
            (
                i.pointer.primary_down() || i.pointer.middle_down(),
                i.pointer.latest_pos(),
                i.modifiers.alt,
            )
        });
        let Some(pointer) = pointer.filter(|_| down) else {
            let state = &mut self.studio.animation;
            state.gesture = None;
            // A drag let go where it was refused warns once, why the keys stayed behind, even
            // when an earlier drag was refused for the same reason.
            let why = std::mem::take(&mut state.gesture_message);
            if !why.is_empty() {
                state.message = why;
                self.studio.animation_warning = None;
            }
            return;
        };
        let snap = if alt { Snap::Free } else { Snap::Frames };
        let mapping = &frame.mapping;
        match gesture {
            Gesture::Move {
                start,
                selection,
                anchor,
                origin,
            } => {
                let raw = selection::drag_seconds(mapping, origin, pointer.x);
                let mut next = start.clone();
                match move_keys(&mut next, self.scene(), &selection, anchor, raw, snap) {
                    Ok(moved) => {
                        let shift = match (selection.span(&start), moved.span(&next)) {
                            (Some((a, _)), Some((b, _))) => b - a,
                            _ => 0.,
                        };
                        *clip = next;
                        let state = &mut self.studio.animation;
                        state.selection = moved;
                        state.time = (anchor + shift).clamp(0., clip.duration);
                        state.gesture_message.clear();
                    }
                    // The last good landing stays; the status says why this one is refused.
                    Err(why) => self.studio.animation.gesture_message = why,
                }
            }
            Gesture::Stretch {
                start,
                selection,
                handle,
                span,
                ..
            } => {
                let (pivot, grabbed) = handle.ends(span);
                let Some(factor) =
                    selection::stretch_factor(pivot, grabbed, mapping.raw_time(pointer.x))
                else {
                    return;
                };
                let mut next = start.clone();
                match scale_keys(&mut next, self.scene(), &selection, pivot, factor, snap) {
                    Ok(scaled) => {
                        *clip = next;
                        let state = &mut self.studio.animation;
                        state.selection = scaled;
                        state.gesture_message.clear();
                        if let Some(Gesture::Stretch { factor: shown, .. }) = &mut state.gesture {
                            *shown = factor;
                        }
                    }
                    Err(why) => self.studio.animation.gesture_message = why,
                }
            }
            Gesture::Box { origin, join, base } => {
                let from = Pos2::new(mapping.x(origin.0), origin.1);
                let area = Rect::from_two_pos(from, pointer);
                let taken = selection::boxed(clip, self.scene(), owner, &frame.rows, area, mapping);
                let mut selection = base;
                join.apply(&mut selection, &taken);
                self.studio.animation.selection = selection;
                ui.painter().rect(
                    area.intersect(frame.area),
                    2.,
                    theme::ACCENT_FILL,
                    egui::Stroke::new(1., theme::ACCENT_BRIGHT),
                    egui::StrokeKind::Inside,
                );
                // Near an edge of a zoomed timeline the view runs on.
                let dt = ui.input(|i| i.stable_dt).min(0.1);
                let (first, last) = mapping.visible();
                let speed = (last - first) * EDGE_SPEED * dt;
                let view = &mut self.studio.animation.view;
                if pointer.x < frame.lanes.min + EDGE {
                    view.scroll_by(-speed, frame.lanes, clip.duration);
                    ui.ctx().request_repaint();
                } else if pointer.x > frame.lanes.max - EDGE {
                    view.scroll_by(speed, frame.lanes, clip.duration);
                    ui.ctx().request_repaint();
                }
            }
            Gesture::Pan => {
                let delta = ui.input(|i| i.pointer.delta());
                self.studio.animation.view.scroll_by(
                    -mapping.seconds(delta.x),
                    frame.lanes,
                    clip.duration,
                );
                let (offset, _) = self.studio.animation.scroll_y;
                self.studio.animation.scroll_y.1 = Some(offset - delta.y);
            }
        }
    }
    /// The cursor across the ruler and every lane, with its time on the ruler (and the stretch
    /// beside it while a handle is dragged).
    fn draw_cursor(&self, ui: &egui::Ui, frame: &Frame, ruler: Rect) {
        let time = self.studio.animation.time;
        if !frame.mapping.shows(time, 0.) {
            return;
        }
        let x = frame.mapping.x(time);
        let painter = ui.painter();
        painter.vline(
            x,
            ruler.top()..=frame.area.bottom(),
            egui::Stroke::new(1.5, theme::ACCENT_BRIGHT),
        );
        let label = cursor_chip(x, ruler.top());
        painter.rect_filled(label, 4.0, theme::ACCENT);
        painter.text(
            label.center(),
            egui::Align2::CENTER_CENTER,
            format!("{time:.2}"),
            egui::FontId::monospace(10.5),
            Color32::WHITE,
        );
        if let Some(text) = self.stretch_percent() {
            let text = painter.layout_no_wrap(text, egui::FontId::monospace(10.5), theme::KEY_SPAN);
            let at = stretch_rect(label, text.size());
            painter.galley(at.min, text, theme::KEY_SPAN);
        }
    }
    /// The stretch's percentage while a handle of the span is dragged.
    fn stretch_percent(&self) -> Option<String> {
        match &self.studio.animation.gesture {
            Some(Gesture::Stretch { factor, .. }) => Some(selection::percent(*factor)),
            _ => None,
        }
    }
    /// Ctrl+wheel (or a pinch) zooms at the pointer and Shift+wheel scrolls in time, over the
    /// lanes; the plain wheel stays the tracks' vertical scroll.
    fn timeline_view_input(&mut self, ui: &mut egui::Ui, clip: &Clip, frame: &Frame) {
        let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        let clip_rect = ui.clip_rect();
        if !frame.area.contains(pointer) || !clip_rect.contains(pointer) {
            return;
        }
        let zoom = ui.input(|i| i.zoom_delta());
        let view = &mut self.studio.animation.view;
        if (zoom - 1.).abs() > 1e-4 {
            view.zoom_at(zoom, pointer.x, frame.lanes, clip.duration);
        }
        let across = ui.input(|i| i.smooth_scroll_delta.x);
        if across.abs() > 0.01 {
            view.scroll_by(-frame.mapping.seconds(across), frame.lanes, clip.duration);
            ui.input_mut(|i| i.smooth_scroll_delta.x = 0.);
        }
    }
    /// The scroll bar under the lanes while zoomed: its thumb is the part of the clip shown.
    fn scroll_bar(&mut self, ui: &mut egui::Ui, clip: &Clip, frame: &Frame) {
        ui.add_space(3.);
        let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), BAR), Sense::hover());
        let track = Rect::from_x_y_ranges(frame.lanes, row.y_range());
        let Some((at, long)) = self.studio.animation.view.thumb(frame.lanes, clip.duration) else {
            return;
        };
        ui.painter().rect_filled(track, 4., theme::BG_BASE);
        let thumb = Rect::from_min_size(
            Pos2::new(track.left() + at * track.width(), track.top()),
            Vec2::new((long * track.width()).max(12.), BAR),
        );
        icons::register_qa(ui, "Barra do tempo", thumb);
        let response = ui.interact(thumb, ui.id().with("timeline_thumb"), Sense::drag());
        ui.painter().rect_filled(
            thumb,
            4.,
            if response.hovered() || response.dragged() {
                Color32::from_gray(110)
            } else {
                Color32::from_rgb(74, 74, 82)
            },
        );
        if response.dragged_by(egui::PointerButton::Primary) {
            let seconds = response.drag_delta().x / track.width().max(1.) * clip.duration;
            self.studio
                .animation
                .view
                .scroll_by(seconds, frame.lanes, clip.duration);
        }
    }
    /// Name cell of a track: expand, kind icon, name and a dot for a pending pose.
    fn track_name(
        &mut self,
        ui: &mut egui::Ui,
        entity: &Entity,
        depth: usize,
        expanded: bool,
        width: f32,
    ) {
        // The Hierarchy owns "Objeto: X" and "Expandir X": a track row reuses neither label.
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
        let selected = self.selected.as_ref() == Some(&entity.id);
        let row = rect.shrink2(Vec2::new(2.0, 2.0));
        if selected {
            ui.painter().rect_filled(row, 4.0, theme::ACCENT_SOFT);
        } else if response.hovered() {
            ui.painter().rect_filled(row, 4.0, theme::BG_RAISED);
        }
        let x = rect.left() + 6.0 + track_indent(depth, width);
        let chevron = Rect::from_min_size(Pos2::new(x, rect.center().y - 9.0), Vec2::splat(18.0));
        let toggle = ui.interact(
            chevron,
            ui.id().with(("animation_track_expand", &entity.id)),
            Sense::click(),
        );
        let label = if expanded {
            format!("Recolher trilha {}", entity.name)
        } else {
            format!("Expandir trilha {}", entity.name)
        };
        icons::register_qa(ui, &label, chevron);
        icons::paint(
            ui,
            chevron.shrink(4.0),
            if expanded {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            },
            if toggle.hovered() {
                theme::TEXT
            } else {
                theme::TEXT_MUTED
            },
        );
        if toggle
            .on_hover_text("Mostra os canais de posição, rotação e escala.")
            .clicked()
        {
            if expanded {
                self.studio.animation.expanded.remove(&entity.id);
            } else {
                self.studio.animation.expanded.insert(entity.id.clone());
            }
        }
        icons::paint(
            ui,
            Rect::from_center_size(Pos2::new(x + 27.0, rect.center().y), Vec2::splat(14.0)),
            crate::app::entity_icon(entity),
            if selected {
                theme::ACCENT_BRIGHT
            } else {
                theme::TEXT_MUTED
            },
        );
        let pending = self.studio.animation.drafts.contains_key(&entity.id);
        let text_right = rect.right() - if pending { 18.0 } else { 10.0 };
        let text_rect = Rect::from_min_max(
            Pos2::new(x + 40.0, rect.top()),
            Pos2::new(text_right.max(x + 41.0), rect.bottom()),
        );
        let color = if selected {
            Color32::WHITE
        } else {
            theme::TEXT
        };
        // A name too long ends in "…", clear of the mark of a key at 0.
        let mut name = egui::text::LayoutJob::simple_singleline(
            entity.name.clone(),
            egui::FontId::proportional(12.5),
            color,
        );
        name.wrap = egui::text::TextWrapping::truncate_at_width(text_rect.width());
        let name = ui.painter().layout_job(name);
        ui.painter_at(text_rect).galley(
            Pos2::new(text_rect.left(), rect.center().y - name.size().y / 2.0),
            name,
            color,
        );
        if pending {
            ui.painter().circle_filled(
                Pos2::new(rect.right() - 10.0, rect.center().y),
                3.5,
                theme::HIGHLIGHT,
            );
        }
        if response.on_hover_text(&entity.name).clicked() {
            // Like a click in the Hierarchy: the selected keys of other pieces let go.
            self.select(Some(entity.id.clone()));
            self.hierarchy_ui.focus = false;
        }
    }
}

/// The chip with the cursor's time, on the ruler whose top is `ruler_top`, centred on the
/// cursor's line at `x`.
fn cursor_chip(x: f32, ruler_top: f32) -> Rect {
    Rect::from_center_size(Pos2::new(x, ruler_top + 9.0), Vec2::new(40.0, 16.0))
}
/// Where the stretch's percentage, a text `size` big, is drawn beside the cursor's `chip`.
fn stretch_rect(chip: Rect, size: Vec2) -> Rect {
    Rect::from_min_size(chip.right_center() + Vec2::new(6., -size.y / 2.), size)
}
/// Whether a label of the ruler drawn at `label` would sit under the cursor's chip, or so close
/// to it that the two read as one.
fn under_chip(label: Rect, chip: Option<Rect>) -> bool {
    chip.is_some_and(|chip| chip.expand(CHIP_MARGIN).intersects(label))
}

fn diamond(center: Pos2, radius: f32) -> Vec<Pos2> {
    vec![
        center + Vec2::new(0.0, -radius),
        center + Vec2::new(radius, 0.0),
        center + Vec2::new(0.0, radius),
        center + Vec2::new(-radius, 0.0),
    ]
}
/// Keyframe marker; the selected ones are white with an accent ring.
fn draw_key(painter: &egui::Painter, center: Pos2, selected: bool, channel: bool) {
    let (radius, fill, stroke) = match (selected, channel) {
        (true, _) => (6.0, Color32::WHITE, egui::Stroke::new(2.0, theme::ACCENT)),
        (false, false) => (5.0, theme::ACCENT_BRIGHT, egui::Stroke::NONE),
        (false, true) => (3.5, Color32::from_rgb(94, 127, 166), egui::Stroke::NONE),
    };
    painter.add(egui::Shape::convex_polygon(
        diamond(center, radius),
        fill,
        stroke,
    ));
}
/// Pose waiting to be recorded: an outlined key at the pending time.
fn draw_diamond_outline(painter: &egui::Painter, center: Pos2) {
    painter.add(egui::Shape::convex_polygon(
        diamond(center, 6.0),
        theme::HIGHLIGHT.gamma_multiply(0.18),
        egui::Stroke::new(1.5, theme::HIGHLIGHT),
    ));
}
/// Event marker: a pennant on a pole with its name beside it.
fn draw_flag(painter: &egui::Painter, at: Pos2, name: &str, selected: bool) {
    let color = if selected {
        Color32::WHITE
    } else {
        theme::HIGHLIGHT
    };
    painter.line_segment(
        [at + Vec2::new(0.0, -10.0), at + Vec2::new(0.0, 10.0)],
        egui::Stroke::new(1.4, color),
    );
    painter.add(egui::Shape::convex_polygon(
        vec![
            at + Vec2::new(0.0, -10.0),
            at + Vec2::new(10.0, -5.5),
            at + Vec2::new(0.0, -1.0),
        ],
        color,
        egui::Stroke::NONE,
    ));
    painter.text(
        at + Vec2::new(13.0, -5.5),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(11.5),
        if selected {
            Color32::WHITE
        } else {
            Color32::from_rgb(232, 210, 160)
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a ruler label `text_width` wide is drawn for an instant at `x`.
    fn label_at(x: f32, text_width: f32) -> Rect {
        Rect::from_center_size(Pos2::new(x, 108.), Vec2::new(text_width, 13.))
    }

    #[test]
    fn ruler_labels_under_the_cursor_chip_stay_out() {
        // The captures: the cursor at 0.40 s with the label 0.42 a few points away, and the
        // cursor at 0.267 s between the labels 0.25 and 0.33.
        let chip = Some(cursor_chip(500., 100.));
        assert!(
            under_chip(label_at(500., 26.), chip),
            "the label at the cursor"
        );
        assert!(under_chip(label_at(510., 26.), chip), "0.42 next to 0.40");
        assert!(under_chip(label_at(480., 26.), chip), "0.25 next to 0.267");
        // Just clear of the chip and its margin: drawn, on either side.
        assert!(!under_chip(label_at(500. + 20. + 4. + 14., 26.), chip));
        assert!(!under_chip(label_at(500. - 20. - 4. - 14., 26.), chip));
        // Labels a whole gap away from the cursor always show.
        assert!(!under_chip(label_at(500. + 48., 32.), chip));
        // No cursor on screen: every label shows.
        assert!(!under_chip(label_at(500., 26.), None));
    }

    #[test]
    fn ruler_labels_under_the_stretch_percentage_stay_out() {
        // While a handle is dragged, `150%` (four monospace characters at 10.5) follows the
        // chip: a label 40 to 60 points right of the cursor sits under it.
        let chip = cursor_chip(500., 100.);
        let percent = Vec2::new(4. * 6.32, 13.);
        let stretching = Some(chip.union(stretch_rect(chip, percent)));
        for d in [40., 45., 50., 55., 60.] {
            assert!(
                !under_chip(label_at(500. + d, 26.), Some(chip)),
                "{d} clear of the chip alone"
            );
            assert!(
                under_chip(label_at(500. + d, 26.), stretching),
                "{d} under the percentage"
            );
        }
        // Past the percentage, and on the chip's other side, labels show.
        assert!(!under_chip(
            label_at(500. + 20. + 6. + 25.3 + 4. + 14., 26.),
            stretching
        ));
        assert!(!under_chip(
            label_at(500. - 20. - 4. - 14., 26.),
            stretching
        ));
    }
}
