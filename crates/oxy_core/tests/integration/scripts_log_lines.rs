//! Each line of the runtime's log says how serious it is, the game time it was written at and the
//! object that wrote it: a script's print and warn, a script error told once, a node's message.
//! The time is the one `oxy_simulate` reports for the line.
use oxy_core::{
    document::*,
    graph::{Edge, Node, definition},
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

/// A node's line keeps its text, with the object's ID in it.
#[test]
fn a_message_of_a_node_carries_its_time_and_object() {
    let mut project = Project::new("Nós");
    let mut sign = Entity::new("Placa", None);
    let step = Node::new("event.step", [0.; 2]);
    let mut say = Node::new("debug.message", [0.; 2]);
    say.params
        .insert("message".into(), Value::Text("Passo".into()));
    sign.graph.edges.push(Edge {
        from_node: step.id.clone(),
        from_port: "exec".into(),
        to_node: say.id.clone(),
        to_port: "exec".into(),
    });
    sign.graph.nodes.extend([step, say]);
    let id = sign.id.clone();
    project.scenes[0].entities.push(sign);
    let mut rt = Runtime::new(&project, &project.start_scene).unwrap();
    rt.advance(FIXED_DT, &InputFrame::default());
    let line = find(&rt.logs, "] Passo");
    assert!(line.text.starts_with(&format!("[{id} / ")));
    assert_eq!(
        (line.level, line.time),
        (LogLevel::Log, f64::from(FIXED_DT))
    );
    assert!(line.script.is_none());
    let object = line.object.as_ref().unwrap();
    assert_eq!((object.id.as_str(), object.name.as_str()), (&*id, "Placa"));
}

/// A node that fails stops the object's behaviour; its line carries the object with the name it
/// had then, so a copy removed before the editor reads the line is still named.
#[test]
fn a_node_that_stops_its_behaviour_names_its_object() {
    let mut project = Project::new("Contas");
    let mut panel = Entity::new("Painel", None);
    panel
        .attributes
        .insert("Resultado".into(), Value::Number(0.));
    let start = Node::new("event.scene_start", [0.; 2]);
    let mut divide = Node::new("math.binary", [0.; 2]);
    for (key, value) in [
        ("a", Value::Number(7.)),
        ("b", Value::Number(0.)),
        ("operator", Value::Text("/".into())),
    ] {
        divide.params.insert(key.into(), value);
    }
    let mut write = Node::new("attribute.set", [0.; 2]);
    write
        .params
        .insert("attribute".into(), Value::Text("Resultado".into()));
    let result = definition("math.binary").unwrap().outputs[0].id;
    for (from, from_port, to, to_port) in [
        (&start, "exec", &write, "exec"),
        (&divide, result, &write, "value"),
    ] {
        panel.graph.edges.push(Edge {
            from_node: from.id.clone(),
            from_port: from_port.into(),
            to_node: to.id.clone(),
            to_port: to_port.into(),
        });
    }
    panel.graph.nodes.extend([start, divide, write]);
    let id = panel.id.clone();
    project.scenes[0].entities.push(panel);
    validate_project(&project).unwrap();
    let mut rt = Runtime::new(&project, &project.start_scene).unwrap();
    let stopped = find(&rt.logs, "Comportamento interrompido.").clone();
    assert!(
        stopped.text.contains("Divisão por zero"),
        "{}",
        stopped.text
    );
    assert!(stopped.text.starts_with(&format!("Objeto {id} / nó ")));
    assert_eq!((stopped.level, stopped.time), (LogLevel::Log, 0.));
    let object = stopped.object.as_ref().expect("the line names its object");
    assert_eq!(
        (object.id.as_str(), object.name.as_str()),
        (id.as_str(), "Painel")
    );
    // Removing the object later leaves the line as it was written.
    rt.remove_object(&id);
    let kept = find(&rt.logs, "Comportamento interrompido.");
    assert_eq!(
        kept.object.as_ref().map(|o| o.name.as_str()),
        Some("Painel")
    );
    // And the nodes it ran keep its name too, for the Console's logic lines.
    assert!(!rt.traces.is_empty());
    assert!(
        rt.traces
            .iter()
            .all(|trace| trace.object == id && trace.name == "Painel"),
        "{:#?}",
        rt.traces
    );
}
