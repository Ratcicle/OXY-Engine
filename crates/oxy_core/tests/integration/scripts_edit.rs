//! oxy_scripts edit and read with a range of lines, on files: edits are applied to the bytes
//! read and saved only while the file still holds them, match either line break and keep the
//! file's own, are refused in Portuguese naming the edit, and are saved as write saves (all or
//! nothing, the load check, the agent's copy once per session, VS Code set up when due).
use oxy_core::{
    document::new_id,
    persistence::{self, PersistenceError},
    script_files::{self, Request},
};
use serde_json::{Value as Json, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const DOOR: &str = "local M = {}\nfunction M.on_start(self)\n    print('porta', 1)\n    \
                    print('porta', 2)\nend\nreturn M\n";

/// A project folder of its own, with the files `files` in it, written as bytes.
fn folder(files: &[(&str, &[u8])]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("oxy-scripts-edit-{}", new_id()));
    for (path, bytes) in files {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    }
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn call(
    root: &Path,
    kept: &mut HashSet<PathBuf>,
    args: Json,
) -> Result<(Json, Vec<String>), String> {
    let request = Request::parse(&args)?;
    script_files::answer(root, None, &request, kept).map(|answer| (answer.json, answer.console))
}

fn edit(root: &Path, kept: &mut HashSet<PathBuf>, edits: Json) -> Result<Json, String> {
    call(
        root,
        kept,
        json!({"action": "edit", "path": "Pista/porta.luau", "edits": edits}),
    )
    .map(|(answer, _)| answer)
}

fn on_disk(root: &Path) -> Vec<u8> {
    std::fs::read(root.join("Pista/porta.luau")).unwrap()
}

#[test]
fn a_crlf_script_stays_crlf_and_an_lf_one_stays_lf() {
    let crlf = DOOR.replace('\n', "\r\n");
    let root = folder(&[("Pista/porta.luau", crlf.as_bytes())]);
    let mut kept = HashSet::new();
    // The lines read gives (numbers taken off), written with \n, match the CRLF file; new text
    // takes its \r\n.
    let (read, _) = call(
        &root,
        &mut kept,
        json!({"action": "read", "path": "Pista/porta.luau"}),
    )
    .unwrap();
    let copied: Vec<&str> = read["text"]
        .as_str()
        .unwrap()
        .lines()
        .skip(2)
        .take(2)
        .map(|line| line.split_once('\t').unwrap().1)
        .collect();
    let old = copied.join("\n");
    assert_eq!(old, "    print('porta', 1)\n    print('porta', 2)");
    let (answer, console) = call(
        &root,
        &mut kept,
        json!({"action": "edit", "path": "Pista/porta.luau", "edits": [
            {"old": old, "new": "    print('aberta')\n    print('fechada')\n    print('fim')"},
        ]}),
    )
    .unwrap();
    let expected = "local M = {}\r\nfunction M.on_start(self)\r\n    print('aberta')\r\n    \
                    print('fechada')\r\n    print('fim')\r\nend\r\nreturn M\r\n";
    assert_eq!(String::from_utf8(on_disk(&root)).unwrap(), expected);
    assert_eq!(answer["replaced"], json!([1]));
    assert_eq!(answer["changed"], json!([3, 5]));
    assert_eq!(answer["created"], false);
    assert_eq!(answer["lines"], 7);
    assert_eq!(
        (answer["added"].as_u64(), answer["removed"].as_u64()),
        (Some(3), Some(2))
    );
    assert_eq!(
        console[0],
        "Script Pista/porta.luau alterado (+3 -2 linhas)"
    );
    // The first change of the project set VS Code up, as write's does.
    assert!(answer["vscode"]["written"].is_array(), "{answer}");
    std::fs::remove_dir_all(&root).unwrap();

    // An LF file stays LF, even with new text written with \r\n.
    let root = folder(&[("Pista/porta.luau", DOOR.as_bytes())]);
    let answer = edit(
        &root,
        &mut HashSet::new(),
        json!([{"old": "print('porta', 1)\r\n    print('porta', 2)",
                "new": "print('a')\r\n    print('b')\r\n    print('c')"}]),
    )
    .unwrap();
    assert_eq!(answer["changed"], json!([3, 5]));
    assert_eq!(
        String::from_utf8(on_disk(&root)).unwrap(),
        DOOR.replace(
            "print('porta', 1)\n    print('porta', 2)",
            "print('a')\n    print('b')\n    print('c')"
        )
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn edits_apply_in_order_and_replace_all_changes_every_place() {
    let root = folder(&[("Pista/porta.luau", DOOR.as_bytes())]);
    let mut kept = HashSet::new();
    // Found twice: refused with the count; nothing written.
    let error = edit(
        &root,
        &mut kept,
        json!([{"old": "'porta'", "new": "'portao'"}]),
    )
    .unwrap_err();
    assert_eq!(
        error,
        "edits[0]: old foi achado 2 vezes em Pista/porta.luau (linhas 3 e 4); inclua mais linhas \
         em volta para achar um só, ou use replace_all: true para trocar todos"
    );
    // The lines count the same with \r\n; many are cut, and one line is told once.
    for breaks in ["\n", "\r\n"] {
        let text = format!(
            "{}fim fim{breaks}",
            format!("a{breaks}b{breaks}").repeat(12)
        );
        let found = |old: &str, first: Option<(&str, &str)>| {
            let edits: Vec<script_files::TextEdit> = first
                .into_iter()
                .chain([(old, "x")])
                .map(|(old, new)| script_files::TextEdit {
                    old: old.into(),
                    new: new.into(),
                    replace_all: false,
                })
                .collect();
            let error = script_files::apply_edits("a.luau", &text, &edits).unwrap_err();
            let (_, rest) = error.split_once('(').expect("the lines");
            rest.split_once(')').unwrap().0.to_owned()
        };
        assert_eq!(
            found("b\n", None),
            "linhas 2, 4, 6, 8, 10, 12, 14, 16, 18, 20 e mais 2"
        );
        assert_eq!(found("fim", None), "linha 25");
        assert_eq!(
            found("fim", Some(("fim fim\n", "fim\nfim\n"))),
            "linhas 25 e 26 do texto que as edições anteriores deixaram"
        );
    }
    assert_eq!(on_disk(&root), DOOR.as_bytes());
    // replace_all takes both; the next edit sees what the first left.
    let answer = edit(
        &root,
        &mut kept,
        json!([
            {"old": "'porta'", "new": "'portao'", "replace_all": true},
            {"old": "    print('portao', 2)\n", "new": ""},
        ]),
    )
    .unwrap();
    assert_eq!(answer["replaced"], json!([2, 1]));
    assert_eq!(answer["changed"], json!([3, 3]));
    assert_eq!(
        String::from_utf8(on_disk(&root)).unwrap(),
        "local M = {}\nfunction M.on_start(self)\n    print('portao', 1)\nend\nreturn M\n"
    );
    // Only lines taken away: the range ends one before it starts.
    let answer = edit(
        &root,
        &mut kept,
        json!([{"old": "    print('portao', 1)\n", "new": ""}]),
    )
    .unwrap();
    assert_eq!(answer["changed"], json!([3, 2]));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn edits_are_refused_in_portuguese_naming_the_edit_and_write_nothing() {
    let root = folder(&[
        ("Pista/porta.luau", DOOR.as_bytes()),
        ("Pista/binario.luau", &[0x72, 0x65, 0xff, 0xfe]),
    ]);
    let mut kept = HashSet::new();
    let refused = |kept: &mut HashSet<PathBuf>, edits: Json| edit(&root, kept, edits).unwrap_err();
    // Not found; a later edit not found says it looked at what the earlier ones left, and the
    // earlier ones are not written either.
    let error = refused(&mut kept, json!([{"old": "print('janela')", "new": "x"}]));
    assert_eq!(
        error,
        "edits[0]: old não foi achado em Pista/porta.luau; leia o arquivo de novo e copie o \
         trecho como ele está (espaços e tabulações contam)"
    );
    let error = refused(
        &mut kept,
        json!([
            {"old": "print('porta', 1)", "new": "print('um')"},
            {"old": "print('porta', 1)", "new": "print('dois')"},
        ]),
    );
    assert!(
        error.starts_with(
            "edits[1]: old não foi achado em Pista/porta.luau (no texto que as edições \
             anteriores deixaram)"
        ),
        "{error}"
    );
    // An old copied from read with its numbers gets the hint, with a tab or "N: ".
    for old in ["3\t    print('porta', 1)", "  3: print('porta', 1)"] {
        let error = refused(&mut kept, json!([{"old": old, "new": "x"}]));
        assert!(
            error.ends_with(
                "; parece que old começa com o número da linha do read: tire o número de cada \
                 linha"
            ),
            "{error}"
        );
    }
    // Empty, or the same as new, before the file is read.
    let error = refused(&mut kept, json!([{"old": "", "new": "x"}]));
    assert!(error.starts_with("edits[0]: old está vazio"), "{error}");
    let error = refused(&mut kept, json!([{"old": "M", "new": "M"}]));
    assert!(
        error.starts_with("edits[0]: old e new são iguais"),
        "{error}"
    );
    // Edits that leave the file as it was.
    let error = refused(
        &mut kept,
        json!([{"old": "porta', 1", "new": "x"}, {"old": "x", "new": "porta', 1"}]),
    );
    assert_eq!(
        error,
        "as edições deixam Pista/porta.luau como estava; nada foi gravado"
    );
    // A text that does not load: the load error, nothing written.
    let error = refused(&mut kept, json!([{"old": "end\n", "new": ""}]));
    assert!(
        error.starts_with("Pista/porta.luau:") && error.ends_with("; nada foi gravado"),
        "{error}"
    );
    assert_eq!(on_disk(&root), DOOR.as_bytes());
    // Not UTF-8, or missing: write is the way.
    let error = call(
        &root,
        &mut kept,
        json!({"action": "edit", "path": "Pista/binario.luau",
               "edits": [{"old": "re", "new": "x"}]}),
    )
    .unwrap_err();
    assert_eq!(
        error,
        "O script Pista/binario.luau não é texto UTF-8, e o edit só muda texto: grave o arquivo \
         inteiro com write"
    );
    let error = call(
        &root,
        &mut kept,
        json!({"action": "edit", "path": "Pista/portao.luau",
               "edits": [{"old": "M", "new": "N"}]}),
    )
    .unwrap_err();
    assert!(
        error.starts_with("O script Pista/portao.luau não existe na pasta do projeto")
            && error.ends_with("; o edit só muda um arquivo que existe: crie-o com write"),
        "{error}"
    );
    assert!(!root.join("Pista/portao.luau").exists());
    // Nothing refused kept a copy or set VS Code up.
    assert!(!root.join(".oxy").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_script_that_changed_since_it_was_read_is_not_written_over() {
    let root = folder(&[("Pista/porta.luau", DOOR.as_bytes())]);
    let saved = DOOR.replace("2)", "3)");
    // Saved from VS Code after the edit read the file: refused, the file stays as VS Code left
    // it, and no copy is kept.
    std::fs::write(root.join("Pista/porta.luau"), &saved).unwrap();
    let error = persistence::replace_script(
        &root,
        "Pista/porta.luau",
        "return {}\n",
        true,
        DOOR.as_bytes(),
    )
    .unwrap_err();
    assert!(matches!(error, PersistenceError::ScriptChanged(_)));
    assert_eq!(
        error.to_string(),
        "O script Pista/porta.luau mudou desde a leitura; nada foi gravado: leia de novo"
    );
    assert_eq!(on_disk(&root), saved.as_bytes());
    assert!(!root.join(".oxy").exists());
    // Still as read: written, answering what it held.
    let previous = persistence::replace_script(
        &root,
        "Pista/porta.luau",
        "return {}\n",
        true,
        saved.as_bytes(),
    )
    .unwrap();
    assert_eq!(previous, saved);
    assert_eq!(on_disk(&root), b"return {}\n");
    assert_eq!(
        std::fs::read_to_string(root.join(".oxy/agente/Pista/porta.luau.bak")).unwrap(),
        saved
    );
    // Gone since: refused, and nothing is created.
    std::fs::remove_file(root.join("Pista/porta.luau")).unwrap();
    let error = persistence::replace_script(
        &root,
        "Pista/porta.luau",
        "return {}\n",
        false,
        b"return {}\n",
    )
    .unwrap_err();
    assert!(matches!(error, PersistenceError::ScriptChanged(_)));
    assert!(!root.join("Pista/porta.luau").exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_edit_keeps_the_file_as_the_session_found_it_once() {
    let root = folder(&[("Pista/porta.luau", DOOR.as_bytes())]);
    let mut kept = HashSet::new();
    let backup = root
        .join(".oxy")
        .join("agente")
        .join("Pista")
        .join("porta.luau.bak");
    let answer = edit(&root, &mut kept, json!([{"old": "', 1)", "new": "', 10)"}])).unwrap();
    assert_eq!(
        answer["previous_version"],
        json!(backup.display().to_string())
    );
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), DOOR);
    // The next edit of the session keeps that copy; a write after it too.
    let answer = edit(&root, &mut kept, json!([{"old": "', 2)", "new": "', 20)"}])).unwrap();
    assert_eq!(
        answer["previous_version"],
        json!(backup.display().to_string())
    );
    assert!(answer.get("vscode").is_none(), "{answer}");
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), DOOR);
    call(
        &root,
        &mut kept,
        json!({"action": "write", "path": "Pista/porta.luau", "text": "return {}\n"}),
    )
    .unwrap();
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), DOOR);
    // Another session keeps the file as it found it.
    edit(
        &root,
        &mut HashSet::new(),
        json!([{"old": "return {}", "new": "return { a = 1 }"}]),
    )
    .unwrap();
    assert_eq!(std::fs::read_to_string(&backup).unwrap(), "return {}\n");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn read_takes_a_range_of_lines_with_their_numbers_in_the_file() {
    let root = folder(&[
        ("Pista/porta.luau", DOOR.replace('\n', "\r\n").as_bytes()),
        ("Pista/vazio.luau", b""),
    ]);
    let mut kept = HashSet::new();
    let read = |kept: &mut HashSet<PathBuf>, path: &str, lines: Json| {
        call(
            &root,
            kept,
            json!({"action": "read", "path": path, "lines": lines}),
        )
        .map(|(answer, _)| answer)
    };
    // Inside, with the file's numbers, no \r, and the total.
    let answer = read(&mut kept, "Pista/porta.luau", json!([3, 4])).unwrap();
    assert_eq!(
        answer,
        json!({"path": "Pista/porta.luau", "lines": 6, "range": [3, 4],
               "text": "3\t    print('porta', 1)\n4\t    print('porta', 2)"})
    );
    // The edges, and a last line past the end read to it.
    let answer = read(&mut kept, "Pista/porta.luau", json!([1, 1])).unwrap();
    assert_eq!(answer["text"], "1\tlocal M = {}");
    let answer = read(&mut kept, "Pista/porta.luau", json!([6, 6])).unwrap();
    assert_eq!(answer["text"], "6\treturn M");
    let answer = read(&mut kept, "Pista/porta.luau", json!([5, 400])).unwrap();
    assert_eq!(answer["range"], json!([5, 6]));
    assert_eq!(answer["text"], "5\tend\n6\treturn M");
    // Outside: refused with how many lines the file has.
    let error = read(&mut kept, "Pista/porta.luau", json!([7, 9])).unwrap_err();
    assert_eq!(
        error,
        "lines [7, 9] fica fora de Pista/porta.luau, que tem 6 linhas"
    );
    let error = read(&mut kept, "Pista/vazio.luau", json!([1, 1])).unwrap_err();
    assert_eq!(
        error,
        "lines [1, 1] fica fora de Pista/vazio.luau, que tem 0 linhas"
    );
    // Without a range, as before: the whole file, no range.
    let (answer, _) = call(
        &root,
        &mut kept,
        json!({"action": "read", "path": "Pista/porta.luau"}),
    )
    .unwrap();
    assert_eq!(answer["lines"], 6);
    assert!(answer.get("range").is_none());
    assert!(
        answer["text"]
            .as_str()
            .unwrap()
            .starts_with("1\tlocal M = {}\n2\tfunction")
    );
    std::fs::remove_dir_all(root).unwrap();
}
