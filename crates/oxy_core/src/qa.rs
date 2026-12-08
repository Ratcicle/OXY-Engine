//! What the tests of every crate share: where native QA writes its evidence, and small scripts
//! for projects built in memory.
//!
//! A test writes an object's logic next to the object, and the project it builds stays a plain
//! [`Project`]: a script's path is the hash of its text, which this module keeps, so [`sources`]
//! finds every text the project attaches and two runs of a test use the same paths. For options
//! of its own (a seed, a save, a recording), a test starts the runtime with
//! `scripts: qa::sources(&project)`.
use crate::{
    document::{Entity, Project},
    headless::{self, SimulationReport, SimulationRequest},
    runtime::{Runtime, RuntimeOptions},
    script::{self, ScriptRef, ScriptSources, registry},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// Where opt-in native QA writes captures and reports. Generated evidence stays out of version
/// control: `target/qa/<relative>` by default, or `$OXY_QA_DIR/<relative>`.
pub fn output_dir(relative: &str) -> PathBuf {
    std::env::var_os("OXY_QA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/qa"))
        .join(relative)
}

/// The texts [`luau`] attached in this process, by path.
static TEXTS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

fn texts() -> MutexGuard<'static, BTreeMap<String, String>> {
    TEXTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Attaches to `entity`, after the scripts it has, a script whose `event` (`on_start`,
/// `on_area_enter`…) runs `body`. The function takes `self` and the event's parameters, by the
/// names the API table gives them: `dt`, `other`, `action` and `phase`…
pub fn on(entity: &mut Entity, event: &str, body: &str) {
    assert!(
        registry::callback(event).is_some(),
        "{event} is no event of the scripts"
    );
    let row = registry::find(event).unwrap();
    let params: String = row.params.iter().map(|p| format!(", {}", p.name)).collect();
    luau(
        entity,
        &format!("local M = {{}}\nfunction M.{event}(self{params})\n{body}\nend\nreturn M\n"),
    );
}

/// Attaches the whole script `source` to `entity`, after the scripts it has. Panics on a script
/// that does not load or uses a name the API lacks: a test that something never happens would
/// pass with a script that never ran. The errors of a run are in [`Runtime::script_errors`].
pub fn luau(entity: &mut Entity, source: &str) {
    let path = format!(
        "scripts/t{:016x}.luau",
        crate::random::hash(&[source.as_bytes()])
    );
    let known = texts().get(&path).cloned();
    if let Some(text) = known {
        assert_eq!(text, source, "two scripts with one hash");
    } else {
        let alone = ScriptSources::from_texts([(&*path, source)]);
        for report in script::check_loading(&alone, [&*path], |_| true) {
            assert!(
                report.error.is_none() && report.warnings.is_empty(),
                "{report:?}\n{source}"
            );
        }
        let lint = script::lint(&alone, [&*path], None);
        assert!(lint.is_empty(), "{lint:?}\n{source}");
        texts().insert(path.clone(), source.to_owned());
    }
    assert!(
        entity.scripts.iter().all(|s| s.path != path),
        "{} already has this script:\n{source}",
        entity.name
    );
    entity.scripts.push(ScriptRef::new(path));
}

/// The scripts [`on`] and [`luau`] attached to the objects of `project`, in scenes and models.
pub fn sources(project: &Project) -> Arc<ScriptSources> {
    let texts = texts();
    let attached = script::attached_paths(project);
    let files = attached
        .iter()
        .filter_map(|path| Some((path.as_str(), texts.get(path)?.as_str())));
    Arc::new(ScriptSources::from_texts(files))
}

/// `project` playing from its start scene, with its [`sources`].
pub fn runtime(project: &Project) -> Runtime {
    let options = RuntimeOptions {
        scripts: sources(project),
        ..Default::default()
    };
    Runtime::with_options(project, &project.start_scene, options).unwrap()
}

/// [`headless::simulate`] with the [`sources`] of `project`. Panics when a script failed in the
/// run; a test of script errors calls [`headless::run_with_scripts`] itself.
pub fn simulate(
    project: &Project,
    request: &SimulationRequest,
) -> Result<SimulationReport, String> {
    let (report, _) = headless::run_with_scripts(project, sources(project), request)?;
    let errors = &report.script_errors;
    assert!(errors.is_empty(), "a script failed: {errors:?}");
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{document::Value, runtime::FIXED_DT};
    use serde_json::json;

    fn counter() -> (Project, String) {
        let mut e = Entity::new("Contador", None);
        e.attributes.insert("Passos".into(), Value::Number(0.));
        on(&mut e, "on_start", "self.attr.Passos = 10");
        on(
            &mut e,
            "on_step",
            "if dt > 0 then self.attr.Passos += 1 end",
        );
        let id = e.id.clone();
        let mut project = Project::new("Contador");
        project.scenes[0].entities.push(e);
        (project, id)
    }

    #[test]
    fn scripts_written_in_a_test_run_in_the_game_and_in_the_simulation() {
        let (project, id) = counter();
        crate::document::validate_project(&project).unwrap();
        assert_eq!(sources(&project).files.len(), 2);
        // The same texts have the same paths in every project.
        assert_eq!(sources(&project), sources(&counter().0));
        let mut rt = runtime(&project);
        let steps = |rt: &Runtime| rt.scene().entity(&id).unwrap().attributes["Passos"].clone();
        assert_eq!(steps(&rt), Value::Number(10.));
        rt.advance(FIXED_DT, &Default::default());
        assert_eq!(steps(&rt), Value::Number(11.));
        let request = json!({
            "seconds": 0.5,
            "check_replay": true,
            "watch": [{ "id": "Contador", "fields": ["attributes"] }]
        });
        let report = simulate(&project, &serde_json::from_value(request).unwrap()).unwrap();
        assert!(report.replay.unwrap().identical);
        let end = report.watched[0].samples.last().unwrap();
        let counted = &end.attributes.as_ref().unwrap()["Passos"];
        assert_eq!(*counted, Value::Number(40.));
    }

    #[test]
    #[should_panic(expected = "lixo")]
    fn a_script_with_a_name_the_api_lacks_is_refused_at_once() {
        on(&mut Entity::new("Objeto", None), "on_start", "lixo.fazer()");
    }

    #[test]
    #[should_panic(expected = "a script failed")]
    fn a_script_that_fails_in_the_simulation_fails_the_test() {
        let mut e = Entity::new("Objeto", None);
        on(&mut e, "on_start", "error('de propósito')");
        let mut project = Project::new("Erro");
        project.scenes[0].entities.push(e);
        let request = serde_json::from_value(json!({ "seconds": 0.1 })).unwrap();
        let _ = simulate(&project, &request);
    }
}
