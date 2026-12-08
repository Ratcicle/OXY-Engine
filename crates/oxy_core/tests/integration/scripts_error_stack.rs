//! A script error keeps, beside its line and its message in Portuguese, the stack of project
//! levels it went through and the text it came with before the translation, both taken from a
//! real VM on each of mlua's two paths: an error Luau raised (the pcall handler appends the
//! traceback) and an API function's refusal (mlua writes the traceback of the callback). Both
//! stay out of the state hash, and a reload that renews a script drops them with the error.
use oxy_core::{
    document::*,
    headless::{self, SimulationRequest},
    runtime::{FIXED_DT, InputFrame, Runtime, RuntimeOptions, ScriptErrorCount},
    script::{ScriptCall, ScriptError, ScriptRef, ScriptSources, StackFrame},
};
use serde_json::json;
use std::sync::Arc;

const DOOR: &str = "Pista/porta.luau";
const UTIL: &str = "Comum/util.luau";

/// Reads a field of nil three levels down: `quebrar` in the module, called by `ajudar`, called
/// by `on_step`.
const UTIL_SOURCE: &str = "local U = {}\n\
                           function U.quebrar(valor)\n\
                           \x20   return valor.campo + 1\n\
                           end\n\
                           return U\n";

/// `on_step` calls the module through `M.ajudar` (a local function would be inlined by the
/// compiler, and its lines would show in its caller's level); `blank` lines move them down.
fn door_source(blank: usize) -> String {
    format!(
        "local util = require('../Comum/util')\n{}local M = {{}}\n\
         function M.ajudar(valor)\n\
         \x20   local resultado = util.quebrar(valor)\n\
         \x20   return resultado\n\
         end\n\
         function M.on_step(self)\n\
         \x20   M.ajudar(nil)\n\
         end\n\
         function M.tocar(self)\n\
         \x20   audio.play(42)\n\
         end\n\
         function M.travar(self)\n\
         \x20   error({{}})\n\
         end\n\
         function M.marcar(self)\n\
         \x20   self.attr.Nada = 1\n\
         end\n\
         function M.cutucar(self)\n\
         \x20   util.quebrar(nil)\n\
         end\n\
         return M\n",
        "\n".repeat(blank)
    )
}

fn sources(files: &[(&str, &str)]) -> Arc<ScriptSources> {
    Arc::new(ScriptSources::from_texts(files.iter().copied()))
}

fn project() -> (Project, Id) {
    let mut project = Project::new("Pilha");
    let mut door = Entity::new("Porta", None);
    door.scripts = vec![ScriptRef::new(DOOR)];
    let id = door.id.clone();
    project.scenes[0].entities.push(door);
    (project, id)
}

fn run(project: &Project, door: &str) -> Runtime {
    let options = RuntimeOptions {
        scripts: sources(&[(DOOR, door), (UTIL, UTIL_SOURCE)]),
        ..Default::default()
    };
    Runtime::with_options(project, &project.start_scene, options).unwrap()
}

fn step(rt: &mut Runtime, steps: usize) {
    for _ in 0..steps {
        rt.advance(FIXED_DT, &InputFrame::default());
    }
}

fn level(path: &str, line: u32, function: Option<&str>) -> StackFrame {
    StackFrame {
        path: path.into(),
        line,
        function: function.map(str::to_owned),
    }
}

fn failed(call: ScriptCall) -> ScriptError {
    match call {
        ScriptCall::Failed(error) => error,
        other => panic!("esperava um erro, veio {other:?}"),
    }
}

/// The error the run counts at `path`.
fn counted(rt: &Runtime, path: &str) -> ScriptErrorCount {
    rt.script_error_counts()
        .into_iter()
        .find(|error| error.path.as_deref() == Some(path))
        .unwrap_or_else(|| panic!("sem erro em {path}: {:#?}", rt.script_error_counts()))
}

/// The stack of an error Luau raised inside a required module: the module's level, then its
/// caller's, with the project's paths and the functions' names; Luau's own text in English.
fn module_stack(blank: u32) -> Vec<StackFrame> {
    vec![
        level(UTIL, 3, Some("quebrar")),
        level(DOOR, 4 + blank, Some("ajudar")),
        level(DOOR, 8 + blank, Some("on_step")),
    ]
}

#[test]
fn an_error_luau_raises_in_a_module_keeps_its_stack_and_its_english_text() {
    let (project, _) = project();
    let mut rt = run(&project, &door_source(0));
    step(&mut rt, 3);
    let error = counted(&rt, UTIL);
    assert_eq!((error.line, error.count), (3, 3));
    assert!(
        error.text.ends_with("tentou ler 'campo' de um valor nil."),
        "{}",
        error.text
    );
    assert_eq!(error.stack, module_stack(0));
    assert_eq!(
        error.original.as_deref(),
        Some("attempt to index nil with 'campo'")
    );
}

