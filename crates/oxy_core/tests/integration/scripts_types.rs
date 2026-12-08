//! The type check with a real luau-lsp (`script_types`): optional, only where `OXY_LUAU_LSP`
//! names the executable (the engine's package ships it next to oxy-mcp; tests never download it).
use oxy_core::script_types::{self, Checker, Scope};
use oxy_core::{document::new_id, persistence, texture_cache::TextureCache};
use serde_json::{Map, Value as Json};
use std::path::{Path, PathBuf};

const GOOD: &str = "--!strict\nlocal M = {}\n\nfunction M.on_start(self: Object)\n    \
                    audio.play(\"Bipe\")\n    print(self.name)\nend\n\nreturn M\n";

/// A project folder whose own name, and the user's folder in the temp one, may hold spaces and
/// accents, with the scripts `files`.
fn project(files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir()
        .join(format!("oxy-tipos-real-{}", new_id()))
        .join("Projeto Ação é 1");
    std::fs::create_dir_all(&root).unwrap();
    for (path, text) in files {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    root
}

/// The executable `OXY_LUAU_LSP` names, as the MCP finds it, with its version.
fn checker() -> Option<Checker> {
    std::env::var_os(script_types::ENV_VAR)?;
    Some(script_types::find().unwrap())
}

fn findings(fields: &Map<String, Json>, key: &str) -> Vec<String> {
    fields["types"][key]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|item| item.as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn check(
    checker: &Checker,
    root: &Path,
    scope: Scope,
    text: Option<(&str, &str)>,
) -> Map<String, Json> {
    script_types::answer(Ok(checker), Ok(root), &scope, text)
}

#[test]
fn script_types_with_luau_lsp_find_a_planted_error_and_pass_a_good_script() {
    let Some(checker) = checker() else {
        return;
    };
    // The version comes from `--version`, not `analyze --version` (which says 1.0).
    let version = checker.version.clone().unwrap();
    assert!(
        version.split('.').count() == 3 && version.chars().all(|c| c.is_ascii_digit() || c == '.'),
        "{version}"
    );
    let bad = GOOD.replace("audio.play(", "audio.paly(");
    let lint = GOOD.replace("print(self.name)", "local sobra = 1\n    print(self.name)");
    let root = project(&[
        ("Pista/porta.luau", GOOD),
        ("Fases/Fase ação/fase nova.luau", &bad),
        ("Comum/sobra.luau", &lint),
    ]);
    let one = |path: &str| Scope::Files(vec![path.to_owned()]);
    // A good script: no finding, and nothing unavailable.
    let fields = check(&checker, &root, one("Pista/porta.luau"), None);
    assert!(fields.get("types_unavailable").is_none(), "{fields:?}");
    assert_eq!(findings(&fields, "findings"), Vec::<String>::new());
    assert!(fields["types"].get("lint").is_none());
    assert_eq!(fields["types"]["checker"]["version"], version.as_str());
    // A planted error, in a folder with spaces and accents: found, by the project's path.
    let fields = check(&checker, &root, one("Fases/Fase ação/fase nova.luau"), None);
    let found = findings(&fields, "findings");
    assert_eq!(found.len(), 1, "{fields:?}");
    assert!(
        found[0].starts_with("Fases/Fase ação/fase nova.luau:5: TypeError: Key 'paly' not found"),
        "{found:?}"
    );
    // Lint apart, never an error.
    let fields = check(&checker, &root, one("Comum/sobra.luau"), None);
    assert_eq!(findings(&fields, "findings"), Vec::<String>::new());
    let lint = findings(&fields, "lint");
    assert!(
        lint.len() == 1 && lint[0].starts_with("Comum/sobra.luau:6: LocalUnused:"),
        "{lint:?}"
    );
    // A text checked as a script, its file left as it was.
    let fields = check(
        &checker,
        &root,
        one("Pista/porta.luau"),
        Some(("Pista/porta.luau", &bad)),
    );
    assert!(findings(&fields, "findings")[0].starts_with("Pista/porta.luau:5: TypeError"));
    assert_eq!(
        std::fs::read_to_string(root.join("Pista/porta.luau")).unwrap(),
        GOOD
    );
    // The whole project, the folder as the argument: every script, each finding once.
    let fields = check(&checker, &root, Scope::Project, None);
    assert_eq!(findings(&fields, "findings").len(), 1, "{fields:?}");
    assert_eq!(findings(&fields, "lint").len(), 1, "{fields:?}");
    // Nothing of the mirror shows, and no mirror is left behind.
    let said = serde_json::to_string(&fields).unwrap();
    assert!(
        !said.contains("oxy-tipos-") && !said.contains("projeto"),
        "{said}"
    );
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn script_types_with_luau_lsp_tell_a_required_modules_error_and_a_missing_one() {
    let Some(checker) = checker() else {
        return;
    };
    let user = "--!strict\nlocal Dados = require(\"@project/Comum/dados\")\nlocal M = {}\n\n\
                function M.on_start(self: Object)\n    print(Dados.n + 1)\nend\n\nreturn M\n";
    let module = "--!strict\nlocal Dados = {}\nDados.n = 1\nlocal x: number = \"um\"\n\
                  print(x)\nreturn Dados\n";
    let lost = "--!strict\nlocal Nada = require(\"@project/Comum/nao_existe\")\nprint(Nada)\n\
                return {}\n";
    let root = project(&[
        ("Pista/usa.luau", user),
        ("Comum/dados.luau", module),
        ("Pista/perdido.luau", lost),
    ]);
    // The script alone: its module's error comes with the module's path.
    let fields = check(
        &checker,
        &root,
        Scope::Files(vec!["Pista/usa.luau".into()]),
        None,
    );
    let found = findings(&fields, "findings");
    assert!(
        found.len() == 1 && found[0].starts_with("Comum/dados.luau:4: TypeError"),
        "{fields:?}"
    );
    // A module that is not there: the message names it from the project, not the mirror.
    let fields = check(
        &checker,
        &root,
        Scope::Files(vec!["Pista/perdido.luau".into()]),
        None,
    );
    let found = findings(&fields, "findings");
    assert!(
        found.iter().any(
            |f| f.starts_with("Pista/perdido.luau:2: TypeError: Unknown require: ")
                && f.contains("nao_existe")
                && !f.contains("oxy-tipos-")
        ),
        "{found:?}"
    );
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn script_types_with_luau_lsp_find_nothing_in_the_guide_recipes_in_script() {
    let Some(checker) = checker() else {
        return;
    };
    // Each recipe as the Guide opens a copy of it: no error and no lint in its scripts.
    for recipe in oxy_core::guide_recipes::script_recipes() {
        let folder = std::env::temp_dir()
            .join(format!("oxy-tipos-receita-{}", new_id()))
            .join(recipe.title);
        oxy_core::guide_recipes::write_script_recipe(recipe.key, &folder).unwrap();
        assert_clean(&checker, &folder, recipe.key);
        std::fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }
}

/// luau-lsp tells no error and no lint in the scripts of the project in `folder`.
fn assert_clean(checker: &Checker, folder: &Path, what: &str) {
    let fields = check(checker, folder, Scope::Project, None);
    assert!(fields.get("types_unavailable").is_none(), "{fields:?}");
    let found = findings(&fields, "findings");
    assert_eq!(found, Vec::<String>::new(), "{what}");
    assert!(fields["types"].get("lint").is_none(), "{what}: {fields:?}");
}

#[test]
fn script_types_with_luau_lsp_find_nothing_in_the_examples_of_the_home_screen() {
    let Some(checker) = checker() else {
        return;
    };
    for example in ["parkour", "validacao"] {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(example);
        let project = persistence::load_project_lazy(&source).unwrap();
        let mut images = TextureCache::default();
        images.configure(&source, &project);
        let folder = std::env::temp_dir().join(format!("oxy-tipos-exemplo-{}", new_id()));
        let copy = folder.join(persistence::PROJECT_FILE);
        persistence::save_cached_copy(&copy, &project, &mut images, &source).unwrap();
        assert_clean(&checker, &folder, example);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
