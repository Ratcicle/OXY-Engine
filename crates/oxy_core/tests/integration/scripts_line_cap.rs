//! A script file writes at most `SCRIPT_LINES_PER_STEP` lines with `print` and `warn` in a step;
//! the rest are dropped, uncounted, and one warning at the end of the step says how many. Errors
//! are never dropped.
use oxy_core::{
    document::*,
    headless::{self, SimulationRequest},
    runtime::{
        FIXED_DT, InputFrame, LogLevel, LogLine, Runtime, RuntimeOptions, SCRIPT_LINES_PER_STEP,
    },
    script::{ScriptRef, ScriptSources},
};
use std::sync::Arc;

const TALKER: &str = "scripts/falante.luau";
const ECHO: &str = "scripts/eco.luau";
/// 1000 lines on the first step, 10 on the second, 60 warnings and an error on the third.
const TALKER_SOURCE: &str = "local M = {}
function M.on_step(self)
    self.attr.Passos += 1
    if self.attr.Passos == 1 then
        for i = 1, 1000 do
            print('linha', i)
        end
    elseif self.attr.Passos == 2 then
        for i = 1, 10 do
            print('depois', i)
        end
    elseif self.attr.Passos == 3 then
        for i = 1, 60 do
            warn('cuidado', i)
        end
        error('quebrou')
    end
end
return M
";
/// 70 lines on the first step only.
const ECHO_SOURCE: &str = "local M = {}
function M.on_step(self)
    self.attr.Passos += 1
    if self.attr.Passos == 1 then
        for i = 1, 70 do
            print('eco', i)
        end
    end
end
return M
";

fn project() -> Project {
    let mut project = Project::new("Enchente");
    for (name, path) in [("Falante", TALKER), ("Eco", ECHO)] {
        let mut entity = Entity::new(name, None);
        entity.attributes.insert("Passos".into(), Value::Number(0.));
        entity.scripts = vec![ScriptRef::new(path)];
        project.scenes[0].entities.push(entity);
    }
    project
}

fn sources() -> Arc<ScriptSources> {
    Arc::new(ScriptSources::from_texts([
        (TALKER, TALKER_SOURCE),
        (ECHO, ECHO_SOURCE),
    ]))
}

fn runtime() -> Runtime {
    let project = project();
    let options = RuntimeOptions {
        scripts: sources(),
        ..Default::default()
    };
    Runtime::with_options(&project, &project.start_scene, options).unwrap()
}

/// Steps once and takes the lines it wrote, checking each kept line was counted once.
fn step(rt: &mut Runtime) -> Vec<LogLine> {
    let before = rt.logs_written();
    rt.advance(FIXED_DT, &InputFrame::default());
    let lines = std::mem::take(&mut rt.logs);
    assert_eq!(
        rt.logs_written() - before,
        lines.len() as u64,
        "every line kept is counted, no dropped one is"
    );
    lines
}

fn texts(lines: &[LogLine], start: &str) -> usize {
    lines.iter().filter(|l| l.text.starts_with(start)).count()
}

#[test]
fn a_flood_keeps_the_steps_room_and_one_summary_per_file() {
    let limit = SCRIPT_LINES_PER_STEP as usize;
    let mut rt = runtime();
    assert!(rt.logs.is_empty(), "{:#?}", rt.logs);
    let first = step(&mut rt);
    // Each file has its own room: 50 of Falante's 1000, 50 of Eco's 70.
    assert_eq!(texts(&first, "Falante · linha"), limit);
    assert_eq!(texts(&first, "Eco · eco"), limit);
    assert_eq!(first.len(), 2 * limit + 2, "{:#?}", &first[2 * limit..]);
    let kept: Vec<&str> = first
        .iter()
        .filter(|l| l.text.starts_with("Falante"))
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(kept.first(), Some(&"Falante · linha 1"));
    assert_eq!(kept.last(), Some(&"Falante · linha 50"));
    // The summaries close the step, one per file in the order of paths, at the first line
    // dropped, as warnings from no object.
    let summaries = &first[2 * limit..];
    assert_eq!(
        summaries
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>(),
        [
            "… mais 20 linhas de scripts/eco.luau neste passo",
            "… mais 950 linhas de scripts/falante.luau neste passo",
        ]
    );
    for (summary, (path, line)) in summaries.iter().zip([(ECHO, 6), (TALKER, 6)]) {
        assert_eq!(summary.level, LogLevel::Warn);
        assert_eq!(summary.time, first[0].time);
        assert!(summary.object.is_none());
        let at = summary.script.as_ref().unwrap();
        assert_eq!((at.path.as_str(), at.line), (path, line));
    }

    // The next step starts with all its room.
    let second = step(&mut rt);
    assert_eq!(texts(&second, "Falante · depois"), 10);
    assert_eq!(second.len(), 10, "no summary: {second:#?}");

    // The error a file writes past its room is told all the same, before the summary.
    let third = step(&mut rt);
    assert_eq!(texts(&third, "Falante · aviso: cuidado"), limit);
    let error = third
        .iter()
        .position(|l| l.level == LogLevel::Error)
        .expect("the error is told");
    assert!(
        third[error].text.contains("quebrou"),
        "{}",
        third[error].text
    );
    assert_eq!(
        third.last().unwrap().text,
        "… mais 10 linhas de scripts/falante.luau neste passo"
    );
    assert_eq!(third.len(), limit + 2);
    assert!(error < third.len() - 1);
}

