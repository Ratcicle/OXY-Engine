//! The keys of an animation as the Estúdio's timeline edits them, for the editor and the agents
//! alike: which pieces a pose is of, which tracks turn the long way, what a mirror tells, and
//! the edits an agent names as data ([`KeyEdit`]) on the keys it names ([`Keys`]), each one the
//! core call the timeline's menus make.
use crate::{
    animation::{
        Clip, Interpolation, SAME_INSTANT, Snap,
        keys::{
            self as clip_keys, KeyRef, KeySelection, change_speed, delete_keys, duplicate_keys,
            move_keys, reverse_clip, reverse_keys, scale_keys, seconds_text,
        },
        mirror::{self, Pairing},
        pose::{self, pose_at},
    },
    command::KeyInterpolation,
    document::{Id, Scene},
    studio::mesh::AxisName,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value as Json, json};

/// How many keys one `keys` list may name.
pub const MAX_LISTED: usize = 4096;
/// The slowest and the fastest an animation may play, as the Velocidade dialog allows (10% to
/// 1000%).
pub const SPEEDS: (f32, f32) = (0.1, 10.);
/// How far a time an agent gives may sit from the key it means: the MCP reads round times to
/// 4 decimals (5e-5 s at most), so a key on the 60 fps grid read as 0.1167 still finds the key
/// at 7/60. Wider than [`SAME_INSTANT`], narrower than any two keys a frame apart.
pub const GIVEN: f32 = 1e-4;
/// The forms `keys` takes, as messages give them.
const FORMS: &str = "[{target, time}…], {all: true}, {column: t}, {before: t}, {after: t} ou \
    {targets: [peças]}";

/// Who the poses are for: the selected pieces of `owner`, or else every piece of it that the
/// clip animates.
pub fn pose_pieces(scene: &Scene, clip: &Clip, owner: &str, selected: &[Id]) -> Vec<Id> {
    let scope = scene.descendants(owner);
    let chosen: Vec<Id> = selected
        .iter()
        .filter(|id| scope.contains(id))
        .cloned()
        .collect();
    if !chosen.is_empty() {
        return chosen;
    }
    scope
        .into_iter()
        .filter(|id| clip.tracks.iter().any(|t| &t.target == id))
        .collect()
}

/// The pieces of `owner` whose tracks have a turn of more than half a turn that plays the
/// short way.
pub fn long_turn_targets(clip: &Clip, scene: &Scene, owner: &str) -> Vec<Id> {
    let scope = scene.descendants(owner);
    clip.tracks
        .iter()
        .filter(|t| scope.contains(&t.target) && !pose::long_turns(t).is_empty())
        .map(|t| t.target.clone())
        .collect()
}

/// Gives every selected key `interpolation` (Até o próximo) and answers how many changed.
pub fn set_interpolation(
    clip: &mut Clip,
    selection: &KeySelection,
    interpolation: Interpolation,
) -> Result<usize, String> {
    let found = selection.resolve(clip);
    if found.is_empty() {
        return Err("Selecione quadros-chave primeiro.".into());
    }
    for &(track, key) in &found {
        clip.tracks[track].keyframes[key].interpolation = interpolation;
    }
    Ok(found.len())
}

