//! The reader of `luau-lsp analyze` on output captured from luau-lsp 1.70.1 in the 0.7.3 type
//! gate (mapas/0.7.3/portao-tipos/capturas), its folders rewritten as the mirror's (the user's
//! folder as `Ana`); the lookup and the mirror without running anything.
use super::*;
use crate::document::new_id;

/// The mirror's name in the captures below.
const MIRROR: &str = "oxy-tipos-7f3a";

/// `lines` as luau-lsp prints them: each ending in CR LF.
fn stderr(lines: &[&str]) -> String {
    lines.iter().map(|line| format!("{line}\r\n")).collect()
}

/// The notes of every run: the definitions loaded, the globals the settings take away (twice in
/// the old solver), the scripts' configuration.
fn notes() -> Vec<String> {
    let mut lines = vec![
        "[INFO] Loading definitions file: @oxy - \
         C:/Users/Ana/AppData/Local/Temp/oxy-tipos-7f3a/apoio/oxy.d.luau"
            .to_owned(),
    ];
    for _ in 0..2 {
        for global in script_files::DISABLED_GLOBALS {
            lines.push(format!(
                "[INFO] disabling globals: erasing global - {global}"
            ));
        }
    }
    lines.push(
        r"[INFO] Loading Luau configuration from c:\Users\Ana\AppData\Local\Temp\oxy-tipos-7f3a\projeto\.luaurc"
            .to_owned(),
    );
    lines
}

/// [`notes`] followed by `lines`.
fn after_notes(lines: &[&str]) -> String {
    let mut all = notes();
    all.extend(lines.iter().map(|line| (*line).to_owned()));
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    stderr(&all)
}

fn read(stderr: &str, code: i32) -> Result<Findings, String> {
    read_output(stderr, Some(code), MIRROR)
}

/// Whether `read` is an error starting with `start`.
fn why_starts(read: &Result<Findings, String>, start: &str) -> bool {
    read.as_ref().is_err_and(|why| why.starts_with(start))
}

#[test]
fn script_types_read_a_clean_run_findings_and_lint_apart() {
    // Clean: notes only, exit 0.
    assert_eq!(read(&after_notes(&[]), 0), Ok(Findings::default()));
    // A type error (p-findings): exit 1, the path from the project's folder, only the line.
    let found = read(
        &after_notes(&[
            "Pista/errado.luau:4.5-4.14: TypeError: Key 'paly' not found in table '{ loop: \
             (string, LoopOptions?) -> (), play: (string, PlayOptions?) -> () }'",
        ]),
        1,
    )
    .unwrap();
    assert_eq!(
        found.errors,
        [
            "Pista/errado.luau:4: TypeError: Key 'paly' not found in table '{ loop: (string, \
          LoopOptions?) -> (), play: (string, PlayOptions?) -> () }'"
        ]
    );
    assert!(found.lint.is_empty());
    // Lint alone exits 0 (p-lint-only), and is lint, not an error.
    let found = read(
        &after_notes(&[
            "Pista/so_lint.luau:4.11-4.15: LocalUnused: Variable 'sobra' is never used; prefix \
             with '_' to silence",
        ]),
        0,
    )
    .unwrap();
    assert!(found.errors.is_empty());
    assert_eq!(
        found.lint,
        [
            "Pista/so_lint.luau:4: LocalUnused: Variable 'sobra' is never used; prefix with '_' to \
          silence"
        ]
    );
    // A syntax error is an error (p-syntax).
    let found = read(
        &after_notes(&[
            "Pista/sintaxe.luau:5.1-5.3: SyntaxError: Expected ')' (to close '(' at line 4), got \
             'end'",
        ]),
        1,
    )
    .unwrap();
    assert_eq!(
        found.errors,
        ["Pista/sintaxe.luau:5: SyntaxError: Expected ')' (to close '(' at line 4), got 'end'"]
    );
}

