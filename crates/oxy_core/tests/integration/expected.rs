//! What runs of the examples gave, kept in tests/fixtures as JSON a person can read, so that a
//! change of the game shows what changed and not just that something did. With
//! `OXY_UPDATE_EXPECTED` set, the tests write what they get now: review the difference. (A run
//! that no test has any more stays in its file until someone deletes it.)
use oxy_core::headless::SimulationReport;
use serde_json::{Map, Value as Json, json};
use std::{
    fs,
    path::Path,
    sync::{Mutex, PoisonError},
};

/// Parts of a report that are not what the game did: the state hash, which the form of the
/// document changes, wall times, the checks, the trace of the nodes and what the request said.
const LEFT_OUT: [&str; 9] = [
    "state_hash",
    "script_time",
    "step_ms",
    "replay",
    "vm_reset",
    "actions",
    "setup",
    "seed",
    "view_size",
];

/// The tests share the process, and each writes its own runs of a file.
static WRITING: Mutex<()> = Mutex::new(());

/// Checks `report` against the run `name` of tests/fixtures/`file`: every text, count and list
/// the same, and every number within 0.0001, so that a last bit another compiler gives does not
/// count.
pub(crate) fn assert_kept(file: &str, name: &str, report: &SimulationReport) {
    let mut run = serde_json::to_value(report).unwrap();
    let parts = run.as_object_mut().unwrap();
    parts.retain(|part, _| !LEFT_OUT.contains(&part.as_str()));
    // Why the run stopped, when and by whom stay, not the words that tell it.
    if let Some(Json::Object(stopped)) = parts.get_mut("stopped_at") {
        stopped.remove("detail");
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(file);
    if std::env::var_os("OXY_UPDATE_EXPECTED").is_some() {
        let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut runs: Map<String, Json> = fs::read_to_string(&path)
            .map(|text| serde_json::from_str(&text).unwrap())
            .unwrap_or_default();
        round(&mut run);
        runs.insert(name.into(), run);
        let mut text = String::new();
        write(&mut text, &Json::Object(runs), 0);
        fs::write(&path, text + "\n").unwrap();
        return;
    }
    let runs: Json = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let mut found = Vec::new();
    differences(&runs[name], &run, name, &mut found);
    assert!(
        found.is_empty(),
        "{} differences from {file}, the first: {:#?}\nOXY_UPDATE_EXPECTED=1 writes the new \
         results, for a change of the game made on purpose",
        found.len(),
        &found[..found.len().min(12)]
    );
}

/// Numbers with 4 decimals.
fn round(value: &mut Json) {
    match value {
        Json::Number(n) if n.is_f64() => {
            // Adding 0 makes -0 a plain 0.
            *value = ((n.as_f64().unwrap() * 1e4).round() / 1e4 + 0.).into();
        }
        Json::Array(items) => items.iter_mut().for_each(round),
        Json::Object(fields) => fields.values_mut().for_each(round),
        _ => {}
    }
}

/// `value` on one line when it is short, else an item or field per line.
fn write(out: &mut String, value: &Json, depth: usize) {
    let line = value.to_string();
    let (open, close, items): (_, _, Vec<(String, &Json)>) = match value {
        Json::Array(items) if line.len() > 240 => {
            ('[', ']', items.iter().map(|v| (String::new(), v)).collect())
        }
        Json::Object(fields) if line.len() > 240 => {
            let name = |k: &str| format!("{}: ", Json::from(k));
            ('{', '}', fields.iter().map(|(k, v)| (name(k), v)).collect())
        }
        _ => return out.push_str(&line),
    };
    out.push(open);
    for (i, (name, item)) in items.iter().enumerate() {
        out.push_str(if i == 0 { "\n" } else { ",\n" });
        out.push_str(&"  ".repeat(depth + 1));
        out.push_str(name);
        write(out, item, depth + 1);
    }
    out.push('\n');
    out.push_str(&"  ".repeat(depth));
    out.push(close);
}

/// Adds to `found` each place, as a path from `at`, where `got` is not what was `kept`.
fn differences(kept: &Json, got: &Json, at: &str, found: &mut Vec<String>) {
    match (kept, got) {
        (Json::Number(a), Json::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            if (a - b).abs() > 1e-4 {
                found.push(format!("{at}: {a}, now {b}"));
            }
        }
        (Json::Array(a), Json::Array(b)) => {
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                differences(a, b, &format!("{at}[{i}]"), found);
            }
            if a.len() != b.len() {
                found.push(format!("{at}: {} items, now {}", a.len(), b.len()));
            }
        }
        (Json::Object(a), Json::Object(b)) => {
            for name in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
                match (a.get(name), b.get(name)) {
                    (Some(a), Some(b)) => differences(a, b, &format!("{at}.{name}"), found),
                    (a, b) => found.push(format!("{at}.{name}: {a:?}, now {b:?}")),
                }
            }
        }
        _ if kept == got => {}
        _ => found.push(format!("{at}: {kept}, now {got}")),
    }
}

#[test]
fn kept_results_forgive_a_last_bit_and_nothing_else() {
    let kept = json!({ "texto": "a", "lista": [1.0, { "x": -309.4 }], "passos": 3 });
    let count = |got: &Json| {
        let mut found = Vec::new();
        differences(&kept, got, "corrida", &mut found);
        found.len()
    };
    let same = json!({ "texto": "a", "lista": [1, { "x": -309.40003 }], "passos": 3 });
    assert_eq!(count(&same), 0);
    for other in [
        json!({ "texto": "b", "lista": [1.0, { "x": -309.4 }], "passos": 3 }),
        json!({ "texto": "a", "lista": [1.0, { "x": -309.4002 }], "passos": 3 }),
        json!({ "texto": "a", "lista": [1.0, { "x": -309.4 }], "passos": 4 }),
        json!({ "texto": "a", "lista": [1.0, { "x": -309.4 }] }),
        json!({ "texto": "a", "lista": [1.0, { "x": -309.4 }], "passos": 3, "outro": null }),
        json!({ "texto": "a", "lista": [1.0, { "x": -309.4 }, null], "passos": 3 }),
    ] {
        assert_eq!(count(&other), 1, "{other}");
    }
}
