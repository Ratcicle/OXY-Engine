//! Keyframes and markers selected on the timeline, and what is done to them in time: moving,
//! stretching, changing the speed, deleting, duplicating, reversing, copying and pasting.
//!
//! Every edit takes the clip, works on a copy and puts it back only when it succeeds, so a
//! refusal leaves the clip as it was; after a success [`Clip::validate`] still passes.
use super::{AnimationEvent, Clip, FRAMES_PER_SECOND, Interpolation, Keyframe, SAME_INSTANT, Snap};
use crate::document::{Id, Scene};
use std::collections::{BTreeMap, HashSet};

/// One frame of the timeline grid, in seconds.
pub const FRAME: f32 = 1.0 / FRAMES_PER_SECOND;
/// The longest a clip can last, as the clip card allows.
pub const MAX_DURATION: f32 = 3600.0;
/// The shortest a clip can last, as the clip card allows.
pub const MIN_DURATION: f32 = 0.1;

/// One keyframe, by the piece it animates and its time, matched within [`SAME_INSTANT`]. Times
/// rather than indexes, because indexes shift on every insert while a key's time is its
/// identity in its track (times only grow along a track).
#[derive(Clone, Debug, PartialEq)]
pub struct KeyRef {
    pub target: Id,
    pub time: f32,
}

/// One marker, by its time and name, matched within [`SAME_INSTANT`]; the first marker that
/// matches is the one meant. Markers may share times, so an index would point at another one
/// after any reordering.
#[derive(Clone, Debug, PartialEq)]
pub struct EventRef {
    pub time: f32,
    pub name: String,
}

/// The keyframes and markers selected on the timeline. Keys stay sorted by piece and time and
/// markers by time, with no repeats.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeySelection {
    keys: Vec<KeyRef>,
    events: Vec<EventRef>,
}

impl KeySelection {
    pub fn new(keys: Vec<KeyRef>, events: Vec<EventRef>) -> Self {
        Self { keys, events }.normalized()
    }
    /// A selection of the one keyframe of `target` at `time`.
    pub fn key(target: &str, time: f32) -> Self {
        Self::new(
            vec![KeyRef {
                target: target.into(),
                time,
            }],
            Vec::new(),
        )
    }
    /// A selection of the one marker called `name` at `time`.
    pub fn event(time: f32, name: &str) -> Self {
        Self::new(
            Vec::new(),
            vec![EventRef {
                time,
                name: name.into(),
            }],
        )
    }
    fn normalized(mut self) -> Self {
        self.keys.retain(|k| k.time.is_finite());
        self.keys
            .sort_by(|a, b| a.target.cmp(&b.target).then(a.time.total_cmp(&b.time)));
        self.keys
            .dedup_by(|b, a| a.target == b.target && (a.time - b.time).abs() < SAME_INSTANT);
        self.events.retain(|e| e.time.is_finite());
        self.events
            .sort_by(|a, b| a.time.total_cmp(&b.time).then(a.name.cmp(&b.name)));
        let mut events: Vec<EventRef> = Vec::with_capacity(self.events.len());
        for event in self.events {
            if !events.iter().any(|e| same_event(e, &event)) {
                events.push(event);
            }
        }
        self.events = events;
        self
    }
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.events.is_empty()
    }
    pub fn key_count(&self) -> usize {
        self.keys.len()
    }
    pub fn keys(&self) -> &[KeyRef] {
        &self.keys
    }
    pub fn events(&self) -> &[EventRef] {
        &self.events
    }
    /// Whether the keyframe of `target` at `time` is selected (to draw it so).
    pub fn contains(&self, target: &str, time: f32) -> bool {
        self.keys
            .iter()
            .any(|k| k.target == target && (k.time - time).abs() < SAME_INSTANT)
    }
    /// Whether the marker called `name` at `time` is selected.
    pub fn contains_event(&self, time: f32, name: &str) -> bool {
        self.events
            .iter()
            .any(|e| e.name == name && (e.time - time).abs() < SAME_INSTANT)
    }
    /// Adds what `other` selects (Shift).
    pub fn add(&mut self, other: &KeySelection) {
        let mut next = std::mem::take(self);
        next.keys.extend(other.keys.iter().cloned());
        next.events.extend(other.events.iter().cloned());
        *self = next.normalized();
    }
    /// Selects what `other` selects and this did not, and lets go of what both did (Ctrl).
    pub fn toggle(&mut self, other: &KeySelection) {
        let mut next = std::mem::take(self);
        for key in &other.keys {
            if next.contains(&key.target, key.time) {
                next.keys.retain(|k| {
                    !(k.target == key.target && (k.time - key.time).abs() < SAME_INSTANT)
                });
            } else {
                next.keys.push(key.clone());
            }
        }
        for event in &other.events {
            if next.contains_event(event.time, &event.name) {
                next.events.retain(|e| !same_event(e, event));
            } else {
                next.events.push(event.clone());
            }
        }
        *self = next.normalized();
    }
    /// Keeps only the keyframes of `target`: what the timeline keeps when that piece is chosen
    /// in the hierarchy. Markers belong to no piece and are let go.
    pub fn retain_piece(&mut self, target: &str) {
        self.keys.retain(|k| k.target == target);
        self.events.clear();
    }
    /// The earliest and the latest selected time that still exist in `clip`, markers included.
    pub fn span(&self, clip: &Clip) -> Option<(f32, f32)> {
        let times = self
            .resolve(clip)
            .into_iter()
            .map(|(t, k)| clip.tracks[t].keyframes[k].time)
            .chain(
                self.resolve_events(clip)
                    .into_iter()
                    .map(|e| clip.events[e].time),
            );
        times.fold(None, |span, time| match span {
            None => Some((time, time)),
            Some((a, b)) => Some((a.min(time), b.max(time))),
        })
    }
    /// Lets go of what `clip` no longer has (after an undo, a redo or a change of clip), and
    /// reads the times of what remains from the clip.
    pub fn prune(&mut self, clip: &Clip) {
        let keys = self
            .resolve(clip)
            .into_iter()
            .map(|(t, k)| KeyRef {
                target: clip.tracks[t].target.clone(),
                time: clip.tracks[t].keyframes[k].time,
            })
            .collect();
        let events = self
            .resolve_events(clip)
            .into_iter()
            .map(|e| event_ref(&clip.events[e]))
            .collect();
        *self = Self::new(keys, events);
    }
    /// (track index, key index) of each selected keyframe `clip` has, in order and without
    /// repeats. A reference matches the nearest key of its track within [`SAME_INSTANT`].
    pub fn resolve(&self, clip: &Clip) -> Vec<(usize, usize)> {
        let mut found = Vec::new();
        for key in &self.keys {
            let Some(track) = clip.tracks.iter().position(|t| t.target == key.target) else {
                continue;
            };
            let nearest = clip.tracks[track]
                .keyframes
                .iter()
                .enumerate()
                .map(|(i, k)| (i, (k.time - key.time).abs()))
                .filter(|(_, distance)| *distance < SAME_INSTANT)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((index, _)) = nearest {
                found.push((track, index));
            }
        }
        found.sort();
        found.dedup();
        found
    }
    /// The index in `clip.events` of each selected marker the clip has (the first that
    /// matches each reference), in order and without repeats.
    pub fn resolve_events(&self, clip: &Clip) -> Vec<usize> {
        let mut found: Vec<usize> = self
            .events
            .iter()
            .filter_map(|wanted| {
                clip.events.iter().position(|e| {
                    e.name == wanted.name && (e.time - wanted.time).abs() < SAME_INSTANT
                })
            })
            .collect();
        found.sort();
        found.dedup();
        found
    }
}

