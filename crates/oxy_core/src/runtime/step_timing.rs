//! Wall time of the steps the run took, by top-level phase, for the tools: measured with
//! `Instant` around the phases of `fixed_step` in each `Runtime`, so a check's copies running in
//! the same thread keep theirs apart. Unlike the `profiling` metrics it is always on, and only
//! a few clock reads a step. It varies from run to run and machine to machine: never state.
use std::time::{Duration, Instant};

/// A top-level phase of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    /// The whole step.
    Total,
    /// Running the queued tasks: logic nodes, script callbacks and timers, and messages.
    Logic,
    /// The script calls among them.
    Scripts,
    /// Movement components and characters.
    Movement,
    Animation,
    /// Areas and the characters' sensors.
    Areas,
}

const PHASES: usize = 6;

/// The phases as the report names them, in [`Phase`] order.
pub const PHASE_NAMES: [&str; PHASES] = [
    "total",
    "logic",
    "scripts",
    "movement",
    "animation",
    "areas",
];

/// What one phase took over the steps run (see [`StepTimes`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PhaseTime {
    pub total: Duration,
    /// Its slowest step.
    pub max: Duration,
}

/// The wall time of the steps the run took so far, by phase in [`PHASE_NAMES`] order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepTimes {
    pub steps: u64,
    pub phases: [PhaseTime; PHASES],
}

/// The run's accumulator.
#[derive(Clone, Debug, Default)]
pub(super) struct StepTiming {
    times: StepTimes,
    /// The step under way.
    current: [Duration; PHASES],
}

impl StepTiming {
    /// A step starts: what was measured outside one (a host's call, a scene start) is dropped.
    pub(super) fn begin(&mut self) -> Instant {
        self.current = [Duration::ZERO; PHASES];
        Instant::now()
    }

    pub(super) fn add(&mut self, phase: Phase, time: Duration) {
        self.current[phase as usize] += time;
    }

    /// The step that `begin` started ended.
    pub(super) fn end(&mut self, started: Instant) {
        self.current[Phase::Total as usize] = started.elapsed();
        self.times.steps += 1;
        for (phase, time) in self.times.phases.iter_mut().zip(self.current) {
            phase.total += time;
            phase.max = phase.max.max(time);
        }
    }

    pub(super) fn times(&self) -> &StepTimes {
        &self.times
    }
}
