//! Where in a command the value a serde message is about lies: the path of the field, such as
//! `steps[5].from[0]`, for the refusal to name it. Serde does not track it through the
//! internally tagged enums the commands are (each command by `op`, each Estúdio edit by
//! `type`): their objects are read whole before the variant is known. So the value is looked
//! for instead: every place in the command that holds what the message says was given (the
//! number, the text, a list, a field name) is changed into a value of its own kind that prints
//! otherwise, all at once and then one at a time, and the command parsed again: the place whose
//! new value the new message names is the one. A place is named only so, never by a guess.
use serde_json::{Map, Number, Value as Json};

/// The most places tried one at a time, past which no field is named: each try parses the
/// whole command again.
const TRIES: usize = 1024;

/// The most values the tries may parse in all, counting each try as the values of the whole
/// command: a command of many points gets fewer tries, so a refusal never takes long to word.
const WORK: usize = 1 << 21;

/// How many places one at a time a command of `size` values may try.
fn tries(size: usize) -> usize {
    (WORK / size.max(1)).clamp(1, TRIES)
}

/// How many values `value` holds, itself included.
fn size(value: &Json) -> usize {
    1 + match value {
        Json::Array(items) => items.iter().map(size).sum(),
        Json::Object(fields) => fields.values().map(size).sum(),
        _ => 0,
    }
}