#[test]
fn script_types_join_a_findings_further_lines_and_drop_repeats() {
    // escalada-old: a finding of seven lines, told again for another property, and lint between.
    let seven = |property: &str| {
        [
            "Pista/fora_do_mapa.luau:27.16-27.17: TypeError: Expected this to be exactly \
             'Object' from '@oxy', but got 'Object' from '@oxy'"
                .to_owned(),
            "caused by:".to_owned(),
            format!("  Property '{property}' is not compatible."),
            "Expected this to be exactly".to_owned(),
            "\t'<X...>(Object, number, (Object, X...) -> (), X...) -> number'".to_owned(),
            "but got".to_owned(),
            "\t'(Object, number, (Object, a...) -> (), a...) -> number'; different number of \
             generic type pack parameters"
                .to_owned(),
        ]
    };
    let mut lines = vec![
        "Jogador/borda.luau:189.26-189.77: TypeError: Argument count mismatch. Function 'piso' \
         expects 0 to 1 argument, but 2 are specified"
            .to_owned(),
        "Jogador/borda.luau:472.40-472.94: TypeError: Argument count mismatch. Function 'piso' \
         expects 0 to 1 argument, but 2 are specified"
            .to_owned(),
        "Jogador/borda.luau:393.19-393.20: LocalUnused: Variable 'n2' is never used; prefix with \
         '_' to silence"
            .to_owned(),
        "Jogador/borda.luau:393.23-393.24: LocalUnused: Variable 't2' is never used; prefix with \
         '_' to silence"
            .to_owned(),
    ];
    lines.extend(seven("after"));
    lines.extend(seven("every"));
    // A module's error told again for a second script that requires it (p-require-both).
    lines.push(
        "Comum/dados.luau:4.16-4.18: TypeError: Expected this to be 'number', but got 'string'"
            .to_owned(),
    );
    lines.push(
        "Comum/dados.luau:4.16-4.18: TypeError: Expected this to be 'number', but got 'string'"
            .to_owned(),
    );
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let found = read(&after_notes(&lines), 1).unwrap();
    assert_eq!(found.errors.len(), 5, "{:#?}", found.errors);
    assert_eq!(
        found.errors[2],
        "Pista/fora_do_mapa.luau:27: TypeError: Expected this to be exactly 'Object' from '@oxy', \
         but got 'Object' from '@oxy' caused by: Property 'after' is not compatible. Expected \
         this to be exactly '<X...>(Object, number, (Object, X...) -> (), X...) -> number' but \
         got '(Object, number, (Object, a...) -> (), a...) -> number'; different number of \
         generic type pack parameters"
    );
    assert!(found.errors[3].contains("Property 'every'"));
    assert_eq!(
        found.errors[4],
        "Comum/dados.luau:4: TypeError: Expected this to be 'number', but got 'string'"
    );
    assert_eq!(found.lint.len(), 2);
    assert!(found.lint[1].starts_with("Jogador/borda.luau:393: LocalUnused: Variable 't2'"));
    // No line holds a CR.
    assert!(found.errors.iter().all(|f| !f.contains('\r')));
}

#[test]
fn script_types_find_paths_after_the_mirror_with_spaces_and_accents() {
    // p-joao-cwd-root-abs-dir: a working folder elsewhere and a user's folder with accents.
    let up = "../../../../../../João Conceição/AppData/Local/Temp/oxy-tipos-7f3a/projeto";
    let lines = [
        format!(
            "{up}/Jogador/borda.luau:189.26-189.77: TypeError: Argument count mismatch. Function \
             'piso' expects 0 to 1 argument, but 2 are specified"
        ),
        format!(
            "{up}/Fases/Fase ação/fase nova.luau:5.5-5.20: TypeError: Key 'set_yawn' not found \
             in table 'Object'"
        ),
        format!(
            "{up}/Jogador/borda.luau:189.26-189.77: TypeError: Argument count mismatch. Function \
             'piso' expects 0 to 1 argument, but 2 are specified"
        ),
    ];
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let found = read(&after_notes(&lines), 1).unwrap();
    assert_eq!(
        found.errors,
        [
            "Jogador/borda.luau:189: TypeError: Argument count mismatch. Function 'piso' expects \
             0 to 1 argument, but 2 are specified",
            "Fases/Fase ação/fase nova.luau:5: TypeError: Key 'set_yawn' not found in table \
             'Object'",
        ]
    );
    // A path from the scripts' folder, with spaces and accents, as it is (p-dir-ignore).
    let found = read(
        &after_notes(&[
            "Fases/Fase ação/fase nova.luau:4.5-4.20: TypeError: Key 'set_yawn' not found in \
             table 'Object'",
        ]),
        1,
    )
    .unwrap();
    assert!(found.errors[0].starts_with("Fases/Fase ação/fase nova.luau:4: "));
    // The mirror's absolute folder never shows in a message (p-require-missing).
    let found = read(
        &after_notes(&[
            r"Pista/require_ausente.luau:2.14-2.49: TypeError: Unknown require: c:\Users\João Conceição\AppData\Local\Temp\oxy-tipos-7f3a\projeto\Comum\nao_existe.lua",
        ]),
        1,
    )
    .unwrap();
    assert_eq!(
        found.errors,
        [r"Pista/require_ausente.luau:2: TypeError: Unknown require: Comum\nao_existe.lua"]
    );
}