/// The words that tell the two sides of `a` and `b` apart ("Esq" and "Dir" for "Braço Esq"
/// and "Braço Dir").
fn side_words(a: &str, b: &str) -> Option<(String, String)> {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..]
        .iter()
        .rev()
        .zip(b[start..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let left: String = a[start..a.len() - end].iter().collect();
    let right: String = b[start..b.len() - end].iter().collect();
    (!left.trim().is_empty() && !right.trim().is_empty())
        .then(|| (left.trim().to_owned(), right.trim().to_owned()))
}

/// What a mirror tells: which sides changed places and which pieces have no partner.
pub fn mirror_note(pairs: &[(String, String)], unpaired: &[String]) -> String {
    let mut note = match pairs.first().and_then(|(a, b)| side_words(a, b)) {
        Some((a, b)) => format!("{a} e {b} trocaram de lado."),
        None => "Espelhada.".to_owned(),
    };
    if !unpaired.is_empty() {
        note.push_str(&format!(" Sem par: {}.", unpaired.join(", ")));
    }
    note
}

/// The names of the pairs among `pieces` (each pair once) and of the pieces off the plane with
/// no partner.
pub fn pairs_and_unpaired(
    scene: &Scene,
    pairing: &Pairing,
    pieces: &[Id],
) -> (Vec<(String, String)>, Vec<String>) {
    let name = |id: &str| scene.entity(id).map(|e| e.name.clone()).unwrap_or_default();
    let mut pairs = Vec::new();
    for id in pieces {
        let partner = pairing.partner(id);
        if partner != id
            && !pairs
                .iter()
                .any(|(a, _): &(String, String)| *a == name(partner))
        {
            pairs.push((name(id), name(partner)));
        }
    }
    let unpaired = pairing
        .unpaired_off_centre()
        .iter()
        .filter(|id| pieces.contains(id))
        .map(|id| name(id))
        .collect();
    (pairs, unpaired)
}

/// The pieces a mirrored pose is of, as Espelhar pose takes them: the chosen pieces, or else
/// every animated piece and its partner, so the two sides swap.
pub fn mirror_pieces(
    scene: &Scene,
    clip: &Clip,
    owner: &str,
    chosen: &[Id],
    pairing: &Pairing,
) -> Vec<Id> {
    let mut pieces = pose_pieces(scene, clip, owner, chosen);
    if chosen.is_empty() {
        let partners: Vec<Id> = pieces
            .iter()
            .map(|id| pairing.partner(id).to_owned())
            .collect();
        for partner in partners {
            if !pieces.contains(&partner) {
                pieces.push(partner);
            }
        }
    }
    pieces
}

/// One key an agent names: the piece it animates ("self" for the owner, an ID or a name of a
/// piece under it) and its time in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyAt {
    pub target: Id,
    pub time: f32,
}

/// The keys (and markers) of the animation an edit takes, as an agent names them.
#[derive(Clone, Debug, PartialEq)]
pub enum Keys {
    /// These keys, each of which must exist (within [`GIVEN`] of its time).
    Listed(Vec<KeyAt>),
    /// Every key of the owner's pieces and every marker (Selecionar tudo).
    All,
    /// Every key and marker at this time, within [`GIVEN`] (Selecionar coluna).
    Column(f32),
    /// Every key and marker up to this time, it included.
    Before(f32),
    /// Every key and marker from this time on, it included.
    After(f32),
    /// Every key of these pieces, markers left out.
    Targets(Vec<Id>),
}