#[test]
fn the_simulation_reports_the_summary() {
    let request: SimulationRequest = serde_json::from_value(serde_json::json!({
        "seconds": f64::from(FIXED_DT),
    }))
    .unwrap();
    let (report, _) = headless::run_with_scripts(&project(), sources(), &request).unwrap();
    let limit = SCRIPT_LINES_PER_STEP as usize;
    assert_eq!(report.logs.len(), 2 * limit + 2, "{:#?}", report.logs);
    let summary = report.logs.last().unwrap();
    assert_eq!(
        summary.text,
        "… mais 950 linhas de scripts/falante.luau neste passo"
    );
    assert_eq!(summary.script.as_ref().map(|s| s.line), Some(6));
    assert!(report.truncated.is_empty(), "{:?}", report.truncated);
    // The answer marks the summary as a warning, and a plain print has no level.
    let logs = serde_json::to_value(&report.logs).unwrap();
    assert_eq!(logs[2 * limit + 1]["level"], "warn");
    assert!(logs[0].get("level").is_none(), "{}", logs[0]);
}

#[test]
fn the_scene_start_has_its_own_room() {
    // The print row's help and docs/agentes-mcp.md say 50.
    assert_eq!(SCRIPT_LINES_PER_STEP, 50);
    const START: &str = "scripts/inicio.luau";
    let mut project = Project::new("Começo");
    let mut entity = Entity::new("Placa", None);
    entity.scripts = vec![ScriptRef::new(START)];
    project.scenes[0].entities.push(entity);
    let options = RuntimeOptions {
        scripts: Arc::new(ScriptSources::from_texts([(
            START,
            "local M = {}\nfunction M.on_start(self)\n    for i = 1, 80 do print(i) end\nend\n\
             function M.on_step(self)\n    print('passo')\nend\nreturn M\n",
        )])),
        ..Default::default()
    };
    let mut rt = Runtime::with_options(&project, &project.start_scene, options).unwrap();
    // Summed up before the host reads the scene start's lines.
    assert_eq!(rt.logs.len(), 51, "{:#?}", rt.logs.last());
    assert_eq!(rt.logs_written(), 51);
    let summary = rt.logs.last().unwrap();
    assert_eq!(
        summary.text,
        "… mais 30 linhas de scripts/inicio.luau neste passo"
    );
    assert_eq!((summary.level, summary.time), (LogLevel::Warn, 0.));
    rt.logs.clear();
    assert_eq!(
        step(&mut rt).len(),
        1,
        "the first step starts with all its room"
    );
}

#[test]
fn lines_a_script_writes_outside_a_step_are_summed_up_before_the_next_one() {
    const PLATE: &str = "scripts/placa.luau";
    let limit = SCRIPT_LINES_PER_STEP as usize;
    let mut project = Project::new("Chamada");
    let mut entity = Entity::new("Placa", None);
    entity.scripts = vec![ScriptRef::new(PLATE)];
    let placa = entity.id.clone();
    project.scenes[0].entities.push(entity);
    let options = RuntimeOptions {
        scripts: Arc::new(ScriptSources::from_texts([(
            PLATE,
            "local M = {}
function M.on_step(self)
    print('passo')
end
             function M.contar(self)
    for i = 1, 60 do print('chamada', i) end
end
             return M
",
        )])),
        ..Default::default()
    };
    let mut rt = Runtime::with_options(&project, &project.start_scene, options).unwrap();
    assert!(rt.logs.is_empty(), "{:#?}", rt.logs);
    let call = |rt: &mut Runtime| {
        let done = rt.call_script(&placa, PLATE, "contar", &[]);
        assert_eq!(done, oxy_core::script::ScriptCall::Done);
        let lines = std::mem::take(&mut rt.logs);
        assert_eq!(lines.len(), limit);
        assert_eq!(lines[limit - 1].text, "Placa · chamada 50");
    };
    let summary = "… mais 10 linhas de scripts/placa.luau neste passo";
    // A call the host makes between steps: summed up before the next step, which keeps all
    // its room for its own line.
    call(&mut rt);
    let lines = step(&mut rt);
    let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts, [summary, "Placa · passo"]);
    assert_eq!(lines[0].level, LogLevel::Warn);
    // One the host makes while the test is paused: summed up at the next advance, which runs
    // no step.
    rt.set_paused(true);
    call(&mut rt);
    let lines = step(&mut rt);
    assert_eq!(lines.len(), 1, "{lines:#?}");
    assert_eq!(lines[0].text, summary);
    rt.set_paused(false);
    let lines = step(&mut rt);
    let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts, ["Placa · passo"]);
}