#[test]
fn script_types_are_unavailable_when_the_output_cannot_be_trusted() {
    // The definitions file could not be read (p-missing-defs): every finding is false.
    let missing_defs = {
        let mut lines = vec![
            "[INFO] Loading definitions file: @oxy - \
             C:/Users/Ana/AppData/Local/Temp/oxy-tipos-7f3a/apoio/oxy.d.luau"
                .to_owned(),
            "[ERROR] Failed to read definitions file \
             C:/Users/Ana/AppData/Local/Temp/oxy-tipos-7f3a/apoio/oxy.d.luau. Extended types \
             will not be provided"
                .to_owned(),
        ];
        lines.extend(notes().into_iter().skip(1));
        lines.push("Pista/limpo.luau:3.27-3.32: TypeError: Unknown type 'Object'".to_owned());
        lines
    };
    let lines: Vec<&str> = missing_defs.iter().map(String::as_str).collect();
    assert_eq!(
        read(&stderr(&lines), 1),
        Err(
            "[ERROR] Failed to read definitions file apoio/oxy.d.luau. Extended types will not \
             be provided"
                .into()
        )
    );
    // A broken definitions file (p-broken-defs-clean-script): its own errors, without a line,
    // after the scripts' false ones.
    let mut broken = missing_defs.clone();
    for _ in 0..100 {
        broken.push(
            r"c:\Users\Ana\AppData\Local\Temp\oxy-tipos-7f3a\apoio\oxy.d.luau: SyntaxError: Expected identifier when parsing method name, got '('"
                .to_owned(),
        );
    }
    let lines: Vec<&str> = broken.iter().map(String::as_str).collect();
    let why = read(&stderr(&lines), 1).unwrap_err();
    assert!(
        why.starts_with("[ERROR] Failed to read definitions file"),
        "{why}"
    );
    // An argument that does not exist (p-missing-file): the whole run is dropped.
    let why = read(
        &stderr(&[
            "[INFO] disabling globals: erasing global - os",
            r"Cannot get c:\Users\Ana\AppData\Local\Temp\oxy-tipos-7f3a\projeto\Pista\nao_existe.luau: path does not exist",
        ]),
        1,
    )
    .unwrap_err();
    assert_eq!(
        why,
        r"Cannot get Pista\nao_existe.luau: path does not exist"
    );
    // The same with folders above the mirror whose accents luau-lsp printed in another code
    // page, read as U+FFFD (p-acc-cwd-rel): still cut through the mirror's folder.
    let why = read(
        &stderr(&[
            "Cannot get c:\\Users\\Jo\u{FFFD}o Concei\u{FFFD}\u{FFFD}o\\AppData\\Local\\Temp\\\
             oxy-tipos-7f3a\\projeto\\Pista\\errado.luau: path does not exist",
        ]),
        1,
    )
    .unwrap_err();
    assert_eq!(why, r"Cannot get Pista\errado.luau: path does not exist");
    // No file (p-no-files), settings missing (p-missing-settings).
    assert_eq!(
        read(&stderr(&["error: no files provided"]), 1),
        Err("error: no files provided".into())
    );
    assert_eq!(
        read(
            &stderr(&["Failed to read settings at \
                 'C:/Users/Ana/AppData/Local/Temp/oxy-tipos-7f3a/apoio/settings.json'"]),
            1
        ),
        Err("Failed to read settings at 'apoio/settings.json'".into())
    );
    // Settings that are not JSON exit 0, the run going on without them (p-bad-settings).
    let why = read(
        &stderr(&[
            "Failed to parse settings JSON: [json.exception.parse_error.101] parse error at line \
             1, column 4: syntax error while parsing object key - invalid literal; last read: \
             '{ na'; expected string literal",
            "[INFO] Loading definitions file: @oxy - x",
        ]),
        0,
    )
    .unwrap_err();
    assert!(why.starts_with("Failed to parse settings JSON"), "{why}");
    // An exit code other than 0 with nothing readable.
    assert_eq!(
        read(&after_notes(&[]), 1),
        Err("luau-lsp ended with code 1 and said nothing".into())
    );
    assert_eq!(
        read("", 3221225477_u32 as i32),
        Err("luau-lsp ended with code -1073741819 and said nothing".into())
    );
    // A crash after some findings (0xC0000005, 0xC0000409): the scripts after them were never
    // checked, so the findings read are no check; luau-lsp's own 1 keeps them.
    let some = after_notes(&["Pista/errado.luau:4.5-4.14: TypeError: Key 'paly' not found"]);
    for code in [3221225477_u32 as i32, 3221226505_u32 as i32] {
        let why = read(&some, code).unwrap_err();
        assert_eq!(
            why,
            format!(
                "luau-lsp stopped abnormally (code {code}) after 1 findings; the check is \
                 incomplete"
            )
        );
    }
    assert!(why_starts(
        &read_output(&some, None, MIRROR),
        "luau-lsp was stopped after 1 findings"
    ));
    assert_eq!(read(&some, 1).unwrap().errors.len(), 1);
    assert_eq!(read(&some, 0).unwrap().errors.len(), 1);
    // An unknown option, with the usage after it: the first line.
    let why = read(
        &stderr(&[
            "Unknown argument: --x",
            "Usage: luau-lsp analyze [OPTIONS] [FILES]...",
        ]),
        1,
    )
    .unwrap_err();
    assert_eq!(why, "Unknown argument: --x");
}