impl Keys {
    /// Reads `keys` as an agent writes it.
    pub fn parse(value: &Json) -> Result<Self, String> {
        let wrong = || format!("keys tem uma destas formas: {FORMS}");
        let seconds = |value: &Json, field: &str| {
            value
                .as_f64()
                .map(|t| t as f32)
                .filter(|t| t.is_finite())
                .ok_or_else(|| format!("keys: {field} precisa ser um número de segundos"))
        };
        match value {
            Json::Array(items) => {
                if items.is_empty() {
                    return Err(format!("keys está vazia; use uma destas formas: {FORMS}"));
                }
                if items.len() > MAX_LISTED {
                    return Err(format!(
                        "keys lista até {MAX_LISTED} quadros; recebeu {}",
                        items.len()
                    ));
                }
                items
                    .iter()
                    .map(|item| {
                        let Json::Object(map) = item else {
                            return Err(wrong());
                        };
                        if let Some(other) = map.keys().find(|k| *k != "target" && *k != "time") {
                            return Err(format!(
                                "Um quadro de keys tem só target e time; recebeu {other}"
                            ));
                        }
                        let target = map
                            .get("target")
                            .and_then(Json::as_str)
                            .ok_or("Cada quadro de keys precisa de target: \"self\" ou a peça")?;
                        let time = seconds(map.get("time").unwrap_or(&Json::Null), "time")?;
                        Ok(KeyAt {
                            target: target.into(),
                            time,
                        })
                    })
                    .collect::<Result<_, _>>()
                    .map(Self::Listed)
            }
            Json::Object(map) => {
                let mut fields = map.iter();
                let (Some((key, value)), None) = (fields.next(), fields.next()) else {
                    return Err(format!("keys tem uma forma só: {FORMS}"));
                };
                match key.as_str() {
                    "all" if value == &json!(true) => Ok(Self::All),
                    "all" => Err("keys: all só aceita true".into()),
                    "column" => seconds(value, "column").map(Self::Column),
                    "before" => seconds(value, "before").map(Self::Before),
                    "after" => seconds(value, "after").map(Self::After),
                    "targets" => {
                        let targets: Option<Vec<Id>> = value.as_array().map(|items| {
                            items
                                .iter()
                                .filter_map(|i| i.as_str().map(str::to_owned))
                                .collect()
                        });
                        match targets {
                            Some(targets)
                                if !targets.is_empty()
                                    && Some(targets.len()) == value.as_array().map(Vec::len) =>
                            {
                                Ok(Self::Targets(targets))
                            }
                            _ => Err("keys: targets é uma lista de peças (\"self\", IDs ou \
                                      nomes)"
                                .into()),
                        }
                    }
                    _ => Err(format!(
                        "keys não conhece {key}; use uma destas formas: {FORMS}"
                    )),
                }
            }
            _ => Err(wrong()),
        }
    }

    /// `keys` as an agent writes it: what [`Keys::parse`] reads back.
    pub fn to_json(&self) -> Json {
        match self {
            Self::Listed(keys) => Json::Array(
                keys.iter()
                    .map(|k| json!({"target": k.target, "time": k.time}))
                    .collect(),
            ),
            Self::All => json!({"all": true}),
            Self::Column(t) => json!({"column": t}),
            Self::Before(t) => json!({"before": t}),
            Self::After(t) => json!({"after": t}),
            Self::Targets(targets) => {
                Json::Object(Map::from_iter([("targets".to_owned(), json!(targets))]))
            }
        }
    }
}

impl Serialize for Keys {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for Keys {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Json::deserialize(deserializer)?;
        Self::parse(&value).map_err(serde::de::Error::custom)
    }
}

/// The channels of a recorded key an agent gives; those left out are the pose the clip shows
/// at that time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoseSpec {
    /// Local position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 3]>,
    /// Local rotation in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<[f32; 3]>,
}

fn axis_x() -> AxisName {
    AxisName::X
}

/// One edit of an animation's keys, as `edit_keys` takes it (`type` tells which). Times are
/// seconds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum KeyEdit {
    /// Mover: the keys `by` seconds later (earlier when negative), held within the clip.
    Move { by: f32 },
    /// Esticar: t' = pivot + (t − pivot)·factor, around the first key by default.
    Scale {
        factor: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pivot: Option<f32>,
    },
    /// Excluir.
    Delete,
    /// Duplicar: a copy one frame after the keys end.
    Duplicate,
    /// Inverter a seleção.
    Reverse,
    /// Inverter animação: the whole clip back to front.
    ReverseClip,
    /// Velocidade: `speed` times as fast (0.1 to 10), the whole clip, or only `keys` when given.
    Speed { speed: f32 },
    /// Até o próximo of every key.
    Interpolation { value: KeyInterpolation },
    /// + Quadro-chave: `target`'s key at `time`, over the key there.
    Record {
        target: Id,
        time: f32,
        #[serde(default)]
        transform: PoseSpec,
    },
    /// Copiar pose at `from_time` and Colar pose at `at`.
    PastePose {
        from_time: f32,
        at: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pieces: Option<Vec<Id>>,
    },
    /// Espelhar pose at `time`.
    MirrorPose {
        time: f32,
        #[serde(default = "axis_x")]
        axis: AxisName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pieces: Option<Vec<Id>>,
    },
    /// Espelhar animação.
    MirrorClip {
        #[serde(default = "axis_x")]
        axis: AxisName,
    },
    /// Dividir voltas longas.
    SplitLongTurns,
}