/// What a serde message says was wrong.
enum Wrong<'a> {
    /// "invalid type: <given>, expected <expected>", or "invalid value: …", or "invalid length
    /// N, expected …" (`length`).
    Given {
        given: Given<'a>,
        expected: &'a str,
    },
    UnknownField(&'a str),
    UnknownVariant(&'a str),
    Missing(&'a str),
}

/// A value as serde names it in a message.
#[derive(Clone, Copy)]
enum Given<'a> {
    Float(f64),
    Integer(&'a str),
    /// A text, as Rust's debug form writes it, quotes and all.
    Text(&'a str),
    Bool(bool),
    Sequence,
    Map,
    Null,
    Length(usize),
}

impl<'a> Wrong<'a> {
    fn parse(message: &'a str) -> Option<Self> {
        let quoted = |rest: &'a str| rest.split('`').next();
        if let Some(rest) = message.strip_prefix("unknown field `") {
            return quoted(rest).map(Self::UnknownField);
        }
        if let Some(rest) = message.strip_prefix("unknown variant `") {
            return quoted(rest).map(Self::UnknownVariant);
        }
        if let Some(rest) = message.strip_prefix("missing field `") {
            return quoted(rest).map(Self::Missing);
        }
        if let Some(rest) = message.strip_prefix("invalid length ") {
            let (length, expected) = rest.split_once(", expected ")?;
            return Some(Self::Given {
                given: Given::Length(length.parse().ok()?),
                expected,
            });
        }
        let rest = message
            .strip_prefix("invalid type: ")
            .or_else(|| message.strip_prefix("invalid value: "))?;
        // A text given may hold ", expected " itself; what serde expects never does.
        let (given, expected) = rest.rsplit_once(", expected ")?;
        let tick = |prefix: &str| {
            given
                .strip_prefix(prefix)
                .and_then(|value| value.strip_prefix('`')?.strip_suffix('`'))
        };
        let given = if let Some(value) = tick("floating point ") {
            Given::Float(value.parse().ok()?)
        } else if let Some(value) = tick("integer ") {
            Given::Integer(value)
        } else if let Some(value) = tick("boolean ") {
            Given::Bool(value.parse().ok()?)
        } else if let Some(value) = given.strip_prefix("string ") {
            Given::Text(value)
        } else {
            match given {
                "sequence" => Given::Sequence,
                "map" => Given::Map,
                "unit value" | "null" => Given::Null,
                _ => return None,
            }
        };
        Some(Self::Given { given, expected })
    }
}

impl Given<'_> {
    fn matches(self, value: &Json) -> bool {
        match (self, value) {
            (Self::Float(x), Json::Number(n)) => {
                !n.is_i64() && !n.is_u64() && n.as_f64() == Some(x)
            }
            (Self::Integer(x), Json::Number(n)) => (n.is_i64() || n.is_u64()) && n.to_string() == x,
            (Self::Text(x), Json::String(s)) => format!("{s:?}") == x,
            (Self::Bool(x), Json::Bool(b)) => x == *b,
            (Self::Sequence, Json::Array(_)) | (Self::Map, Json::Object(_)) => true,
            (Self::Null, Json::Null) => true,
            (Self::Length(n), Json::Array(items)) => items.len() == n,
            _ => false,
        }
    }

    /// The value of the same kind that takes the place of `value`, the `k`-th place tried, and
    /// prints otherwise: a number a hair away, a text with a mark after it, the other boolean,
    /// a list of a wrong length longer or shorter still (as `expected` asks for fewer items or
    /// more, by the number it names). Another list, an object or a null becomes a number of its own, which the same
    /// field refuses in the same words.
    fn changed(self, value: &Json, k: usize, expected: &str) -> Option<Json> {
        let number = |x: f64| Number::from_f64(x).map(Json::Number);
        let mark = || number(1e9 + k as f64 + 0.25);
        if let (Self::Length(given), Json::Array(items)) = (self, value) {
            let mut items = items.clone();
            // "an array of length 3", "2 elements in sequence", or "fewer elements in array".
            let wanted = expected
                .split(' ')
                .find_map(|word| word.parse::<usize>().ok());
            if wanted.is_none_or(|wanted| given > wanted) {
                let last = items.last()?.clone();
                items.extend(std::iter::repeat_n(last, k + 1));
            } else {
                items.truncate(items.len().checked_sub(k + 1)?);
            }
            return Some(Json::Array(items));
        }
        match value {
            Json::Number(n) if n.is_u64() => n.as_u64()?.checked_add(k as u64 + 1).map(Json::from),
            Json::Number(n) if n.is_i64() => {
                let v = n.as_i64()?;
                let step = i64::try_from(k).ok()? + 1;
                (if v < 0 {
                    v.checked_sub(step)
                } else {
                    v.checked_add(step)
                })
                .map(Json::from)
            }
            Json::Number(n) => number(f64::from_bits(n.as_f64()?.to_bits() + k as u64 + 1)),
            Json::String(s) => Some(Json::String(format!("{s}~{k}"))),
            Json::Bool(b) => Some(Json::Bool(!b)),
            Json::Array(_) | Json::Object(_) | Json::Null => mark(),
        }
    }

    /// Whether more than one place can change at once and still tell which one the message
    /// names: two booleans flipped print alike.
    fn all_at_once(self) -> bool {
        !matches!(self, Self::Bool(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Key(String),
    Index(usize),
}

/// The path as the refusal writes it: `steps[5].from[0]`.
fn written(path: &[Step]) -> String {
    let mut text = String::new();
    for step in path {
        match step {
            Step::Key(key) => {
                if !text.is_empty() {
                    text.push('.');
                }
                text.push_str(key);
            }
            Step::Index(index) => text.push_str(&format!("[{index}]")),
        }
    }
    text
}

/// Every place under `value` for which `wanted` holds, the shallower first (the fields of a
/// step before the items of its lists), each depth in the order the JSON lists them.
fn places(value: &Json, wanted: &dyn Fn(&Json) -> bool) -> Vec<Vec<Step>> {
    fn walk(
        value: &Json,
        path: &mut Vec<Step>,
        wanted: &dyn Fn(&Json) -> bool,
        found: &mut Vec<Vec<Step>>,
    ) {
        if wanted(value) {
            found.push(path.clone());
        }
        match value {
            Json::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    path.push(Step::Index(index));
                    walk(item, path, wanted, found);
                    path.pop();
                }
            }
            Json::Object(fields) => {
                for (key, item) in fields {
                    path.push(Step::Key(key.clone()));
                    walk(item, path, wanted, found);
                    path.pop();
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    walk(value, &mut Vec::new(), wanted, &mut found);
    found.sort_by_key(Vec::len);
    found
}

fn at_mut<'a>(value: &'a mut Json, path: &[Step]) -> Option<&'a mut Json> {
    path.iter()
        .try_fold(value, |value, step| match (step, value) {
            (Step::Key(key), Json::Object(fields)) => fields.get_mut(key),
            (Step::Index(index), Json::Array(items)) => items.get_mut(*index),
            _ => None,
        })
}

fn object_mut<'a>(value: &'a mut Json, path: &[Step]) -> Option<&'a mut Map<String, Json>> {
    at_mut(value, path)?.as_object_mut()
}

/// The path, in `command`, of the value `message` (serde's, about `command`) is about, as the
/// refusal writes it; None when the message names no value, when no place or more than one
/// fits it, or for the command as a whole. `parse` parses a command and answers serde's
/// message, or None when it is accepted.
pub(super) fn locate(
    command: &Json,
    message: &str,
    parse: impl Fn(Json) -> Option<String>,
) -> Option<String> {
    let wrong = Wrong::parse(message)?;
    let tries = tries(size(command));
    let path = match wrong {
        Wrong::Given { given, expected } => {
            let found = places(command, &|value| given.matches(value));
            // The new message names the value of the place changed, and expects the same.
            let names = |message: &str, value: &Json| match Wrong::parse(message) {
                Some(Wrong::Given {
                    given: now,
                    expected: then,
                }) => then == expected && now.matches(value),
                _ => false,
            };
            narrow(
                command,
                &found,
                given.all_at_once(),
                tries,
                &parse,
                |value, k| given.changed(value, k, expected),
                names,
            )?
        }
        Wrong::UnknownVariant(name) => {
            let found = places(command, &|value| value.as_str() == Some(name));
            let names = |now: &str, value: &Json| {
                value.as_str().is_some_and(|text| {
                    now == message.replacen(&format!("`{name}`"), &format!("`{text}`"), 1)
                })
            };
            narrow(
                command,
                &found,
                true,
                tries,
                &parse,
                |_, k| Some(Json::String(format!("{name}~{k}"))),
                names,
            )?
        }
        Wrong::UnknownField(name) => {
            let found = places(command, &|value| {
                value.as_object().is_some_and(|o| o.contains_key(name))
            });
            let mut found = found.into_iter().take(tries).enumerate();
            found.find_map(|(k, object)| {
                let mut tried = command.clone();
                let fields = object_mut(&mut tried, &object)?;
                let value = fields.remove(name)?;
                let renamed = format!("{name}~{k}");
                fields.insert(renamed.clone(), value);
                let now = parse(tried)?;
                // The message names the field: the path is the object's.
                (now == message.replacen(&format!("`{name}`"), &format!("`{renamed}`"), 1))
                    .then_some(object)
            })?
        }
        Wrong::Missing(name) => {
            let found = places(command, &|value| {
                value.as_object().is_some_and(|o| !o.contains_key(name))
            });
            // Given the field, the object no longer misses it: another message, or none.
            let given = |object: &[Step], value: Json| {
                let mut tried = command.clone();
                object_mut(&mut tried, object)?.insert(name.to_owned(), value);
                Some(parse(tried))
            };
            let mut found = found.into_iter().take(tries).enumerate();
            found.find_map(|(k, object)| {
                let mark = Number::from_f64(1e9 + k as f64 + 0.25).map(Json::Number)?;
                // Accepted, refused over the value given, or missing another field now.
                let Some(now) = given(&object, mark.clone())? else {
                    return Some(object);
                };
                match Wrong::parse(&now)? {
                    // An object that may leave the field out refuses a value of another type
                    // too, but takes a null for none, and the message is the same again; the
                    // one that needs the field refuses the null as well.
                    Wrong::Given { given: value, .. } if value.matches(&mark) => {
                        (given(&object, Json::Null)?.as_deref() != Some(message)).then_some(object)
                    }
                    Wrong::Missing(other) if other != name => Some(object),
                    _ => None,
                }
            })?
        }
    };
    let text = written(&path);
    (!text.is_empty()).then_some(text)
}

/// The one of `found` the message is about: all changed at once first, when `together`, then
/// each in turn, up to `tries`. `change` gives the value of the `k`-th place tried, and
/// `names` tells whether a new message names that value.
fn narrow(
    command: &Json,
    found: &[Vec<Step>],
    together: bool,
    tries: usize,
    parse: &impl Fn(Json) -> Option<String>,
    change: impl Fn(&Json, usize) -> Option<Json>,
    names: impl Fn(&str, &Json) -> bool,
) -> Option<Vec<Step>> {
    if found.is_empty() {
        return None;
    }
    // A place inside another is gone once that one changes: only places side by side go
    // together. In order, a place inside another comes right after it or after another
    // inside it.
    let mut sorted: Vec<&Vec<Step>> = found.iter().collect();
    sorted.sort_unstable();
    let side_by_side = sorted.windows(2).all(|pair| !is_prefix(pair[0], pair[1]));
    if together && side_by_side && found.len() > 1 {
        let mut tried = command.clone();
        let mut values = Vec::with_capacity(found.len());
        for (k, path) in found.iter().enumerate() {
            let Some(place) = at_mut(&mut tried, path) else {
                break;
            };
            let Some(value) = change(place, k) else {
                break;
            };
            *place = value.clone();
            values.push(value);
        }
        if values.len() == found.len()
            && let Some(now) = parse(tried)
            && let Some(k) = values.iter().position(|value| names(&now, value))
        {
            return Some(found[k].clone());
        }
    }
    // One at a time, each place may change as the first would.
    found.iter().take(tries).find_map(|path| {
        let mut tried = command.clone();
        let place = at_mut(&mut tried, path)?;
        let value = change(place, 0)?;
        *place = value.clone();
        let now = parse(tried)?;
        names(&now, &value).then(|| path.clone())
    })
}

fn is_prefix(short: &[Step], long: &[Step]) -> bool {
    short.len() < long.len() && long.starts_with(short)
}