#[test]
fn script_types_cap_the_findings_errors_first() {
    let found = Findings {
        errors: (1..=80)
            .map(|n| format!("a.luau:{n}: TypeError: x"))
            .collect(),
        lint: (1..=30)
            .map(|n| format!("a.luau:{n}: LocalUnused: y"))
            .collect(),
    };
    let fields = findings_json(&found);
    assert_eq!(fields["findings"].as_array().unwrap().len(), 80);
    assert_eq!(fields["lint"].as_array().unwrap().len(), 20);
    assert_eq!(fields["truncated"], 10);
    let clean = findings_json(&Findings::default());
    assert_eq!(Json::Object(clean), json!({"findings": []}));
    // A finding past its length is cut, by characters.
    let long = format!("a.luau:1.1-1.2: TypeError: {}", "ç".repeat(1000));
    let found = read(&after_notes(&[&long]), 1).unwrap();
    assert_eq!(found.errors[0].chars().count(), MAX_FINDING + 1);
    assert!(found.errors[0].ends_with('…'));
}

#[test]
fn script_types_the_engine_package_puts_luau_lsp_where_the_lookup_finds_it() {
    // The package puts luau-lsp in the folder of oxy-mcp.exe, the program that runs it, under
    // the name `locate` looks for next to the running executable; the fetch script pins the
    // version this reader was measured with, and the package's notices name it.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let package = std::fs::read_to_string(root.join("scripts/package-engine.ps1")).unwrap();
    assert!(
        package.contains(
            "Copy-Item -LiteralPath $mcp -Destination (Join-Path $destinationPath 'oxy-mcp.exe')"
        ),
        "the package's oxy-mcp.exe moved"
    );
    assert_eq!(
        EXECUTABLE,
        if cfg!(windows) {
            "luau-lsp.exe"
        } else {
            "luau-lsp"
        }
    );
    assert!(
        package.contains(
            "Copy-Item -LiteralPath $luauLsp -Destination (Join-Path $destinationPath \
             'luau-lsp.exe')"
        ),
        "the package must put luau-lsp.exe next to oxy-mcp.exe"
    );
    let fetch = std::fs::read_to_string(root.join("scripts/fetch-luau-lsp.ps1")).unwrap();
    assert!(
        fetch.contains(&format!("$version = '{MEASURED_VERSION}'")),
        "the fetch script must pin luau-lsp {MEASURED_VERSION}"
    );
    let notices = root.join(format!("ferramentas/luau-lsp-{MEASURED_VERSION}.txt"));
    assert!(notices.is_file(), "{}", notices.display());
    assert!(root.join("ferramentas/LEIA-ME.txt").is_file());
    // Never among the texts every exported game carries.
    assert!(
        !crate::export::LICENSES
            .iter()
            .any(|(name, text)| name.contains("luau-lsp") || text.contains("JohnnyMorganz"))
    );
}