impl KeyEdit {
    /// The `type` as written in JSON.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Move { .. } => "move",
            Self::Scale { .. } => "scale",
            Self::Delete => "delete",
            Self::Duplicate => "duplicate",
            Self::Reverse => "reverse",
            Self::ReverseClip => "reverse_clip",
            Self::Speed { .. } => "speed",
            Self::Interpolation { .. } => "interpolation",
            Self::Record { .. } => "record",
            Self::PastePose { .. } => "paste_pose",
            Self::MirrorPose { .. } => "mirror_pose",
            Self::MirrorClip { .. } => "mirror_clip",
            Self::SplitLongTurns => "split_long_turns",
        }
    }
    /// What it does with `keys`.
    fn reads(&self) -> Reads {
        match self {
            Self::Move { .. }
            | Self::Scale { .. }
            | Self::Delete
            | Self::Duplicate
            | Self::Reverse
            | Self::Interpolation { .. } => Reads::Needs,
            Self::Speed { .. } | Self::SplitLongTurns => Reads::May,
            _ => Reads::Never,
        }
    }
}

enum Reads {
    Needs,
    May,
    Never,
}

/// The name of `id` in `scene`, for messages (never its ID).
fn name(scene: &Scene, id: &str) -> String {
    scene
        .entity(id)
        .map_or_else(|| "uma peça".to_owned(), |e| e.name.clone())
}

/// The piece of `owner` that `given` names: "self" the owner, the ID of a piece under it (the
/// owner included), or else the name (in any case, without the spaces around it) of exactly one
/// of them.
pub fn piece(scene: &Scene, owner: &str, given: &str) -> Result<Id, String> {
    if given == "self" {
        return Ok(owner.into());
    }
    let scope = scene.descendants(owner);
    if scope.iter().any(|id| id == given) {
        return Ok(given.into());
    }
    let wanted = given.trim().to_lowercase();
    let named: Vec<&Id> = scope
        .iter()
        .filter(|id| {
            scene
                .entity(id)
                .is_some_and(|e| e.name.trim().to_lowercase() == wanted)
        })
        .collect();
    match named.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(format!(
            "{given} não é uma peça de {} (o próprio objeto é \"self\")",
            name(scene, owner)
        )),
        many => Err(format!(
            "{} peças de {} se chamam {given}; use o ID de uma delas",
            many.len(),
            name(scene, owner)
        )),
    }
}

/// The exact time of `target`'s key that `time`, as an agent gives it, means: the nearest one
/// within [`SAME_INSTANT`], or else the only one within [`GIVEN`]. `None` when there is none;
/// refused when two keys sit within [`GIVEN`] and neither is the time given.
fn given_key(clip: &Clip, scene: &Scene, target: &str, time: f32) -> Result<Option<f32>, String> {
    let near = |within: f32| {
        let mut times: Vec<f32> = clip
            .tracks
            .iter()
            .filter(|t| t.target == target)
            .flat_map(|t| t.keyframes.iter().map(|k| k.time))
            .filter(|t| (t - time).abs() <= within)
            .collect();
        times.sort_by(|a, b| (a - time).abs().total_cmp(&(b - time).abs()));
        times.dedup_by(|a, b| (*a - *b).abs() < SAME_INSTANT);
        times
    };
    if let Some(&exact) = near(SAME_INSTANT).first() {
        return Ok(Some(exact));
    }
    match near(GIVEN).as_slice() {
        [] => Ok(None),
        [one] => Ok(Some(*one)),
        many => Err(format!(
            "{} tem {} quadros a menos de 0,0001 s de {} s na animação {}; dê o tempo exato de \
             um deles",
            name(scene, target),
            many.len(),
            seconds_text(time),
            clip.name
        )),
    }
}

