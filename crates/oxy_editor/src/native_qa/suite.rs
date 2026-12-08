//! The list of scripts/test-native.ps1 against the code. No window here.
use std::{collections::BTreeSet, path::Path};

/// Measurements: the benchmark scripts run them, or nobody does by default.
const MEASUREMENTS: [(&str, &str); 5] = [
    ("oxy_editor", "native_component_v021_measurements"),
    ("oxy_editor", "native_editor_performance"),
    ("oxy_editor", "native_mesh_editor_measurements"),
    ("oxy_player", "native_player_performance"),
    ("oxy_render", "native_mesh_upload_measurements"),
];

/// The names of the `native_` tests of a source file: functions after an `#[ignore`, which may
/// have other attributes in between.
fn native_tests(source: &str, out: &mut Vec<String>) {
    let mut ignored = false;
    for line in source.lines().map(str::trim) {
        if line.starts_with("#[ignore") {
            ignored = true;
        } else if let Some(rest) = line.strip_prefix("fn ") {
            let name = rest.split('(').next().unwrap();
            if ignored && name.starts_with("native_") {
                out.push(name.to_owned());
            }
            ignored = false;
        }
    }
}

fn sources(folder: &Path, read: &mut dyn FnMut(&str)) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, read);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            read(&std::fs::read_to_string(&path).unwrap());
        }
    }
}

/// A native test missing from the list never runs and the suite still reports success; one the
/// code no longer has stops the suite before its first window.
#[test]
fn the_native_suite_lists_every_native_test_of_the_code_once() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut code = BTreeSet::new();
    for entry in std::fs::read_dir(crates).unwrap() {
        let folder = entry.unwrap().path();
        let package = folder.file_name().unwrap().to_str().unwrap().to_owned();
        for part in ["src", "tests"].map(|part| folder.join(part)) {
            if !part.is_dir() {
                continue;
            }
            let mut names = Vec::new();
            sources(&part, &mut |source| native_tests(source, &mut names));
            for name in names {
                assert!(
                    code.insert((package.clone(), name.clone())),
                    "{package} tem dois testes {name}: o nome não diz qual rodar"
                );
            }
        }
    }
    for (package, name) in MEASUREMENTS {
        assert!(
            code.remove(&(package.to_owned(), name.to_owned())),
            "a medição {name} não está mais no código"
        );
    }

    let mut suite = BTreeSet::new();
    let mut short = 0;
    // Read here, not built in: a change to the script does not compile the editor again.
    let script = crates.join("../scripts/test-native.ps1");
    for line in std::fs::read_to_string(script).unwrap().lines() {
        let Some(row) = line.trim().strip_prefix("@('oxy_") else {
            continue;
        };
        let row = row.trim_end_matches(',').strip_suffix("')").unwrap();
        let cells: Vec<&str> = row.split("','").collect();
        assert!(
            cells.len() == 2 || (cells.len() == 3 && cells[2] == "short"),
            "{line}"
        );
        short += usize::from(cells.len() == 3);
        assert!(
            suite.insert((format!("oxy_{}", cells[0]), cells[1].to_owned())),
            "duas vezes em scripts/test-native.ps1: {}",
            cells[1]
        );
    }
    let missing: Vec<_> = code.difference(&suite).collect();
    assert!(
        missing.is_empty(),
        "fora de scripts/test-native.ps1: {missing:?}"
    );
    let gone: Vec<_> = suite.difference(&code).collect();
    assert!(
        gone.is_empty(),
        "em scripts/test-native.ps1 e fora do código: {gone:?}"
    );
    assert!(
        0 < short && short < suite.len(),
        "a suíte curta tem {short} de {} testes",
        suite.len()
    );
}