#[test]
fn script_types_the_luau_lsp_scripts_survive_a_parallel_fetch_and_a_hung_version() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Two runs sharing .tools (worktrees through the junction) may both download: the one that
    // moves second accepts the file the first stored when it has the pinned SHA-256.
    let fetch = std::fs::read_to_string(root.join("scripts/fetch-luau-lsp.ps1")).unwrap();
    let moved = fetch
        .find("try { [IO.File]::Move($extracted, $exe) }")
        .expect("the fetch script's File.Move must be inside a try");
    let caught = &fetch[moved..];
    let caught = &caught[..caught.find("} finally {").unwrap()];
    assert!(
        caught.contains("catch [IO.IOException]")
            && caught.contains("$found = Get-Sha256 $exe")
            && caught.contains("$found -ne $exeSha256"),
        "{caught}"
    );
    // The --version time limit holds only when stdout is read on its own before the wait.
    let portable = std::fs::read_to_string(root.join("scripts/test-portable.ps1")).unwrap();
    let read = portable
        .find("$checker.StandardOutput.ReadToEndAsync()")
        .expect("test-portable must read luau-lsp's stdout asynchronously");
    let wait = portable.find("$checker.WaitForExit(30000)").unwrap();
    assert!(read < wait);
    assert!(!portable.contains("StandardOutput.ReadToEnd()"));
    // Sentry Native's vendored libraries are compiled into the exe, so their notices ship.
    let notices =
        std::fs::read_to_string(root.join(format!("ferramentas/luau-lsp-{MEASURED_VERSION}.txt")))
            .unwrap();
    for library in ["MPack", "jsmn", "Copyright (c) 2010 Serge Zaitsev"] {
        assert!(notices.contains(library), "{library}");
    }
}

#[test]
fn script_types_the_ci_names_the_fetched_luau_lsp_before_any_test() {
    // Both workflows fetch luau-lsp (cached by the fetch script's hash, which pins the version
    // and SHA-256) and export OXY_LUAU_LSP before their first test, so the type-check tests
    // that skip without it run in the CI.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for workflow in ["ci.yml", "portable-windows.yml"] {
        let text = std::fs::read_to_string(root.join(".github/workflows").join(workflow)).unwrap();
        let at = |needle: &str| {
            text.find(needle)
                .unwrap_or_else(|| panic!("{workflow} lacks {needle}"))
        };
        let cache = at("key: luau-lsp-${{ hashFiles('scripts/fetch-luau-lsp.ps1') }}");
        let fetch = at("$exe = ./scripts/fetch-luau-lsp.ps1");
        let exported = at("\"OXY_LUAU_LSP=$exe\" | Out-File -FilePath $env:GITHUB_ENV");
        let first_test = at("cargo test");
        assert!(text.contains("path: .tools/luau-lsp-*"), "{workflow}");
        assert!(
            cache < fetch && fetch < exported && exported < first_test,
            "{workflow}: the cache, the fetch and OXY_LUAU_LSP come before the tests"
        );
    }
}