/// Every key of the pieces of `owner` and every marker whose time `keep` takes.
fn select_times(
    clip: &Clip,
    scene: &Scene,
    owner: &str,
    keep: impl Fn(f32) -> bool,
) -> KeySelection {
    let all = clip_keys::select_all(clip, scene, owner);
    KeySelection::new(
        all.keys()
            .iter()
            .filter(|k| keep(k.time))
            .cloned()
            .collect(),
        all.events()
            .iter()
            .filter(|e| keep(e.time))
            .cloned()
            .collect(),
    )
}

/// The keys `keys` names in `clip`: never empty; a listed key must exist. Times match within
/// [`GIVEN`], so a time read rounded from the MCP still names its key.
fn selection(clip: &Clip, scene: &Scene, owner: &str, keys: &Keys) -> Result<KeySelection, String> {
    let chosen = match keys {
        Keys::Listed(listed) => {
            let mut found = Vec::with_capacity(listed.len());
            for key in listed {
                let target = piece(scene, owner, &key.target)?;
                let Some(time) = given_key(clip, scene, &target, key.time)? else {
                    return Err(format!(
                        "{} não tem quadro em {} s na animação {}",
                        name(scene, &target),
                        seconds_text(key.time),
                        clip.name
                    ));
                };
                found.push(KeyRef { target, time });
            }
            KeySelection::new(found, Vec::new())
        }
        Keys::All => clip_keys::select_all(clip, scene, owner),
        Keys::Column(at) => select_times(clip, scene, owner, |t| (t - at).abs() <= GIVEN),
        Keys::Before(cursor) => select_times(clip, scene, owner, |t| t <= cursor + GIVEN),
        Keys::After(cursor) => select_times(clip, scene, owner, |t| t >= cursor - GIVEN),
        Keys::Targets(targets) => {
            let targets = targets
                .iter()
                .map(|t| piece(scene, owner, t))
                .collect::<Result<Vec<_>, _>>()?;
            clip_keys::select_box(clip, scene, owner, &targets, false, 0., clip.duration)
        }
    };
    if chosen.is_empty() {
        return Err(format!(
            "keys não pegou nenhum quadro da animação {}",
            clip.name
        ));
    }
    Ok(chosen)
}

/// The pieces `given` names, each a piece of `owner`.
fn pieces(scene: &Scene, owner: &str, given: Option<&[Id]>) -> Result<Vec<Id>, String> {
    let mut found: Vec<Id> = Vec::new();
    for text in given.unwrap_or_default() {
        let id = piece(scene, owner, text)?;
        if !found.contains(&id) {
            found.push(id);
        }
    }
    Ok(found)
}

fn finite(value: f32, field: &str) -> Result<f32, String> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(format!("edit_keys: {field} precisa ser um número"))
    }
}

/// `time` as a time of `clip`, refused outside it.
fn within(clip: &Clip, time: f32, field: &str) -> Result<f32, String> {
    let time = finite(time, field)?;
    if time < -SAME_INSTANT || time > clip.duration + SAME_INSTANT {
        return Err(format!(
            "{field} {} s fica fora da animação {}, que dura {} s",
            seconds_text(time),
            clip.name,
            seconds_text(clip.duration)
        ));
    }
    Ok(time.clamp(0., clip.duration))
}

