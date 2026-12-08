//! Each line of the runtime's log says how serious it is, the game time it was written at and the
//! object that wrote it: a script's print and warn, a script error told once.
//! The time is the one `oxy_simulate` reports for the line.
use oxy_core::{
    document::*,
    headless::{self, SimulationRequest},
    runtime::{FIXED_DT, InputFrame, LogLevel, LogLine, Runtime, RuntimeOptions},
    script::{ScriptRef, ScriptSources},
};
use std::sync::Arc;

const PATH: &str = "scripts/porta.luau";
const SOURCE: &str = "local M = {}\nfunction M.on_step(self)\n    self.attr.Passos += 1\n    if \
                      self.attr.Passos == 3 then\n        print('passo', self.attr.Passos)\n        \
                      warn('cuidado')\n    elseif self.attr.Passos == 5 then\n        \
                      error('quebrou')\n    end\nend\nreturn M\n";

const SIGN: &str = "scripts/placa.luau";
const SIGN_SOURCE: &str = "local M = {}\nfunction M.on_start(self) print('Olá') end\nfunction \
                           M.on_step(self) print('Passo') end\nreturn M\n";

/// "Porta" counts its steps and fails at the fifth; "Placa" says "Olá" when the scene starts and
/// "Passo" on each step.
fn project() -> (Project, Id, Id) {
    let mut project = Project::new("Registros");
    let mut door = Entity::new("Porta", None);
    door.attributes.insert("Passos".into(), Value::Number(0.));
    door.scripts = vec![ScriptRef::new(PATH)];
    let mut sign = Entity::new("Placa", None);
    sign.scripts = vec![ScriptRef::new(SIGN)];
    let ids = (door.id.clone(), sign.id.clone());
    project.scenes[0].entities.extend([door, sign]);
    (project, ids.0, ids.1)
}

fn sources() -> Arc<ScriptSources> {
    Arc::new(ScriptSources::from_texts([
        (PATH, SOURCE),
        (SIGN, SIGN_SOURCE),
    ]))
}

fn find<'a>(logs: &'a [LogLine], text: &str) -> &'a LogLine {
    logs.iter()
        .find(|line| line.text.contains(text))
        .unwrap_or_else(|| panic!("sem a linha {text:?} em {logs:#?}"))
}

#[test]
fn log_lines_carry_their_level_time_and_object() {
    let (project, door, sign) = project();
    let options = RuntimeOptions {
        scripts: sources(),
        ..Default::default()
    };
    let mut rt = Runtime::with_options(&project, &project.start_scene, options).unwrap();
    for _ in 0..6 {
        rt.advance(FIXED_DT, &InputFrame::default());
    }
    // As the runtime adds it up, one step at a time.
    let step = |n: u32| (0..n).fold(0., |time, _| time + f64::from(FIXED_DT));
    let who = |line: &LogLine| line.object.as_ref().map(|o| (o.id.clone(), o.name.clone()));
    let door_named = Some((door.clone(), "Porta".to_owned()));
    let sign_named = Some((sign.clone(), "Placa".to_owned()));

    let printed = find(&rt.logs, "Porta · passo 3");
    assert_eq!(printed.level, LogLevel::Log);
    assert_eq!(printed.time, step(3));
    assert_eq!(who(printed), door_named);
    assert_eq!(printed.script.as_ref().map(|s| s.line), Some(5));

    // The text still says it is a warning, as the Console shows it; the level says it too.
    let warned = find(&rt.logs, "Porta · aviso: cuidado");
    assert_eq!(warned.level, LogLevel::Warn);
    assert_eq!(warned.time, step(3));
    assert_eq!(who(warned), door_named);
    assert_eq!(warned.script.as_ref().map(|s| s.line), Some(6));

    let failed = find(&rt.logs, "quebrou");
    assert_eq!(failed.level, LogLevel::Error);
    assert_eq!(failed.time, step(5));
    assert_eq!(who(failed), door_named);
    assert_eq!(failed.script.as_ref().map(|s| s.line), Some(8));
    assert!(failed.text.starts_with("Porta · "), "{}", failed.text);

    let started = find(&rt.logs, "Placa · Olá");
    assert_eq!(
        (started.level, started.time, who(started)),
        (LogLevel::Log, 0., sign_named.clone())
    );
    assert_eq!(started.script.as_ref().map(|s| s.line), Some(2));
    let stepped = find(&rt.logs, "Placa · Passo");
    assert_eq!(
        (stepped.level, stepped.time, who(stepped)),
        (LogLevel::Log, step(1), sign_named)
    );
}