#[test]
fn script_types_find_luau_lsp_by_the_variable_or_next_to_the_server() {
    let dir = std::env::temp_dir().join(format!("oxy-luau-lsp-busca-{}", new_id()));
    let named = dir.join("Ferramentas ação").join("server.exe");
    let beside = dir.join("pacote");
    std::fs::create_dir_all(named.parent().unwrap()).unwrap();
    std::fs::create_dir_all(&beside).unwrap();
    std::fs::write(&named, b"").unwrap();
    // Nothing there: not found, saying where it was looked for.
    let why = locate(None, Some(&beside)).unwrap_err();
    assert!(why.contains(ENV_VAR) && why.contains(EXECUTABLE), "{why}");
    assert!(why.contains(&beside.display().to_string()), "{why}");
    assert!(locate(None, None).is_err());
    // Next to the running executable.
    std::fs::write(beside.join(EXECUTABLE), b"").unwrap();
    assert_eq!(locate(None, Some(&beside)), Ok(beside.join(EXECUTABLE)));
    // The variable wins, in any folder; empty, it is not set.
    assert_eq!(
        locate(Some(named.as_os_str()), Some(&beside)),
        Ok(named.clone())
    );
    assert_eq!(
        locate(Some(OsStr::new("")), Some(&beside)),
        Ok(beside.join(EXECUTABLE))
    );
    // Naming no file, it is refused rather than passed over.
    let gone = dir.join("nao.exe");
    let why = locate(Some(gone.as_os_str()), Some(&beside)).unwrap_err();
    assert!(
        why.starts_with(ENV_VAR) && why.contains("not a file"),
        "{why}"
    );
    // The checker says its version, and when it is not the one measured.
    let checker = Checker {
        path: named.clone(),
        version: Some(MEASURED_VERSION.into()),
    };
    assert_eq!(checker.json()["version"], MEASURED_VERSION);
    assert!(checker.json().get("note").is_none());
    let other = Checker {
        path: named,
        version: Some("1.71.0".into()),
    };
    assert_eq!(other.json()["version"], "1.71.0");
    assert!(other.json()["note"].as_str().unwrap().contains("1.70.1"));
    let unknown = Checker {
        path: PathBuf::from("x"),
        version: None,
    };
    assert_eq!(unknown.json()["version"], "unknown");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn script_types_mirror_only_the_scripts_the_engine_loads() {
    let root = std::env::temp_dir().join(format!("oxy-espelho-tipos-{}", new_id()));
    let put = |path: &str, text: &str| {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    put("Pista/porta.luau", "return {}\n");
    put("Fases/Fase ação/fase nova.luau", "return { n = 1 }\n");
    put("Pista/.luaurc", "{ \"lint\": { \"*\": false } }\n");
    put(".luaurc", "{ \"languageMode\": \"strict\" }\n");
    put(".oxy/lixeira/velho.luau", "return {}\n");
    put(".oxy/tipos/oxy.d.luau", "declare x: number\n");
    put("solto.lua", "return {}\n");
    let files = project_files(&root, None).unwrap();
    let paths: Vec<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        ["Fases/Fase ação/fase nova.luau", "Pista/porta.luau"]
    );
    // A text checked as a script stands for its file.
    let files = project_files(&root, Some(("Pista/porta.luau", "return 1\n"))).unwrap();
    assert_eq!(files[1], ("Pista/porta.luau".into(), "return 1\n".into()));
    let mirror = Mirror::write(&files).unwrap();
    let base = mirror.base.clone();
    assert!(mirror.name.starts_with(MIRROR_PREFIX) && mirror.name.is_ascii());
    assert_eq!(
        base.file_name().unwrap().to_str(),
        Some(mirror.name.as_str())
    );
    let mut found: Vec<String> = Vec::new();
    let mut walk = vec![base.clone()];
    while let Some(folder) = walk.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk.push(path);
            } else {
                let relative = path.strip_prefix(&base).unwrap();
                found.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found.sort();
    assert_eq!(
        found,
        [
            "apoio/oxy.d.luau",
            "apoio/settings.json",
            "projeto/.luaurc",
            "projeto/Fases/Fase ação/fase nova.luau",
            "projeto/Pista/porta.luau",
        ]
    );
    let read = |path: &str| std::fs::read_to_string(base.join(path)).unwrap();
    assert_eq!(read("apoio/oxy.d.luau"), script_files::types_text());
    assert_eq!(read("projeto/.luaurc"), script_files::LUAURC_TEXT);
    assert_eq!(read("projeto/Pista/porta.luau"), "return 1\n");
    // The settings are JSON luau-lsp reads (an error there changes nothing in its exit code):
    // OXY's keys, the definitions file only on the command line.
    let settings: Json = serde_json::from_str(&read("apoio/settings.json")).unwrap();
    assert_eq!(settings["luau-lsp.platform.type"], "standard");
    assert_eq!(settings["luau-lsp.fflags.sync"], false);
    assert_eq!(
        settings["luau-lsp.types.disabledGlobals"],
        json!(script_files::DISABLED_GLOBALS)
    );
    assert!(settings.get("luau-lsp.types.definitionFiles").is_none());
    // The command names everything by its absolute path, from the scripts' folder.
    let command = mirror.command(
        Path::new("luau-lsp.exe"),
        std::slice::from_ref(&mirror.project),
    );
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        &args[..4],
        [
            "analyze",
            "--no-flags-enabled",
            "--platform=standard",
            "--formatter=gnu"
        ]
    );
    assert!(args[4].starts_with("--settings=") && args[4].ends_with("settings.json"));
    assert!(args[5].starts_with("--definitions=@oxy=") && args[5].ends_with("oxy.d.luau"));
    assert!(Path::new(&args[6]).is_absolute());
    assert_eq!(command.get_current_dir(), Some(mirror.project.as_path()));
    assert!(!args.iter().any(|arg| arg.contains("LuauSolverV2")));
    drop(mirror);
    assert!(!base.exists(), "the mirror goes once the check is done");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn script_types_answer_why_they_were_not_checked() {
    let root = std::env::temp_dir().join(format!("oxy-tipos-resposta-{}", new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let missing: Result<&Checker, &str> = Err("luau-lsp was not found");
    // Unsaved: why, whatever else.
    let fields = answer(missing, Err(UNSAVED), &Scope::Project, None);
    assert_eq!(Json::Object(fields), json!({"types_unavailable": UNSAVED}));
    // No script to check: nothing to say.
    assert!(answer(missing, Ok(&root), &Scope::Project, None).is_empty());
    std::fs::write(root.join("a.luau"), "return {}\n").unwrap();
    let files = Scope::Files(vec!["outro.luau".into()]);
    assert!(answer(missing, Ok(&root), &files, None).is_empty());
    // Scripts, and no executable: why.
    let fields = answer(missing, Ok(&root), &Scope::Project, None);
    assert_eq!(
        Json::Object(fields),
        json!({"types_unavailable": "luau-lsp was not found"})
    );
    // An executable that cannot start: why, with the checker it found.
    let broken = Checker {
        path: root.join("nao-existe.exe"),
        version: None,
    };
    let fields = answer(
        Ok(&broken),
        Ok(&root),
        &Scope::Files(vec!["a.luau".into()]),
        None,
    );
    let why = fields["types_unavailable"].as_str().unwrap();
    assert!(why.starts_with("luau-lsp could not be started"), "{why}");
    assert_eq!(fields["types"]["checker"]["name"], "luau-lsp");
    assert!(fields["types"].get("findings").is_none());
    // Unsaved, with the executable found: why, and the checker all the same.
    let fields = answer(Ok(&broken), Err(UNSAVED), &Scope::Project, None);
    assert_eq!(
        Json::Object(fields),
        json!({"types_unavailable": UNSAVED, "types": {"checker": broken.json()}})
    );
    std::fs::remove_dir_all(root).unwrap();
}

/// `cmd /d /c <line>`, the line passed as written.
#[cfg(windows)]
fn cmd(line: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut command = Command::new("cmd");
    command.args(["/d", "/c"]).raw_arg(line);
    command
}

#[cfg(windows)]
#[test]
fn script_types_stop_a_run_past_its_time_limit() {
    // ping itself, so the kill stops the process that holds the pipes.
    let mut command = Command::new("ping");
    command.args(["-n", "30", "127.0.0.1"]);
    let start = Instant::now();
    let why = run(command, Duration::from_millis(300))
        .err()
        .expect("a run past its time limit is stopped");
    assert_eq!(why, "luau-lsp did not finish in 0.3 s and was stopped");
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "{:?}",
        start.elapsed()
    );
}

#[cfg(windows)]
#[test]
fn script_types_do_not_wait_for_a_pipe_another_process_keeps() {
    // cmd ends at once, but the ping it started keeps its output pipes open for seconds: the
    // answer comes after the time limit and a moment more, not when ping ends.
    let start = Instant::now();
    let ran = run(
        cmd("start /b ping -n 6 127.0.0.1"),
        Duration::from_millis(500),
    );
    let took = start.elapsed();
    assert!(took < Duration::from_secs(3), "{took:?}");
    if let Err(why) = ran {
        assert!(why.contains("could not be read in time"), "{why}");
    }
}

#[cfg(windows)]
#[test]
fn script_types_drain_a_large_output_as_it_comes() {
    // Far more than a pipe holds, on stderr: read while the process runs, it never blocks.
    let ran = run(
        cmd("for /l %i in (1,1,6000) do @echo line %i of a long output that fills the pipe 1>&2"),
        Duration::from_secs(60),
    )
    .unwrap();
    assert_eq!(ran.code, Some(0));
    assert_eq!(ran.stderr.lines().count(), 6000);
    assert!(ran.stdout.is_empty());
}