/// Applies `edit` to `clip`, an animation of `owner` in `scene`, on the keys `keys` names, as
/// the timeline's menus do; `snap` puts moved, stretched and recorded times on the frame grid,
/// as the timeline does without Alt. Answers what it tells as it is. A refusal leaves `clip` as
/// it was.
pub fn edit(
    clip: &mut Clip,
    scene: &Scene,
    owner: &str,
    keys: Option<&Keys>,
    edit: &KeyEdit,
    snap: bool,
) -> Result<Vec<String>, String> {
    let kind = edit.name();
    let chosen = match (edit.reads(), keys) {
        (Reads::Needs, None) => {
            return Err(format!(
                "edit_keys {kind} precisa de keys: os quadros que ele muda ({FORMS})"
            ));
        }
        (Reads::Never, Some(_)) => {
            return Err(format!(
                "edit_keys {kind} não usa keys: tire keys (o que ele pega vem nos campos do edit)"
            ));
        }
        (_, Some(keys)) => Some(selection(clip, scene, owner, keys)?),
        (_, None) => None,
    };
    let grid = if snap { Snap::Frames } else { Snap::Free };
    let mut next = clip.clone();
    let mut notes = Vec::new();
    match edit {
        KeyEdit::Move { by } => {
            let by = finite(*by, "by")?;
            let chosen = chosen.unwrap_or_default();
            let (first, _) = chosen.span(&next).unwrap_or((0., 0.));
            let moved = move_keys(&mut next, scene, &chosen, first, by, grid)?;
            let wanted = grid.apply(first + by) - first;
            let shifted = moved.span(&next).map_or(0., |(now, _)| now - first);
            if (shifted - wanted).abs() > 1e-4 {
                notes.push(format!(
                    "Os quadros andaram {} s em vez de {} s, para ficar dentro da animação",
                    seconds_text(shifted),
                    seconds_text(wanted)
                ));
            }
        }
        KeyEdit::Scale { factor, pivot } => {
            let chosen = chosen.unwrap_or_default();
            let pivot = match pivot {
                Some(pivot) => finite(*pivot, "pivot")?,
                None => chosen.span(&next).map_or(0., |(first, _)| first),
            };
            scale_keys(&mut next, scene, &chosen, pivot, *factor, grid)?;
        }
        KeyEdit::Delete => {
            delete_keys(&mut next, &chosen.unwrap_or_default())?;
        }
        KeyEdit::Duplicate => {
            duplicate_keys(&mut next, scene, owner, &chosen.unwrap_or_default())?;
        }
        KeyEdit::Reverse => {
            reverse_keys(&mut next, scene, &chosen.unwrap_or_default())?;
        }
        KeyEdit::ReverseClip => reverse_clip(&mut next)?,
        KeyEdit::Speed { speed } => {
            let speed = finite(*speed, "speed")?;
            if !(SPEEDS.0 - 1e-6..=SPEEDS.1 + 1e-6).contains(&speed) {
                return Err(format!(
                    "edit_keys speed vai de 0,1 a 10 (10% a 1000%); recebeu {}",
                    seconds_text(speed)
                ));
            }
            match chosen {
                Some(chosen) => {
                    let (first, _) = chosen.span(&next).unwrap_or((0., 0.));
                    scale_keys(&mut next, scene, &chosen, first, 1. / speed, grid)?;
                }
                None => {
                    change_speed(&mut next, scene, speed, grid)?;
                    notes.push(format!(
                        "A animação {} agora dura {} s",
                        next.name,
                        seconds_text(next.duration)
                    ));
                }
            }
        }
        KeyEdit::Interpolation { value } => {
            set_interpolation(&mut next, &chosen.unwrap_or_default(), (*value).into())?;
        }
        KeyEdit::Record {
            target,
            time,
            transform,
        } => {
            let target = piece(scene, owner, target)?;
            let given = within(&next, *time, "time")?;
            // Over the key the agent read (rounded) at that time, at its exact time, rather
            // than a twin a few microseconds from it.
            let time = match given_key(&next, scene, &target, given)? {
                Some(exact) => exact,
                None => grid.apply(given).clamp(0., next.duration),
            };
            let mut posed = pose_at(scene, &next, std::slice::from_ref(&target), time)
                .pieces
                .pop()
                .map(|piece| piece.transform)
                .ok_or_else(|| format!("{} não está na cena", name(scene, &target)))?;
            if let Some(position) = transform.position {
                check(&position, "position")?;
                posed.position = position;
            }
            if let Some(rotation) = transform.rotation {
                check(&rotation, "rotation")?;
                posed.rotation = rotation.map(f32::to_radians);
            }
            if let Some(scale) = transform.scale {
                check(&scale, "scale")?;
                if scale.iter().any(|v| v.abs() < 0.0001) {
                    return Err("Escala não pode ser zero".into());
                }
                posed.scale = scale;
            }
            let new_track = next
                .tracks
                .iter()
                .find(|t| t.target == target)
                .is_none_or(|t| t.keyframes.is_empty());
            let at = pose::record_key(&mut next, &target, time, posed);
            if new_track && at > SAME_INSTANT {
                notes.push(format!(
                    "{} não tinha quadros em {}: até o próximo quadro, a peça fica nesta pose \
                     desde o começo",
                    name(scene, &target),
                    next.name
                ));
            }
        }
        KeyEdit::PastePose {
            from_time,
            at,
            pieces: given,
        } => {
            let from_time = within(&next, *from_time, "from_time")?;
            let at = within(&next, *at, "at")?;
            let given = pieces(scene, owner, given.as_deref())?;
            let chosen = pose_pieces(scene, &next, owner, &given);
            if chosen.is_empty() {
                return Err(format!(
                    "A animação {} não anima nenhuma peça de {}: diga as peças em pieces",
                    next.name,
                    name(scene, owner)
                ));
            }
            let copied = pose_at(scene, &next, &chosen, from_time);
            pose::paste_pose(&mut next, scene, owner, &copied, &[], at)?;
        }
        KeyEdit::MirrorPose {
            time,
            axis,
            pieces: given,
        } => {
            let time = within(&next, *time, "time")?;
            let given = pieces(scene, owner, given.as_deref())?;
            let pairing = mirror::pair_pieces(scene, owner, axis.axis());
            let chosen = mirror_pieces(scene, &next, owner, &given, &pairing);
            if chosen.is_empty() {
                return Err("A animação não tem quadros para espelhar.".into());
            }
            let (pairs, unpaired) = pairs_and_unpaired(scene, &pairing, &chosen);
            let shown = pose_at(scene, &next, &chosen, time);
            let mirrored = mirror::mirror_pose(scene, owner, &shown, &pairing, axis.axis())?;
            pose::paste_pose(&mut next, scene, owner, &mirrored, &[], time)?;
            notes.push(mirror_note(&pairs, &unpaired));
        }
        KeyEdit::MirrorClip { axis } => {
            let pairing = mirror::pair_pieces(scene, owner, axis.axis());
            let animated: Vec<Id> = next.tracks.iter().map(|t| t.target.clone()).collect();
            let (pairs, _) = pairs_and_unpaired(scene, &pairing, &animated);
            let report = mirror::mirror_clip(&mut next, scene, owner, axis.axis())?;
            let mut note = mirror_note(&pairs, &report.unpaired);
            if !report.outside.is_empty() {
                note.push_str(&format!(
                    " Fora do modelo, ficaram como estavam: {}.",
                    report.outside.join(", ")
                ));
            }
            notes.push(note);
        }
        KeyEdit::SplitLongTurns => {
            let mut targets = long_turn_targets(&next, scene, owner);
            if let Some(chosen) = &chosen {
                targets.retain(|t| chosen.keys().iter().any(|k| &k.target == t));
            }
            if targets.is_empty() {
                return Err("Nenhuma volta passa de 180°.".into());
            }
            let mut added = 0;
            for target in &targets {
                added += pose::split_long_turns(&mut next, scene, target)?;
            }
            notes.push(format!("{added} quadros novos dividem as voltas longas."));
        }
    }
    *clip = next;
    Ok(notes)
}