#[test]
fn an_api_refusal_and_a_raised_value_keep_their_stack_and_text() {
    let (project, id) = project();
    let mut rt = run(&project, &door_source(0));
    // The API function's refusal, through mlua's callback: its traceback starts at the caller.
    let error = failed(rt.call_script(&id, DOOR, "tocar", &[]));
    assert_eq!((error.path.as_str(), error.line), (DOOR, 11));
    assert_eq!(
        error.message,
        "audio.play precisa do nome do som (um texto)"
    );
    assert_eq!(error.original.as_deref(), Some(error.message.as_str()));
    assert_eq!(error.stack, [level(DOOR, 11, Some("tocar"))]);
    // A value without __tostring: Luau's word for it, without its address (which Windows writes
    // without `0x`).
    let error = failed(rt.call_script(&id, DOOR, "travar", &[]));
    assert_eq!(error.line, 14);
    assert_eq!(error.message, "tabela");
    assert_eq!(error.original.as_deref(), Some("table"));
    assert_eq!(error.stack, [level(DOOR, 14, Some("travar"))]);
    // A refusal of the handles, raised from a C function as Luau raises its own errors.
    let error = failed(rt.call_script(&id, DOOR, "marcar", &[]));
    assert_eq!(error.line, 17);
    assert!(
        error
            .message
            .starts_with("o atributo Nada não existe neste objeto"),
        "{error}"
    );
    assert_eq!(error.original.as_deref(), Some(error.message.as_str()));
    assert_eq!(error.stack, [level(DOOR, 17, Some("marcar"))]);
    // The run keeps the first of each, as reports read it.
    let told = counted(&rt, DOOR);
    assert_eq!(told.stack, [level(DOOR, 11, Some("tocar"))]);
}

#[test]
fn the_stack_a_script_error_keeps_is_its_first_occurrences() {
    // The module's error reached from two callers of the same object lands on one place: the
    // stack is the one of the path that got there first, whichever comes after.
    let cutucar = vec![
        level(UTIL, 3, Some("quebrar")),
        level(DOOR, 20, Some("cutucar")),
    ];
    let (project, id) = project();
    let mut rt = run(&project, &door_source(0));
    let error = failed(rt.call_script(&id, DOOR, "cutucar", &[]));
    assert_eq!(error.stack, cutucar);
    step(&mut rt, 2);
    let told = counted(&rt, UTIL);
    assert_eq!(told.count, 3);
    assert_eq!(told.stack, cutucar);
    assert_ne!(told.stack, module_stack(0));
    // The other order: the step's path first.
    let mut rt = run(&project, &door_source(0));
    step(&mut rt, 2);
    let error = failed(rt.call_script(&id, DOOR, "cutucar", &[]));
    assert_eq!(error.stack, cutucar);
    let told = counted(&rt, UTIL);
    assert_eq!(told.count, 3);
    assert_eq!(told.stack, module_stack(0));
}

#[test]
fn a_work_limit_keeps_the_stack_where_it_was_met() {
    let (mut project, id) = project();
    project.scenes[0].entities[0].scripts = vec![ScriptRef::new("Pista/laco.luau")];
    let source = "local M = {}\n\
                  function M.girar()\n\
                  \x20   while true do end\n\
                  end\n\
                  function M.on_start(self)\n\
                  \x20   M.girar()\n\
                  end\n\
                  return M\n";
    let options = RuntimeOptions {
        scripts: sources(&[("Pista/laco.luau", source)]),
        ..Default::default()
    };
    let rt = Runtime::with_options(&project, &project.start_scene, options).unwrap();
    let error = counted(&rt, "Pista/laco.luau");
    assert!(error.stopped, "{error:?}");
    assert_eq!(error.object, id);
    assert_eq!(
        error.stack,
        [
            level("Pista/laco.luau", 3, Some("girar")),
            level("Pista/laco.luau", 6, Some("on_start"))
        ]
    );
    // The engine wrote that message itself.
    assert_eq!(error.original, None);
}

#[test]
fn the_stack_and_the_text_stay_out_of_the_state_hash() {
    let (project, _) = project();
    // Two runs alike but for the line the module is called from: the same error is told, with
    // different stacks.
    let mut a = run(&project, &door_source(0));
    let mut b = run(&project, &door_source(2));
    step(&mut a, 4);
    step(&mut b, 4);
    assert_eq!(counted(&a, UTIL).stack, module_stack(0));
    assert_eq!(counted(&b, UTIL).stack, module_stack(2));
    assert_eq!(counted(&a, UTIL).text, counted(&b, UTIL).text);
    assert_eq!(a.state_digest().first_difference(&b.state_digest()), None);
    assert_eq!(a.state_hash(), b.state_hash());
}