#[test]
fn a_script_that_does_not_load_is_an_error_from_no_object() {
    let (project, _, _) = project();
    let options = RuntimeOptions {
        scripts: Arc::new(ScriptSources::from_texts([
            (PATH, "return 1 +"),
            (SIGN, SIGN_SOURCE),
        ])),
        ..Default::default()
    };
    let rt = Runtime::with_options(&project, &project.start_scene, options).unwrap();
    let told = rt
        .logs
        .iter()
        .find(|line| line.script.as_ref().is_some_and(|s| s.path == PATH))
        .unwrap_or_else(|| panic!("{:#?}", rt.logs));
    assert_eq!((told.level, told.time), (LogLevel::Error, 0.));
    assert!(told.object.is_none(), "{told:?}");
}

#[test]
fn the_time_of_a_line_is_the_one_the_simulation_reports() {
    let (project, _, _) = project();
    let options = RuntimeOptions {
        scripts: sources(),
        ..Default::default()
    };
    let mut rt = Runtime::with_options(&project, &project.start_scene, options).unwrap();
    let steps = 12;
    for _ in 0..steps {
        rt.advance(FIXED_DT, &InputFrame::default());
    }
    let request: SimulationRequest = serde_json::from_value(serde_json::json!({
        "seconds": f64::from(FIXED_DT) * f64::from(steps),
    }))
    .unwrap();
    let (report, _) = headless::run_with_scripts(&project, sources(), &request).unwrap();
    let written: Vec<f64> = rt.logs.iter().map(|line| line.time).collect();
    let reported: Vec<f64> = report.logs.iter().map(|log| log.time).collect();
    assert_eq!(written.len(), reported.len(), "{:#?}", report.logs);
    for (written, reported) in written.iter().zip(&reported) {
        assert!((written - reported).abs() < 1e-4, "{written} ≠ {reported}");
    }
}

/// The simulation's lines say which object wrote each one: two of the same name are told apart,
/// and so is a copy that removed itself.
#[test]
fn the_simulation_reports_the_object_of_each_script_line() {
    let talker = "local M = {}\nfunction M.on_start(self)\n    print('Olá')\n    if self.attr.Some \
                  then self:destroy() end\nend\nreturn M\n";
    let maker = "local M = {}\nfunction M.on_start(self)\n    local c = \
                 scene.get('Molde'):clone()\n    c.attr.Some = true\nend\nreturn M\n";
    let mut project = Project::new("Registros");
    let mut ids = Vec::new();
    for name in ["Porta", "Porta", "Molde"] {
        let mut e = Entity::new(name, None);
        e.attributes.insert("Some".into(), Value::Bool(false));
        e.scripts = vec![ScriptRef::new(SIGN)];
        ids.push(e.id.clone());
        project.scenes[0].entities.push(e);
    }
    let mut e = Entity::new("Fábrica", None);
    e.scripts = vec![ScriptRef::new(PATH)];
    project.scenes[0].entities.push(e);
    let sources = Arc::new(ScriptSources::from_texts([(SIGN, talker), (PATH, maker)]));
    let request: SimulationRequest =
        serde_json::from_value(serde_json::json!({"seconds": 0.2})).unwrap();
    let (report, rt) = headless::run_with_scripts(&project, sources, &request).unwrap();
    assert_eq!(rt.script_errors().count(), 0, "{:#?}", rt.logs);
    let who: Vec<(String, String)> = (report.logs.iter())
        .filter(|log| log.text.ends_with("Olá"))
        .map(|log| log.object.clone().unwrap())
        .map(|object| (object.id, object.name))
        .collect();
    assert_eq!(who.len(), 4, "{:#?}", report.logs);
    for (id, name) in ids.iter().zip(["Porta", "Porta", "Molde"]) {
        assert!(who.contains(&(id.clone(), name.into())), "{who:?}");
    }
    let (copy, name) = who.iter().find(|(id, _)| !ids.contains(id)).unwrap();
    assert_eq!(name, "Molde (cópia)");
    assert!(rt.scene().entity(copy).is_none());
}