fn same_event(a: &EventRef, b: &EventRef) -> bool {
    a.name == b.name && (a.time - b.time).abs() < SAME_INSTANT
}

fn event_ref(event: &AnimationEvent) -> EventRef {
    EventRef {
        time: event.time,
        name: event.name.clone(),
    }
}

/// The pieces the timeline of `owner` shows: the owner and everything under it.
pub(super) fn scope(scene: &Scene, owner: &str) -> Vec<Id> {
    scene.descendants(owner)
}

/// The name people gave the piece, for messages (never its ID).
pub(super) fn piece_name(scene: &Scene, id: &str) -> String {
    scene
        .entity(id)
        .map(|e| e.name.clone())
        .unwrap_or_else(|| "uma peça".into())
}

/// Seconds as people read them: comma decimals, at most three of them.
pub(super) fn seconds_text(seconds: f32) -> String {
    let text = format!("{seconds:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    text.replace('.', ",")
}

/// The piece of `scope` that a copied `id` named `name` lands on: the same ID, or else the one
/// piece of that name (in any case, without the spaces around it).
pub(super) fn match_piece(scene: &Scene, scope: &[Id], id: &str, name: &str) -> Option<Id> {
    if scope.iter().any(|s| s == id) {
        return Some(id.into());
    }
    let wanted = name.trim().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    let mut named = scope.iter().filter(|s| {
        scene
            .entity(s)
            .is_some_and(|e| e.name.trim().to_lowercase() == wanted)
    });
    match (named.next(), named.next()) {
        (Some(one), None) => Some(one.clone()),
        _ => None,
    }
}

/// The order and range checks of [`Clip::validate`], which do not need the scene: a guard that
/// an edit kept the clip whole before it is put back.
pub(super) fn check_times(clip: &Clip) -> Result<(), String> {
    let broken = clip.tracks.iter().any(|track| {
        track.keyframes.windows(2).any(|w| w[1].time <= w[0].time)
            || track
                .keyframes
                .iter()
                .any(|k| !k.time.is_finite() || k.time < 0. || k.time > clip.duration)
    }) || clip
        .events
        .iter()
        .any(|e| !e.time.is_finite() || e.time < 0. || e.time > clip.duration);
    if broken || !clip.duration.is_finite() || clip.duration <= 0. {
        Err("A edição deixaria a animação com quadros fora de ordem; nada foi alterado.".into())
    } else {
        Ok(())
    }
}

/// Selected keys grouped by track, each group in key order.
fn by_track(keys: &[(usize, usize)]) -> BTreeMap<usize, Vec<usize>> {
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &(track, key) in keys {
        groups.entry(track).or_default().push(key);
    }
    for keys in groups.values_mut() {
        keys.sort();
    }
    groups
}

/// Moves the given keys and markers of `clip` to `to(time)`, refusing with `collision(piece,
/// time)` when two keys of a track would share an instant. Returns the new selection.
fn retime(
    clip: &mut Clip,
    scene: &Scene,
    keys: &[(usize, usize)],
    events: &[usize],
    to: impl Fn(f32) -> f32,
    collision: impl Fn(&str, f32) -> String,
) -> Result<KeySelection, String> {
    let mut moved_keys = Vec::new();
    for (track, chosen) in by_track(keys) {
        let track = &mut clip.tracks[track];
        for &key in &chosen {
            let key = &mut track.keyframes[key];
            key.time = to(key.time);
            moved_keys.push(KeyRef {
                target: track.target.clone(),
                time: key.time,
            });
        }
        track.keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
        if let Some(pair) = track
            .keyframes
            .windows(2)
            .find(|w| w[1].time - w[0].time < SAME_INSTANT)
        {
            return Err(collision(&piece_name(scene, &track.target), pair[1].time));
        }
    }
    let mut moved_events = Vec::new();
    for &event in events {
        let event = &mut clip.events[event];
        event.time = to(event.time);
        moved_events.push(event_ref(event));
    }
    // Stable, so markers at one instant keep their order.
    clip.events.sort_by(|a, b| a.time.total_cmp(&b.time));
    Ok(KeySelection::new(moved_keys, moved_events))
}

/// Every time the selection resolves to in `clip`.
fn selected_times(clip: &Clip, keys: &[(usize, usize)], events: &[usize]) -> Vec<f32> {
    keys.iter()
        .map(|&(t, k)| clip.tracks[t].keyframes[k].time)
        .chain(events.iter().map(|&e| clip.events[e].time))
        .collect()
}

fn select_where(
    clip: &Clip,
    scene: &Scene,
    owner: &str,
    key: impl Fn(&str, f32) -> bool,
    event: impl Fn(f32) -> bool,
) -> KeySelection {
    let scope: HashSet<Id> = scope(scene, owner).into_iter().collect();
    let keys = clip
        .tracks
        .iter()
        .filter(|t| scope.contains(&t.target))
        .flat_map(|t| {
            t.keyframes
                .iter()
                .filter(|k| key(&t.target, k.time))
                .map(|k| KeyRef {
                    target: t.target.clone(),
                    time: k.time,
                })
        })
        .collect();
    let events = clip
        .events
        .iter()
        .filter(|e| event(e.time))
        .map(event_ref)
        .collect();
    KeySelection::new(keys, events)
}

/// The keys of the tracks of `targets` from `from` to `to` (inclusive, either order), and the
/// markers in that range when `events`. Only pieces of `owner` (the owner and what is under
/// it) count, as only those are on its timeline.
pub fn select_box(
    clip: &Clip,
    scene: &Scene,
    owner: &str,
    targets: &[Id],
    events: bool,
    from: f32,
    to: f32,
) -> KeySelection {
    let (from, to) = (from.min(to) - SAME_INSTANT, from.max(to) + SAME_INSTANT);
    select_where(
        clip,
        scene,
        owner,
        |target, t| targets.iter().any(|w| w == target) && t >= from && t <= to,
        |t| events && t >= from && t <= to,
    )
}

/// Every key of the pieces of `owner` and every marker.
pub fn select_all(clip: &Clip, scene: &Scene, owner: &str) -> KeySelection {
    select_where(clip, scene, owner, |_, _| true, |_| true)
}

/// Every key of the pieces of `owner` and every marker at `time`.
pub fn select_column(clip: &Clip, scene: &Scene, owner: &str, time: f32) -> KeySelection {
    let at = |t: f32| (t - time).abs() < SAME_INSTANT;
    select_where(clip, scene, owner, |_, t| at(t), at)
}

/// Every key of the pieces of `owner` and every marker up to the cursor, the cursor included.
pub fn select_before(clip: &Clip, scene: &Scene, owner: &str, cursor: f32) -> KeySelection {
    let before = |t: f32| t <= cursor + SAME_INSTANT;
    select_where(clip, scene, owner, |_, t| before(t), before)
}

/// Every key of the pieces of `owner` and every marker from the cursor on, the cursor included.
pub fn select_after(clip: &Clip, scene: &Scene, owner: &str, cursor: f32) -> KeySelection {
    let after = |t: f32| t >= cursor - SAME_INSTANT;
    select_where(clip, scene, owner, |_, t| after(t), after)
}

/// Shifts every selected key and marker by one shared amount and returns the moved selection.
/// `anchor` is the time of the key (or marker) under the pointer, `raw` how far the pointer
/// went: with [`Snap::Frames`] the anchor lands on the grid, `snap(anchor + raw) - anchor`, and
/// the rest keep their spacing to it. A one-frame nudge is `raw = ±FRAME` with the anchor at
/// the first selected time. The shift is held so everything stays within the clip, rather than
/// refused, so a drag never stops dead.
///
/// Nothing is ever replaced: a key landing on a key of its track that is not selected refuses
/// the move. The editor keeps the clip as it was when the drag began and moves it by the total
/// each frame, keeping the last good result on a refusal.
pub fn move_keys(
    clip: &mut Clip,
    scene: &Scene,
    selection: &KeySelection,
    anchor: f32,
    raw: f32,
    snap: Snap,
) -> Result<KeySelection, String> {
    let keys = selection.resolve(clip);
    let events = selection.resolve_events(clip);
    if keys.is_empty() && events.is_empty() {
        return Err("Selecione quadros-chave para mover.".into());
    }
    let raw = if raw.is_finite() { raw } else { 0. };
    let anchor = if anchor.is_finite() { anchor } else { 0. };
    let delta = match snap {
        Snap::Frames => super::snap(anchor + raw) - anchor,
        Snap::Free => raw,
    };
    let times = selected_times(clip, &keys, &events);
    let first = times.iter().copied().fold(f32::INFINITY, f32::min);
    let last = times.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let delta = delta.clamp(-first, (clip.duration - last).max(-first));
    let duration = clip.duration;
    let mut next = clip.clone();
    let moved = retime(
        &mut next,
        scene,
        &keys,
        &events,
        |t| (t + delta).clamp(0., duration),
        |piece, t| {
            format!(
                "Já existe um quadro de {piece} em {} s; nenhum quadro foi movido.",
                seconds_text(t)
            )
        },
    )?;
    check_times(&next)?;
    *clip = next;
    Ok(moved)
}

/// Stretches the selected keys and markers around `pivot`: t' = pivot + (t − pivot)·factor,
/// each on the grid with [`Snap::Frames`]. The clip keeps its duration. The selection must span
/// at least one frame.
pub fn scale_keys(
    clip: &mut Clip,
    scene: &Scene,
    selection: &KeySelection,
    pivot: f32,
    factor: f32,
    snap: Snap,
) -> Result<KeySelection, String> {
    let keys = selection.resolve(clip);
    let events = selection.resolve_events(clip);
    if keys.is_empty() && events.is_empty() {
        return Err("Selecione quadros-chave para esticar.".into());
    }
    let (first, last) = selection.span(clip).unwrap_or((0., 0.));
    if last - first < FRAME - SAME_INSTANT {
        return Err("Selecione quadros em instantes diferentes para esticar.".into());
    }
    if !factor.is_finite() || factor <= 0. || factor > 100. {
        return Err("O fator precisa ser maior que 0.".into());
    }
    let pivot = if pivot.is_finite() { pivot } else { first };
    let to = |t: f32| snap.apply(pivot + (t - pivot) * factor);
    let duration = clip.duration;
    if selected_times(clip, &keys, &events)
        .into_iter()
        .map(to)
        .any(|t| t < -SAME_INSTANT || t > duration + SAME_INSTANT)
    {
        return Err(format!(
            "Os quadros sairiam da animação, que dura {} s.",
            seconds_text(duration)
        ));
    }
    let mut next = clip.clone();
    let scaled = retime(
        &mut next,
        scene,
        &keys,
        &events,
        |t| to(t).clamp(0., duration),
        |piece, _| {
            format!("Dois quadros de {piece} cairiam no mesmo instante; nenhum foi alterado.")
        },
    )?;
    check_times(&next)?;
    *clip = next;
    Ok(scaled)
}

/// Plays the whole clip `speed` times as fast (from 0.1 to 10), every track and marker,
/// whatever the timeline shows: the duration becomes d/speed (on the grid with
/// [`Snap::Frames`]) and every time t/speed, so a key at the old end lands on the new end and
/// a loop stays closed. Returns how much the times grew (new duration over old), for the
/// editor to move its cursor along. The speed of a selection is [`scale_keys`] instead, around
/// the start of its span with factor 1/speed.
pub fn change_speed(clip: &mut Clip, scene: &Scene, speed: f32, snap: Snap) -> Result<f32, String> {
    if !speed.is_finite() || !(0.1 - 1e-6..=10. + 1e-6).contains(&speed) {
        return Err("A velocidade vai de 10% a 1000%.".into());
    }
    let duration = snap.apply(clip.duration / speed);
    if duration > MAX_DURATION + SAME_INSTANT {
        return Err(format!(
            "A animação passaria de {} s.",
            seconds_text(MAX_DURATION)
        ));
    }
    if duration < MIN_DURATION - SAME_INSTANT {
        return Err("A animação ficaria com menos de 0,1 s.".into());
    }
    let keys: Vec<(usize, usize)> = clip
        .tracks
        .iter()
        .enumerate()
        .flat_map(|(t, track)| (0..track.keyframes.len()).map(move |k| (t, k)))
        .collect();
    let events: Vec<usize> = (0..clip.events.len()).collect();
    let mut next = clip.clone();
    next.duration = duration;
    retime(
        &mut next,
        scene,
        &keys,
        &events,
        |t| snap.apply(t / speed).clamp(0., duration),
        |piece, _| {
            format!("Dois quadros de {piece} cairiam no mesmo quadro; use uma velocidade menor.")
        },
    )?;
    check_times(&next)?;
    let factor = duration / clip.duration;
    *clip = next;
    Ok(factor)
}

/// Removes the selected keys and markers and returns how many went. A track left without keys
/// goes too, as a clip may not hold an empty track.
pub fn delete_keys(clip: &mut Clip, selection: &KeySelection) -> Result<usize, String> {
    let keys = selection.resolve(clip);
    let events = selection.resolve_events(clip);
    if keys.is_empty() && events.is_empty() {
        return Err("Nada selecionado para excluir.".into());
    }
    let mut next = clip.clone();
    for (track, chosen) in by_track(&keys) {
        for &key in chosen.iter().rev() {
            next.tracks[track].keyframes.remove(key);
        }
    }
    next.tracks.retain(|t| !t.keyframes.is_empty());
    for &event in events.iter().rev() {
        next.events.remove(event);
    }
    check_times(&next)?;
    *clip = next;
    Ok(keys.len() + events.len())
}

/// A copy of the selected keys and markers right after them: the copy begins one frame after
/// the selection ends, keeping its spacing, and is what comes back selected. Refused when it
/// would pass the end of the clip; it lands on keys as [`paste_keys`] does. The clipboard is
/// not touched.
pub fn duplicate_keys(
    clip: &mut Clip,
    scene: &Scene,
    owner: &str,
    selection: &KeySelection,
) -> Result<KeySelection, String> {
    let (Some(copied), Some((_, end))) = (copy_keys(clip, scene, selection), selection.span(clip))
    else {
        return Err("Selecione quadros-chave para duplicar.".into());
    };
    paste_keys(clip, scene, owner, &copied, end + FRAME, None)
}

/// Turns the whole clip back to front, every track and marker, whatever the timeline shows:
/// t' = d − t, so the clip plays what it played before backwards. Held segments turn as
/// [`reverse_run`] says.
pub fn reverse_clip(clip: &mut Clip) -> Result<(), String> {
    if clip.tracks.iter().all(|t| t.keyframes.is_empty()) && clip.events.is_empty() {
        return Err("A animação não tem quadros para inverter.".into());
    }
    let mut next = clip.clone();
    let duration = next.duration;
    for track in &mut next.tracks {
        if let Some(end) = track.keyframes.len().checked_sub(1) {
            reverse_run(&mut track.keyframes, 0, end, |t| {
                (duration - t).clamp(0., duration)
            });
        }
    }
    for event in &mut next.events {
        event.time = (duration - event.time).clamp(0., duration);
    }
    next.events.sort_by(|a, b| a.time.total_cmp(&b.time));
    check_times(&next)?;
    *clip = next;
    Ok(())
}

/// Turns the keys `start..=end` of a track back to front with `to`, which maps times in
/// reverse, and returns the index of the run's last key afterwards (the run may grow).
///
/// A Linear segment plays the same backwards with its two keys swapped. So does a Smooth one
/// when its neighbours turn with it, as in a whole track: each key's slope comes from its
/// neighbours, which swap too. A run inside a track keeps the keys around it, so a Smooth
/// curve may bend a little differently at the run's ends. Hold belongs to a
/// segment's earlier key, so with k0..kn turned into kn'..k0' each kᵢ' (i ≥ 1) takes the flag
/// of kᵢ₋₁, which held the same segment, and k0' takes kn's, which keeps the segment after the
/// run as it was; the key before the run keeps its own. A held segment from a to b shows a and
/// jumps to b at its end; backwards it must jump at its start and show a, which a flag cannot
/// say. So b' becomes Linear and a key with a's transform and the Hold flag goes one frame
/// after it (half the segment when that is shorter): on the frame grid the turned clip shows
/// exactly what the clip showed, and between those two frames it blends. A held segment whose
/// two keys are equal jumps nowhere and keeps its flag, so turning twice gives it back.
fn reverse_run(
    keys: &mut Vec<Keyframe>,
    start: usize,
    end: usize,
    to: impl Fn(f32) -> f32,
) -> usize {
    let run: Vec<Keyframe> = keys[start..=end].to_vec();
    let last = run.len() - 1;
    let mut turned = Vec::with_capacity(run.len() * 2);
    for j in (0..last).rev() {
        let (a, b) = (&run[j], &run[j + 1]);
        let (from, until) = (to(b.time), to(a.time));
        let jumps = a.interpolation == Interpolation::Hold && a.transform != b.transform;
        turned.push(Keyframe {
            time: from,
            interpolation: if jumps {
                Interpolation::Linear
            } else {
                a.interpolation
            },
            ..b.clone()
        });
        let gap = FRAME.min((until - from) / 2.);
        if jumps && gap >= 2. * SAME_INSTANT {
            turned.push(Keyframe {
                time: from + gap,
                transform: a.transform.clone(),
                interpolation: Interpolation::Hold,
            });
        }
    }
    turned.push(Keyframe {
        time: to(run[0].time),
        interpolation: run[last].interpolation,
        ..run[0].clone()
    });
    let count = turned.len();
    keys.splice(start..=end, turned);
    start + count - 1
}

/// Turns the selection back to front around its span, as one block: every selected key and
/// marker goes to t' = first + last − t, first and last being the earliest and the latest
/// selected time, so the tracks keep their timing to each other. Each track's selected keys
/// must be one run, with no key of the track between them left out, and the turned run may
/// not reach a key of its track outside the selection, so nothing is crossed or landed on.
/// Held segments turn as [`reverse_run`] says.
pub fn reverse_keys(
    clip: &mut Clip,
    scene: &Scene,
    selection: &KeySelection,
) -> Result<KeySelection, String> {
    let keys = selection.resolve(clip);
    let events = selection.resolve_events(clip);
    let Some((first, last)) = selection.span(clip) else {
        return Err("Selecione quadros-chave para inverter.".into());
    };
    if last - first < SAME_INSTANT {
        return Err("Selecione quadros em instantes diferentes para inverter.".into());
    }
    let to = move |t: f32| mirrored_in(t, first, last);
    let groups = by_track(&keys);
    for (&track, run) in &groups {
        let (low, high) = (run[0], run[run.len() - 1]);
        let track = &clip.tracks[track];
        if high - low + 1 != run.len() {
            return Err(format!(
                "Em {} há quadros fora da seleção no meio; selecione um trecho seguido.",
                piece_name(scene, &track.target)
            ));
        }
        let (earliest, latest) = (
            to(track.keyframes[high].time),
            to(track.keyframes[low].time),
        );
        let before = low.checked_sub(1).map(|i| track.keyframes[i].time);
        let after = track.keyframes.get(high + 1).map(|k| k.time);
        if before.is_some_and(|t| earliest - t < SAME_INSTANT)
            || after.is_some_and(|t| t - latest < SAME_INSTANT)
        {
            return Err(format!(
                "Em {} a inversão cairia sobre quadros fora da seleção.",
                piece_name(scene, &track.target)
            ));
        }
    }
    let mut next = clip.clone();
    let mut turned_keys = Vec::new();
    for (track, run) in groups {
        let track = &mut next.tracks[track];
        let end = reverse_run(&mut track.keyframes, run[0], run[run.len() - 1], to);
        for key in &track.keyframes[run[0]..=end] {
            turned_keys.push(KeyRef {
                target: track.target.clone(),
                time: key.time,
            });
        }
    }
    let mut turned_events = Vec::new();
    for &event in &events {
        let event = &mut next.events[event];
        event.time = to(event.time);
        turned_events.push(event_ref(event));
    }
    next.events.sort_by(|a, b| a.time.total_cmp(&b.time));
    check_times(&next)?;
    *clip = next;
    Ok(KeySelection::new(turned_keys, turned_events))
}

/// `t` turned around the middle of [first, last], the ends landing exactly on each other.
fn mirrored_in(t: f32, first: f32, last: f32) -> f32 {
    if t == first {
        last
    } else if t == last {
        first
    } else {
        (first + last - t).clamp(first, last)
    }
}

/// Keys and markers copied from the timeline. Times are offsets from the earliest one copied,
/// so they paste at the cursor.
#[derive(Clone, Debug, PartialEq)]
pub struct CopiedKeys {
    pub tracks: Vec<CopiedTrack>,
    pub events: Vec<AnimationEvent>,
}

/// The copied keys of one piece. The name finds the same piece in another copy of the model.
#[derive(Clone, Debug, PartialEq)]
pub struct CopiedTrack {
    pub target: Id,
    pub name: String,
    pub keys: Vec<Keyframe>,
}

/// The selected keys and markers, timed from the earliest of them; None when nothing selected
/// is in the clip.
pub fn copy_keys(clip: &Clip, scene: &Scene, selection: &KeySelection) -> Option<CopiedKeys> {
    let keys = selection.resolve(clip);
    let events = selection.resolve_events(clip);
    let origin = selected_times(clip, &keys, &events)
        .into_iter()
        .reduce(f32::min)?;
    let tracks = by_track(&keys)
        .into_iter()
        .map(|(track, chosen)| {
            let track = &clip.tracks[track];
            CopiedTrack {
                target: track.target.clone(),
                name: scene
                    .entity(&track.target)
                    .map(|e| e.name.clone())
                    .unwrap_or_default(),
                keys: chosen
                    .into_iter()
                    .map(|k| Keyframe {
                        time: (track.keyframes[k].time - origin).max(0.),
                        ..track.keyframes[k].clone()
                    })
                    .collect(),
            }
        })
        .collect();
    let events = events
        .into_iter()
        .map(|e| AnimationEvent {
            time: (clip.events[e].time - origin).max(0.),
            name: clip.events[e].name.clone(),
        })
        .collect();
    Some(CopiedKeys { tracks, events })
}

/// Writes copied keys and markers at `at` plus their offsets and returns what was pasted.
/// A copy of one piece's keys goes to `onto` when given (the piece chosen on the timeline);
/// otherwise each track goes to the same piece among those of `owner`, or else to the one
/// piece of the same name there, and tracks that find none are left out. A pasted key replaces
/// a key of its track at the same instant, as recording does, and takes the piece's own pivot;
/// a pasted marker landing on a marker of the same name at the same instant is that marker.
/// The clip never grows: a paste past its end is refused.
pub fn paste_keys(
    clip: &mut Clip,
    scene: &Scene,
    owner: &str,
    copied: &CopiedKeys,
    at: f32,
    onto: Option<&str>,
) -> Result<KeySelection, String> {
    if copied.tracks.iter().all(|t| t.keys.is_empty()) && copied.events.is_empty() {
        return Err("Nada copiado.".into());
    }
    let at = if at.is_finite() { at.max(0.) } else { 0. };
    let reach = copied
        .tracks
        .iter()
        .flat_map(|t| t.keys.iter().map(|k| k.time))
        .chain(copied.events.iter().map(|e| e.time))
        .fold(0_f32, f32::max);
    if at + reach > clip.duration + SAME_INSTANT {
        return Err(format!(
            "Os quadros colados passariam do fim da animação ({} s).",
            seconds_text(clip.duration)
        ));
    }
    let scope = scope(scene, owner);
    let tracks: Vec<&CopiedTrack> = copied
        .tracks
        .iter()
        .filter(|t| !t.keys.is_empty())
        .collect();
    let mut targets: Vec<(Id, &CopiedTrack)> = Vec::new();
    for track in &tracks {
        let target = match onto {
            Some(onto) if tracks.len() == 1 && scope.iter().any(|s| s == onto) => {
                Some(onto.to_owned())
            }
            _ => match_piece(scene, &scope, &track.target, &track.name),
        };
        if let Some(target) = target
            && !targets.iter().any(|(t, _)| *t == target)
        {
            targets.push((target, track));
        }
    }
    if !tracks.is_empty() && targets.is_empty() {
        return Err(format!(
            "Nenhuma das peças copiadas existe em {}.",
            piece_name(scene, owner)
        ));
    }
    let duration = clip.duration;
    let mut next = clip.clone();
    let mut pasted = Vec::new();
    for (target, track) in targets {
        let pivot = scene.entity(&target).map(|e| e.transform.pivot);
        for key in &track.keys {
            let mut key = key.clone();
            key.time = (at + key.time).min(duration);
            if let Some(pivot) = pivot {
                key.transform.pivot = pivot;
            }
            pasted.push(KeyRef {
                target: target.clone(),
                time: key.time,
            });
            next.insert_key(&target, key);
        }
    }
    let mut events = Vec::new();
    for event in &copied.events {
        let time = (at + event.time).min(duration);
        // A marker landing on a marker of its name is that marker, as a key landing on a key
        // replaces it: two would fire twice and could not be told apart.
        if let Some(existing) = next
            .events
            .iter()
            .find(|e| e.name == event.name && (e.time - time).abs() < SAME_INSTANT)
        {
            events.push(event_ref(existing));
            continue;
        }
        let event = AnimationEvent {
            time,
            name: event.name.clone(),
        };
        events.push(event_ref(&event));
        next.events.push(event);
    }
    next.events.sort_by(|a, b| a.time.total_cmp(&b.time));
    check_times(&next)?;
    *clip = next;
    Ok(KeySelection::new(pasted, events))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::{Track, sample_track};
    use crate::document::Transform;

    fn key(time: f32, interpolation: Interpolation) -> Keyframe {
        Keyframe {
            time,
            transform: Transform::default(),
            interpolation,
        }
    }

    #[test]
    fn seconds_read_with_commas() {
        assert_eq!(seconds_text(0.5), "0,5");
        assert_eq!(seconds_text(1.0), "1");
        assert_eq!(seconds_text(1.0 / 60.0), "0,017");
        assert_eq!(seconds_text(3600.0), "3600");
    }

    #[test]
    fn a_reference_takes_the_nearest_key_once() {
        let mut clip = Clip::new("c");
        clip.tracks.push(Track {
            target: "a".into(),
            keyframes: vec![
                key(0.5, Interpolation::Linear),
                key(0.500004, Interpolation::Linear),
            ],
        });
        let selection = KeySelection::new(
            vec![
                KeyRef {
                    target: "a".into(),
                    time: 0.500003,
                },
                KeyRef {
                    target: "a".into(),
                    time: 0.500004,
                },
            ],
            Vec::new(),
        );
        // Both references are within an instant of each other and collapse into one.
        assert_eq!(selection.key_count(), 1);
        assert_eq!(selection.resolve(&clip), vec![(0, 1)]);
    }

    #[test]
    fn toggling_twice_gives_back_the_selection() {
        let mut a = KeySelection::key("a", 0.1);
        a.add(&KeySelection::event(0.2, "Passo"));
        let before = a.clone();
        let other = KeySelection::new(
            vec![KeyRef {
                target: "a".into(),
                time: 0.1,
            }],
            vec![EventRef {
                time: 0.3,
                name: "Fim".into(),
            }],
        );
        a.toggle(&other);
        assert!(!a.contains("a", 0.1));
        assert!(a.contains_event(0.3, "Fim"));
        a.toggle(&other);
        assert_eq!(a, before);
    }

    #[test]
    fn a_held_segment_of_equal_keys_keeps_its_flag() {
        use Interpolation::{Hold, Linear};
        let mut keys = vec![
            key(0., Hold),
            key(0.2, Linear),
            key(0.5, Linear),
            key(1., Linear),
        ];
        assert_eq!(reverse_run(&mut keys, 0, 3, |t| 1. - t), 3);
        let times: Vec<_> = keys.iter().map(|k| k.time).collect();
        let flags: Vec<_> = keys.iter().map(|k| k.interpolation).collect();
        // 0→0.2 was held, and now 0.8→1 is; both keys are equal, so nothing jumps.
        assert_eq!(times, vec![0., 0.5, 0.8, 1.]);
        assert_eq!(flags, vec![Linear, Linear, Hold, Linear]);
        reverse_run(&mut keys, 0, 3, |t| 1. - t);
        let flags: Vec<_> = keys.iter().map(|k| k.interpolation).collect();
        assert_eq!(flags, vec![Hold, Linear, Linear, Linear]);
    }

    #[test]
    fn a_held_segment_plays_backwards() {
        use Interpolation::{Hold, Linear};
        let posed = |time: f32, x: f32, interpolation| Keyframe {
            time,
            transform: Transform {
                position: [x, 0., 0.],
                ..Transform::default()
            },
            interpolation,
        };
        let original = Track {
            target: "a".into(),
            keyframes: vec![
                posed(0., 0., Hold),
                posed(0.2, 1., Linear),
                posed(0.5, 2., Linear),
                posed(1., 3., Linear),
            ],
        };
        let mut turned = original.clone();
        let end = reverse_run(&mut turned.keyframes, 0, 3, |t| 1. - t);
        // The held segment gained the key that holds its pose from its start.
        assert_eq!(end, 4);
        let held = &turned.keyframes[3];
        assert!((held.time - (0.8 + FRAME)).abs() < 1e-6);
        assert_eq!((held.transform.position[0], held.interpolation), (0., Hold));
        assert_eq!(turned.keyframes[2].interpolation, Linear);
        for frame in 0..=60 {
            let t = frame as f32 * FRAME;
            if (1. - t - 0.2).abs() < 1e-4 {
                // The jump itself, which a rounding of t puts on either side.
                continue;
            }
            let a = sample_track(&turned, t).unwrap().position[0];
            let b = sample_track(&original, 1. - t).unwrap().position[0];
            assert!((a - b).abs() < 1e-4, "{t}: {a} {b}");
        }
        // Mid-segment, k0's pose is held, not k1's.
        assert_eq!(sample_track(&turned, 0.9).unwrap().position[0], 0.);
    }

    #[test]
    fn a_smooth_track_plays_backwards() {
        let posed = |time: f32, x: f32, y: f32| Keyframe {
            time,
            transform: Transform {
                position: [x, 0., 0.],
                rotation: [0., y, 0.],
                ..Transform::default()
            },
            interpolation: Interpolation::Smooth,
        };
        let open = vec![
            posed(0., 0., 0.),
            posed(0.3, 2., 0.5),
            posed(0.6, -1., 1.),
            posed(0.9, 3., 4.),
        ];
        let closed = vec![
            posed(0., 0., 0.),
            posed(0.3, 2., 0.5),
            posed(0.7, -1., 3.),
            posed(1., 0., std::f32::consts::TAU),
        ];
        for keyframes in [open, closed] {
            let mut clip = Clip::new("ida");
            clip.tracks.push(Track {
                target: "a".into(),
                keyframes,
            });
            let original = clip.tracks[0].clone();
            reverse_clip(&mut clip).unwrap();
            let turned = &clip.tracks[0];
            assert!(
                turned
                    .keyframes
                    .iter()
                    .all(|k| k.interpolation == Interpolation::Smooth)
            );
            for step in 0..=100 {
                let t = step as f32 / 100.;
                let (a, b) = (
                    sample_track(turned, t).unwrap(),
                    sample_track(&original, 1. - t).unwrap(),
                );
                assert!((a.position[0] - b.position[0]).abs() < 1e-4, "{t}");
                assert!((a.rotation[1] - b.rotation[1]).abs() < 1e-4, "{t}");
            }
        }
    }
}