#[test]
fn a_reload_that_renews_a_script_drops_the_stack_with_the_error() {
    let (project, _) = project();
    let mut rt = run(&project, &door_source(0));
    step(&mut rt, 2);
    assert_eq!(counted(&rt, UTIL).stack, module_stack(0));
    // The module's new text: its error goes, stack and text with it.
    let fixed = UTIL_SOURCE.replace("valor.campo + 1", "1");
    let report = rt.reload_scripts(sources(&[(DOOR, &door_source(0)), (UTIL, &fixed)]));
    assert_eq!(report.reloaded, [UTIL]);
    assert!(rt.script_error_counts().is_empty());
    step(&mut rt, 2);
    assert!(rt.script_error_counts().is_empty());
    // Broken again: told again from the first.
    rt.reload_scripts(sources(&[(DOOR, &door_source(0)), (UTIL, UTIL_SOURCE)]));
    step(&mut rt, 1);
    let error = counted(&rt, UTIL);
    assert_eq!((error.count, error.stack), (1, module_stack(0)));
    // Only the caller's new text: the error in the module stays counted, and its stack, which
    // went through the old text, is the next one's.
    let report = rt.reload_scripts(sources(&[(DOOR, &door_source(3)), (UTIL, UTIL_SOURCE)]));
    assert_eq!(report.reloaded, [DOOR]);
    let error = counted(&rt, UTIL);
    assert_eq!(
        (error.count, error.stack, error.original),
        (1, vec![], None)
    );
    step(&mut rt, 2);
    let error = counted(&rt, UTIL);
    assert_eq!((error.count, error.stack), (3, module_stack(3)));
    assert_eq!(
        error.original.as_deref(),
        Some("attempt to index nil with 'campo'")
    );
}

#[test]
fn the_simulation_reports_the_stack_the_text_and_the_level() {
    const BELL: &str = "Pista/sino.luau";
    let (mut project, door) = project();
    let mut bell = Entity::new("Sino", None);
    bell.scripts = vec![ScriptRef::new(BELL)];
    project.scenes[0].entities.push(bell);
    let bell_source = "local M = {}\nfunction M.on_start(self)\n    audio.play(42)\nend\n\
                       function M.on_step(self)\n    warn('cuidado')\n    print('tudo certo')\nend\n\
                       return M\n";
    let request: SimulationRequest =
        serde_json::from_value(json!({"seconds": 3. * f64::from(FIXED_DT)})).unwrap();
    let scripts = sources(&[
        (DOOR, &door_source(0)),
        (UTIL, UTIL_SOURCE),
        (BELL, bell_source),
    ]);
    let (report, _) = headless::run_with_scripts(&project, scripts, &request).unwrap();
    let report = serde_json::to_value(&report).unwrap();
    let errors = report["script_errors"].as_array().unwrap();
    let error_at = |path: &str| {
        errors
            .iter()
            .find(|e| e["path"] == path)
            .unwrap_or_else(|| panic!("sem erro em {path}: {errors:#?}"))
    };
    // Luau's error inside the module: its levels, innermost first, and its English text.
    let module = error_at(UTIL);
    assert_eq!(module["object"]["id"], door.as_str());
    assert_eq!(module["count"], 3);
    assert_eq!(
        module["traceback"],
        json!([
            {"path": UTIL, "line": 3, "function": "quebrar"},
            {"path": DOOR, "line": 4, "function": "ajudar"},
            {"path": DOOR, "line": 8, "function": "on_step"},
        ])
    );
    assert_eq!(module["original"], "attempt to index nil with 'campo'");
    // The API refusal is already in Portuguese: the text ends with it, so no original is sent.
    let refusal = error_at(BELL);
    assert_eq!(
        refusal["traceback"],
        json!([{"path": BELL, "line": 3, "function": "on_start"}])
    );
    assert!(refusal.get("original").is_none(), "{refusal}");
    assert!(refusal.get("stopped").is_none(), "{refusal}");
    // The log lines carry their level; plain lines have none.
    let logs = report["logs"].as_array().unwrap();
    let level_of = |text: &str| {
        logs.iter()
            .find(|l| l["text"].as_str().unwrap().contains(text))
            .unwrap_or_else(|| panic!("sem a linha {text}: {logs:#?}"))
            .get("level")
            .cloned()
    };
    assert_eq!(level_of("cuidado"), Some(json!("warn")));
    assert_eq!(level_of("tentou ler 'campo'"), Some(json!("error")));
    assert_eq!(level_of("audio.play precisa"), Some(json!("error")));
    assert_eq!(level_of("tudo certo"), None);
}