fn check(values: &[f32; 3], field: &str) -> Result<(), String> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(format!(
            "edit_keys record: transform.{field} precisa de números"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::Keyframe;
    use crate::document::{Entity, Primitive, SceneKind, Transform};

    #[test]
    fn a_mirror_tells_the_sides_and_the_pieces_without_a_partner() {
        let pairs = vec![("Braço Esq".to_owned(), "Braço Dir".to_owned())];
        assert_eq!(
            mirror_note(&pairs, &["Cauda".to_owned()]),
            "Esq e Dir trocaram de lado. Sem par: Cauda."
        );
        assert_eq!(mirror_note(&[], &[]), "Espelhada.");
        assert_eq!(
            side_words("ArmL", "ArmR"),
            Some(("L".to_owned(), "R".to_owned()))
        );
        assert_eq!(side_words("Mão", "Mão"), None);
        assert_eq!(
            mirror_note(&[], &["Cauda".to_owned(), "Espada".to_owned()]),
            "Espelhada. Sem par: Cauda, Espada."
        );
    }

    #[test]
    fn the_poses_are_of_the_selected_pieces_or_of_the_animated_ones() {
        let mut scene = Scene::new("Oficina", SceneKind::ThreeD);
        let root = Entity::new("Boneco", None);
        let mut arm = Entity::new("Braço", Some(Primitive::Cube));
        arm.parent = Some(root.id.clone());
        let mut leg = Entity::new("Perna", Some(Primitive::Cube));
        leg.parent = Some(root.id.clone());
        let outside = Entity::new("Mesa", Some(Primitive::Cube));
        let (root_id, arm_id, leg_id, outside_id) = (
            root.id.clone(),
            arm.id.clone(),
            leg.id.clone(),
            outside.id.clone(),
        );
        scene.entities = vec![root, arm, leg, outside];
        let mut clip = Clip::new("Andar");
        clip.insert_key(
            &leg_id,
            Keyframe {
                time: 0.,
                transform: Transform::default(),
                interpolation: Interpolation::Linear,
            },
        );
        assert_eq!(
            pose_pieces(&scene, &clip, &root_id, &[]),
            std::slice::from_ref(&leg_id)
        );
        assert_eq!(
            pose_pieces(&scene, &clip, &root_id, &[arm_id.clone(), outside_id]),
            std::slice::from_ref(&arm_id)
        );
        // Pieces by "self", ID or name, only under the owner.
        assert_eq!(piece(&scene, &root_id, "self").unwrap(), root_id);
        assert_eq!(piece(&scene, &root_id, " braço ").unwrap(), arm_id);
        assert_eq!(piece(&scene, &root_id, &leg_id).unwrap(), leg_id);
        assert_eq!(
            piece(&scene, &root_id, "Mesa").unwrap_err(),
            "Mesa não é uma peça de Boneco (o próprio objeto é \"self\")"
        );
    }

    #[test]
    fn keys_read_back_as_written_and_refuse_other_forms_in_portuguese() {
        for written in [
            json!([{"target": "self", "time": 0.5}]),
            json!({"all": true}),
            json!({"column": 0.25}),
            json!({"before": 1.0}),
            json!({"after": 0.0}),
            json!({"targets": ["Braço", "self"]}),
        ] {
            let keys = Keys::parse(&written).unwrap();
            assert_eq!(Keys::parse(&keys.to_json()).unwrap(), keys, "{written}");
        }
        for (wrong, message) in [
            (json!([]), "keys está vazia"),
            (json!({"all": false}), "all só aceita true"),
            (json!({"all": true, "column": 1}), "uma forma só"),
            (json!({"column": "a"}), "column precisa ser um número"),
            (json!({"targets": []}), "targets é uma lista"),
            (json!([{"target": "a", "time": 1, "at": 2}]), "recebeu at"),
            (json!({"row": 1}), "keys não conhece row"),
            (json!(3), "keys tem uma destas formas"),
        ] {
            let error = Keys::parse(&wrong).unwrap_err();
            assert!(error.contains(message), "{wrong}: {error}");
        }
    }
}
