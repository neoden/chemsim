//! A session: one world being simulated and the run around it.
//!
//! This is what a user of the engine holds. A session is started from a scenario; then its
//! world is stepped, asked about and acted on, always at a boundary between two steps:
//!
//! ```text
//! let engine = Engine::new();
//! let scenario = Scenario::from_json(&written, &ParameterValues::new())?;
//! let mut session = engine.start(scenario)?;
//! while let Some(boundary) = session.next_boundary() {
//!     // draw, ask, act ...
//! }
//! // The run does not go on; session.state() says why. If it is paused on an event:
//! // look at the world, act on it, and session.resume().
//! ```
//!
//! Everything here takes and gives types. Whatever a session refuses comes back as an
//! [`Error`]. A host reaches it through [`crate::api`], which describes every method and
//! calls it by name.
//!
//! The engine does not run by itself: a boundary is taken when it is asked for. How quickly
//! they are taken, and the queue of what people and agents want to do, are the business of
//! the loop outside. What the engine does do is refuse to go past an event that pauses the
//! run (see [`crate::events`]): whichever loop drives it, it stops there.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;

use crate::action::{perform, Action, Outcome, Report, ResolvedAction};
use crate::bonds::{bond_changes, composition, BondGraph};
use crate::calculator::{CalculatorKind, Calculators, Failure};
use crate::error::{Error, Result};
use crate::events::{time_has_come, NamedEvent, RunSoFar, Seen};
use crate::integrate::{evaluate, step, Calculation};
use crate::model::CalculatorChoice;
use crate::molecules::NamedMolecules;
use crate::quantity::{Duration, Energy, Length};
use crate::query::{ask, Answer, CalculatorDescription, Found, Query, RunDescription};
use crate::run::{Beginning, Boundary, Event, EventKind, JournalEntry, Run, RunState};
use crate::scenario::{
    Record, ReplayStep, Scenario, WrittenBeginning, WrittenElapsed, WrittenEvent, WrittenMeta,
    WrittenScenario, WrittenStep, FORMAT,
};
use crate::shape::{Described, Field, Kind};
use crate::vector::Vec3;
use crate::world::{Moment, World};

/// The name of the event a journal ends with: where the run it tells of stood.
pub const END_OF_THE_JOURNAL: &str = "the end of the journal";

/// How far the energy of the initial world may be from what the scenario recorded, in
/// hartree, before a warning is given.
const ENERGY_CHECK_TOLERANCE: f64 = 1e-6;

/// Starts sessions: it knows the kinds of calculator a scenario may name, and what this
/// build is called.
pub struct Engine {
    kinds: Vec<Arc<dyn CalculatorKind>>,
    build_name: Option<String>,
}

impl Default for Engine {
    fn default() -> Engine {
        Engine::new()
    }
}

impl Engine {
    /// An engine with the calculators this build has: `GFN2-xTB` and `g-xTB`, unless the
    /// crate was built without them.
    pub fn new() -> Engine {
        #[allow(unused_mut)]
        let mut kinds: Vec<Arc<dyn CalculatorKind>> = Vec::new();
        #[cfg(feature = "axtb")]
        kinds.push(Arc::new(crate::axtb_calculator::Gfn2Xtb));
        #[cfg(feature = "gxtb")]
        kinds.push(Arc::new(crate::gxtb_calculator::GXtb));
        Engine {
            kinds,
            build_name: None,
        }
    }

    /// Adds a kind of calculator, so that scenarios may name it. A name that is taken is
    /// refused: a scenario that names a calculator must get that calculator.
    pub fn register_calculator(&mut self, kind: impl CalculatorKind + 'static) -> Result<()> {
        if self.kind_named(kind.name()).is_some() {
            return Err(Error::scenario(format!(
                "there is a calculator called \"{}\" already",
                kind.name()
            )));
        }
        self.kinds.push(Arc::new(kind));
        Ok(())
    }

    /// The kinds of calculator a scenario may name, in the order they were added.
    pub fn calculators(&self) -> impl Iterator<Item = &dyn CalculatorKind> {
        self.kinds.iter().map(|kind| kind.as_ref())
    }

    /// The names of the calculators a scenario may name, in the order they were added.
    pub fn calculator_names(&self) -> Vec<String> {
        self.kinds
            .iter()
            .map(|kind| kind.name().to_string())
            .collect()
    }

    fn kind_named(&self, name: &str) -> Option<&Arc<dyn CalculatorKind>> {
        self.kinds.iter().find(|kind| kind.name() == name)
    }

    /// The two calculators of a session, of the kind the model names and with its settings.
    fn calculators_for(&self, model: &crate::model::Model) -> Result<Calculators> {
        let name = &model.calculator.name;
        let kind = self.kind_named(name).ok_or_else(|| {
            let known = self.calculator_names();
            let listed = if known.is_empty() {
                "this engine has none: register one".to_string()
            } else {
                format!("this engine has: {}", known.join(", "))
            };
            Error::scenario(format!(
                "model: calculator.name: no calculator \"{name}\"; {listed}"
            ))
        })?;
        let settings = &model.calculator.settings;
        Calculators::of_kind(Arc::clone(kind), settings, "calculator.settings")
            .map_err(|error| error.in_context("model").as_scenario_error())
    }

    /// Names the build, so that saved worlds and journals record what made them and a
    /// scenario made by another build gives a warning.
    pub fn with_build_name(mut self, name: impl Into<String>) -> Engine {
        self.build_name = Some(name.into());
        self
    }

    /// Starts a session from a scenario.
    ///
    /// The calculators are made, of the kind the model names and with its settings. The
    /// world is built: a ready world is taken as it is, otherwise the actions of the setup
    /// build it from nothing. Then the forces at the start are computed.
    pub fn start(&self, scenario: Scenario) -> Result<Session> {
        let model = scenario.model;
        let mut calculators = self.calculators_for(&model)?;

        let mut setup = Vec::new();
        let (world, world_at_start) = match scenario.beginning {
            WrittenBeginning::World(section) => {
                let world = World::from_section(&section, model.clone())?;
                (world, Some(section))
            }
            WrittenBeginning::Setup(actions) => {
                let mut world = World::empty(model.clone());
                for (number, action) in actions.iter().enumerate() {
                    let outcome =
                        perform(&mut world, &mut calculators, action, false).map_err(|error| {
                            error
                                .in_context(&format!("setup[{number}]"))
                                .as_scenario_error()
                        })?;
                    setup.extend(outcome.resolved);
                }
                (world, None)
            }
        };

        let calculation = evaluate(&world, calculators.run.as_mut(), false).map_err(|failure| {
            Error::scenario(format!(
                "the calculator failed on the initial world: {}",
                failure.message
            ))
        })?;
        let warnings = self.check_against_record(
            &scenario.record,
            calculation.potential_energy,
            world_at_start.is_some(),
            scenario.at_default_values,
        );

        let parameters = parameters_as_started(&scenario.declared_parameters, &scenario.parameters);
        let beginning = Beginning {
            model,
            world: world_at_start,
            setup,
            parameters: scenario.parameters,
        };
        for (number, event) in scenario.events.iter().enumerate() {
            event.check_names(&world, &format!("events[{number}]"))?;
        }
        let waiting = scenario
            .events
            .into_iter()
            .map(Waiting::for_event)
            .collect();
        let run = Run::new(beginning, world.moment());
        let at_start = Boundary {
            at: world.moment(),
            events: Vec::new(),
            applied: Vec::new(),
            errors: Vec::new(),
            run: RunState::Ready,
        };
        let mut session = Session {
            world,
            at_start,
            calculation: Some(calculation),
            waiting,
            replay: scenario.replay,
            replayed: 0,
            run,
            warnings,
            calculators,
            molecules: scenario.molecules,
            calculator_names: self.calculator_names(),
            parameters,
            build_name: self.build_name.clone(),
        };
        // The world is looked at before the first step: an event that holds already happens
        // here, and what a journal did at time zero is done here, so that every boundary
        // taken afterwards is one step further.
        session.at_start = session.look_at_boundary(Vec::new());
        // A scenario that is wrong from its first moment cannot be run: whoever starts it
        // is told so, and does not get a session that is dead already.
        if let RunState::Failed { failure } = &session.run.state {
            return Err(Error::scenario(failure.clone()));
        }
        Ok(session)
    }

    /// Compares the world with what the scenario recorded about itself.
    fn check_against_record(
        &self,
        record: &Record,
        energy: f64,
        starts_from_a_world: bool,
        at_default_values: bool,
    ) -> Vec<String> {
        let mut warnings = Vec::new();

        let recorded_energy = if starts_from_a_world {
            record.world_energy
        } else if at_default_values {
            record.world_energy_at_defaults
        } else {
            None
        };
        let recorded_energy = recorded_energy.map(|energy| energy.in_hartree());
        if let Some(recorded) = recorded_energy {
            if (recorded - energy).abs() > ENERGY_CHECK_TOLERANCE {
                warnings.push(format!(
                    "the initial world has energy {energy} Eh, the scenario says {recorded} Eh: \
                     another build of the engine or another accuracy"
                ));
            }
        }
        if let (Some(recorded), Some(build)) = (&record.engine_build, &self.build_name) {
            if recorded != build {
                warnings.push(format!(
                    "the scenario was made with {recorded}, this is {build}"
                ));
            }
        }
        warnings
    }
}

pub struct Session {
    world: World,
    /// What happened at the start, before any step.
    at_start: Boundary,
    /// What was computed for the world as it stands: the forces a step starts from and the
    /// energy. `None`: the world was changed since, and it is computed again when next
    /// needed. Every change of the world goes through [`Session::apply`], which lets go of
    /// it when the change is one that changes the energy.
    calculation: Option<Calculation>,
    /// The events that have not happened yet, in the order they were given.
    waiting: Vec<Waiting>,
    /// The journal the run replays, if it does, and how many of its entries are done.
    replay: Vec<ReplayStep>,
    replayed: usize,
    run: Run,
    warnings: Vec<String>,
    calculators: Calculators,
    molecules: NamedMolecules,
    /// The names of the calculators the engine that started the session has.
    calculator_names: Vec<String>,
    /// The parameters of the scenario as it declares them, each with the value it was
    /// started with.
    parameters: Value,
    build_name: Option<String>,
}

/// An event that is looked for, with what is remembered about its condition between looks.
struct Waiting {
    event: NamedEvent,
    /// Since when each question of its condition has held (see `Condition::look`).
    since: BTreeMap<String, Moment>,
    /// What could not be asked or told at the last boundary. It is reported when it
    /// changes, not at every boundary it lasts.
    troubles: Vec<String>,
}

impl Waiting {
    fn for_event(event: NamedEvent) -> Waiting {
        Waiting {
            event,
            since: BTreeMap::new(),
            troubles: Vec::new(),
        }
    }
}

/// What happened while the run went on for a time (see [`Session::run_for`]).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RunReport {
    /// Where the world stood before.
    pub from: Moment,
    /// Where it stands now.
    pub at: Moment,
    /// How many steps were taken.
    pub steps: u64,
    /// Everything the engine noticed on the way, in order.
    pub events: Vec<Event>,
    /// What a replayed journal did on the way.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub applied: Vec<JournalEntry>,
    /// What could not be told on the way.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
    /// The state of the run now: `ready` if the time was up, otherwise why it stopped.
    #[serde(flatten)]
    pub run: RunState,
}

/// What an action did.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Intervention {
    pub at: Moment,
    /// The form that went into the world and into the journal.
    pub resolved: Vec<ResolvedAction>,
    /// The bonds the action made or broke and how the composition changed: the same events
    /// a step gives, and they go into the run's events too.
    pub events: Vec<Event>,
    pub report: Option<Report>,
}

/// An action that was applied: what it came to, and what the engine noticed of it.
struct Applied {
    outcome: Outcome,
    events: Vec<Event>,
}

/// The parameters a scenario declares, each with the value a run was started with in place
/// of the scenario's own.
fn parameters_as_started(declared: &Value, values: &crate::parameters::ParameterValues) -> Value {
    let mut parameters = serde_json::Map::new();
    let Value::Object(declared) = declared else {
        return Value::Object(parameters);
    };
    for (name, declaration) in declared {
        let mut parameter = declaration.clone();
        // A value that is the scenario's own stays as the scenario wrote it.
        let own_value = declaration["value"].as_f64();
        if let Some(value) = values.get(name) {
            if own_value != Some(*value) {
                parameter["value"] = serde_json::json!(value);
            }
        }
        parameters.insert(name.clone(), parameter);
    }
    Value::Object(parameters)
}

/// Names for a refusal: `those looked for are: a, b`, or that there are none.
fn listed(introduction: &str, names: &[String]) -> String {
    if names.is_empty() {
        "there are none".to_string()
    } else {
        format!("{introduction}: {}", names.join(", "))
    }
}

/// The formulas of the fragments the world is in, by the bonds given.
fn composition_of(world: &World, bonds: &BondGraph) -> String {
    composition(&world.atoms, &bonds.fragments(&world.atoms))
}

/// The events that tell how the bonds and the composition of the world have changed since
/// they were `bonds_before` and `composition_before`. The world must have judged its bonds.
fn events_of_change(
    world: &World,
    bonds_before: &BondGraph,
    composition_before: &str,
) -> Vec<Event> {
    let at = world.moment();
    let bonds_now = world.bonds();
    // The bonds of atoms that have left the world did not break: the atoms left.
    let bonds_before = bonds_before.among_present(&world.atoms);

    let mut events = Vec::new();
    for change in bond_changes(&world.atoms, &bonds_before, bonds_now) {
        let kind = if change.formed {
            EventKind::BondFormed {
                atoms: change.atoms,
            }
        } else {
            EventKind::BondBroken {
                atoms: change.atoms,
            }
        };
        events.push(Event { at, kind });
    }
    let composition_now = composition_of(world, bonds_now);
    if composition_now != composition_before {
        events.push(Event {
            at,
            kind: EventKind::Composition {
                from: composition_before.to_string(),
                to: composition_now,
            },
        });
    }
    events
}

/// How a frame is written.
pub const FRAME: &[Field] = &[
    Field::required("at", Moment::KIND, "the boundary the world stands at"),
    Field::required(
        "ids",
        Kind::List(&Kind::Text),
        "the id of every atom the world has had",
    ),
    Field::required(
        "numbers",
        Kind::List(&Kind::Count),
        "the atomic number of each",
    ),
    Field::required(
        "present",
        Kind::List(&Kind::YesNo),
        "which of them are in the world now",
    ),
    Field::required(
        "positions",
        <Length<Vec<Vec3>>>::KIND,
        "where each is, in the order of `ids`",
    ),
    Field::required(
        "potential_energy",
        Kind::OrNull(&<Energy>::KIND),
        "the energy at these positions; null: the world was changed since it was computed",
    ),
    Field::required("charge", Kind::Integer, "the charge of the whole world"),
    Field::required("unpaired", Kind::Integer, "its unpaired electrons"),
    Field::required(
        "calculator",
        Kind::Object(CalculatorChoice::FIELDS),
        "the calculator the world is computed with, and its settings as they stand",
    ),
];

/// What a viewer needs to draw the world.
///
/// Every atom the world has had is listed, so that an atom keeps its place in the lists from
/// frame to frame. `present` says which of them are in the world now.
///
/// A frame is complete: with its atoms, charge, unpaired electrons and calculator, a viewer
/// can compute for itself whatever it draws (the orbitals, say) without asking the world.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Frame {
    pub at: Moment,
    pub ids: Vec<String>,
    pub numbers: Vec<usize>,
    pub present: Vec<bool>,
    /// Where the atoms are: one position for each, in the order of `ids`.
    pub positions: Length<Vec<Vec3>>,
    /// `None`: the world was changed since its energy was computed.
    pub potential_energy: Option<Energy>,
    /// The charge of the whole world.
    pub charge: i64,
    /// Its unpaired electrons.
    pub unpaired: i64,
    /// The calculator the world is computed with, and its settings as they stand.
    pub calculator: CalculatorChoice,
}

/// A step the calculator failed on, with the event that reports it.
struct Stall {
    failure: String,
    event: Event,
}

impl Session {
    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn run(&self) -> &Run {
        &self.run
    }

    /// Whether the run goes on, and if not, why.
    pub fn state(&self) -> &RunState {
        &self.run.state
    }

    /// What was noticed at the start that the user should know.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Whether the run is sure to pause by itself: it looks for an event that pauses it and
    /// comes with time alone (`elapsed`). A run that is not goes on for as long as
    /// boundaries are taken, if the atoms never do what its events wait for: it is for the
    /// loop outside to stop.
    pub fn is_sure_to_pause(&self) -> bool {
        self.waiting
            .iter()
            .any(|waiting| waiting.event.pauses && waiting.event.is_sure_to_happen())
    }

    /// The boundary at the start of the run, before any step: the events that held already.
    /// Every boundary [`Session::next_boundary`] gives is one step after the last.
    pub fn boundary_at_start(&self) -> &Boundary {
        &self.at_start
    }

    /// Lets a paused run go on. The events it paused on have happened and do not happen
    /// again. Returns whether the run was paused.
    pub fn resume(&mut self) -> bool {
        let was_paused = matches!(self.run.state, RunState::Paused { .. });
        if was_paused {
            self.run.state = RunState::Ready;
        }
        was_paused
    }

    /// Begins to look for an event. It is looked at for the first time at the next boundary
    /// taken, and happens there if its condition holds already.
    ///
    /// Refused: a name an event of this run has (waiting or happened), an `after` that
    /// names no event of this run, an atom the world does not have.
    pub fn watch(&mut self, event: NamedEvent) -> Result<()> {
        let known = self.event_names();
        let is_known = |name: &str| known.iter().any(|known| known == name);
        if is_known(&event.name) {
            return Err(Error::scenario(format!(
                "there is an event called \"{}\" already: a name tells one moment of the run",
                event.name
            )));
        }
        for waited_for in event.condition.events_waited_for() {
            if !is_known(waited_for) {
                return Err(Error::scenario(format!(
                    "\"after\" names an event of this run, and \"{waited_for}\" is not one; \
                     {}",
                    listed("there are", &known)
                )));
            }
        }
        event.check_names(&self.world, &format!("event \"{}\"", event.name))?;
        self.waiting.push(Waiting::for_event(event));
        Ok(())
    }

    /// Stops looking for an event that has not happened.
    ///
    /// Refused: an event that has happened (it is part of what the run was), one that
    /// another event waits for with `after`, a name that is no event.
    pub fn stop_watching(&mut self, name: &str) -> Result<()> {
        if let Some(happened) = self.run.happened.get(name) {
            let happened_already = Error::scenario(format!(
                "\"{name}\" happened at {} fs: it is no longer looked for",
                happened.time_fs
            ));
            return Err(happened_already.not_now());
        }
        let position = self
            .waiting
            .iter()
            .position(|waiting| waiting.event.name == name)
            .ok_or_else(|| {
                Error::scenario(format!(
                    "no event is called \"{name}\"; {}",
                    listed("those looked for are", &self.names_waited_for())
                ))
            })?;
        let waits_for_it = self
            .waiting
            .iter()
            .find(|waiting| waiting.event.condition.events_waited_for().contains(&name));
        if let Some(other) = waits_for_it {
            return Err(Error::scenario(format!(
                "\"{}\" waits for \"{name}\": stop looking for that one first",
                other.event.name
            )));
        }
        self.waiting.remove(position);
        Ok(())
    }

    /// The names of the events that are looked for and have not happened, in their order.
    pub fn names_waited_for(&self) -> Vec<String> {
        self.waiting
            .iter()
            .map(|waiting| waiting.event.name.clone())
            .collect()
    }

    /// The names of every event of the run: those that happened, then those waited for.
    pub fn event_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.run.happened.keys().cloned().collect();
        names.extend(self.names_waited_for());
        names
    }

    /// The parameters of the scenario the session was started from: each as the scenario
    /// declares it (its unit, its limits, what it is), with the value it was started with.
    pub fn parameters(&self) -> &Value {
        &self.parameters
    }

    /// The molecules of the scenario, which a live `add` may name.
    pub fn molecules(&self) -> &NamedMolecules {
        &self.molecules
    }

    /// The boundary the world stands at.
    pub fn moment(&self) -> Moment {
        self.world.moment()
    }

    /// Takes the next boundary of the run: one step of physics, then a look at the events.
    ///
    /// Every call that gives a boundary has taken one step: the boundary at the start is
    /// [`Session::boundary_at_start`]. `None`: the run does not go on; [`Session::state`]
    /// says why. A run that paused on an event stays paused until [`Session::resume`], and
    /// one that stalled on the calculator stays stalled until
    /// [`Session::retry_after_stall`].
    pub fn next_boundary(&mut self) -> Option<Boundary> {
        if !self.run.state.is_ready() {
            return None;
        }
        match self.advance() {
            Ok(events) => Some(self.look_at_boundary(events)),
            Err(stall) => {
                self.run.events.push(stall.event.clone());
                self.run.state = RunState::Stalled {
                    failure: stall.failure,
                };
                Some(Boundary {
                    at: self.world.moment(),
                    events: vec![stall.event],
                    applied: Vec::new(),
                    errors: Vec::new(),
                    run: self.run.state.clone(),
                })
            }
        }
    }

    /// Runs for a time of the world, or until the run does not go on, whichever comes
    /// first, and says what happened on the way.
    ///
    /// The time is counted from now. This is the way to run without taking every boundary
    /// by hand, and it always comes back: a run that no event pauses stops when the time is
    /// up.
    ///
    /// Refused: a run that does not go on (it is paused, stalled or failed: the refusal says
    /// what to do), a time that is not positive.
    pub fn run_for(&mut self, duration: Duration) -> Result<RunReport> {
        let duration_fs = duration.in_femtoseconds();
        if !(duration_fs.is_finite() && duration_fs > 0.0) {
            return Err(Error::action("run: `for` must be a positive time"));
        }
        let cannot_run = |what_to_do: String| Err(Error::action(what_to_do).not_now());
        match &self.run.state {
            RunState::Ready => {}
            RunState::Paused { on } => {
                return cannot_run(format!(
                    "run: the run is paused on {}: look at the world, act if you want, and \
                     `resume` it first",
                    on.join(", ")
                ))
            }
            RunState::Stalled { failure } => {
                return cannot_run(format!(
                    "run: the run stalled on the calculator ({failure}): change a setting of \
                     the calculator with `set` and `retry` first"
                ))
            }
            RunState::Failed { failure } => {
                return cannot_run(format!("run: the run failed and cannot go on: {failure}"))
            }
        }

        let from = self.world.moment();
        let mut report = RunReport {
            from,
            at: from,
            steps: 0,
            events: Vec::new(),
            applied: Vec::new(),
            errors: Vec::new(),
            run: RunState::Ready,
        };
        while let Some(boundary) = self.next_boundary() {
            report.steps += 1;
            report.events.extend(boundary.events);
            report.applied.extend(boundary.applied);
            report.errors.extend(boundary.errors);
            let time_is_up = time_has_come(boundary.at.time_fs - from.time_fs, duration_fs);
            if time_is_up {
                break;
            }
        }
        report.at = self.world.moment();
        report.run = self.run.state.clone();
        Ok(report)
    }

    /// Lets a run that stalled on the calculator go on: the next boundary tries the same
    /// step again, with whatever has been changed meanwhile. Returns whether the run was
    /// stalled.
    pub fn retry_after_stall(&mut self) -> bool {
        let was_stalled = matches!(self.run.state, RunState::Stalled { .. });
        if was_stalled {
            self.run.state = RunState::Ready;
        }
        was_stalled
    }

    /// Answers a query about the world at this boundary.
    pub fn observe(&mut self, query: &Query) -> Result<Answer> {
        // What is about the session, the session answers; the rest is about the world.
        match query {
            Query::Status => return Ok(self.describe_run()),
            Query::Calculator => return Ok(self.describe_calculator()),
            Query::Molecules => {
                let names = self.molecules.keys().cloned().collect();
                return Ok(Answer::plain(Found::Names(names)));
            }
            _ => {}
        }
        ask(
            &mut self.world,
            self.calculation.as_ref(),
            &mut self.calculators,
            query,
        )
    }

    /// Applies an action at this boundary. It goes into the journal under `by`: what it
    /// resolved to, and `asked`, the action as it was written by whoever asked for it
    /// (`None` if there is no such text). An action that fails changes nothing.
    pub fn intervene(
        &mut self,
        action: &Action,
        asked: Option<&Value>,
        by: &str,
        want_report: bool,
    ) -> Result<Intervention> {
        let at = self.world.moment();
        let applied = self.apply(action, want_report)?;
        self.write_down(at, by, asked.cloned(), applied.outcome.resolved.clone());
        Ok(Intervention {
            at,
            resolved: applied.outcome.resolved,
            events: applied.events,
            report: applied.outcome.report,
        })
    }

    pub fn frame(&self) -> Frame {
        let world = &self.world;
        Frame {
            at: world.moment(),
            ids: world.atoms.iter().map(|atom| atom.id.clone()).collect(),
            numbers: world
                .atoms
                .iter()
                .map(|atom| atom.element.atomic_number())
                .collect(),
            present: world.atoms.iter().map(|atom| !atom.gone).collect(),
            positions: Length::bohr(world.positions.clone()),
            potential_energy: self.potential_energy().map(Energy::hartree),
            charge: world.charge,
            unpaired: world.unpaired,
            calculator: world.model.calculator.clone(),
        }
    }

    /// The energy of the world as it stands, in hartree: the calculator's plus the wall's.
    /// `None`: the world was changed since it was computed.
    pub fn potential_energy(&self) -> Option<f64> {
        let calculation = self.calculation.as_ref()?;
        Some(calculation.potential_energy)
    }

    /// The answer to the query `calculator`.
    fn describe_calculator(&self) -> Answer {
        let kind = self.calculators.kind();
        Answer::plain(Found::Calculator(CalculatorDescription {
            name: kind.name().to_string(),
            about: kind.about().to_string(),
            settings: self.world.model.calculator.settings.clone(),
            may_be_set: crate::shape::schema_of(kind.settings()),
            engine_has: self.calculator_names.clone(),
        }))
    }

    /// The answer to the query `status`.
    fn describe_run(&self) -> Answer {
        Answer::plain(Found::Run(RunDescription {
            state: self.run.state.clone(),
            started: self.run.started_at,
            happened: self.run.happened.clone(),
            waiting_for: self.names_waited_for(),
        }))
    }

    /// The world as a scenario with no events: hand it on, or start from it again.
    pub fn save_world(&self) -> WrittenScenario {
        let world = &self.world;
        WrittenScenario {
            format: FORMAT,
            parameters: BTreeMap::new(),
            model: world.model.clone(),
            molecules: self.molecules.clone(),
            world: Some(world.to_section()),
            setup: None,
            events: Vec::new(),
            replay: Vec::new(),
            meta: WrittenMeta {
                about: None,
                parameters: None,
                check: Record {
                    engine_build: self.build_name.clone(),
                    world_energy: self.potential_energy().map(Energy::hartree),
                    world_energy_at_defaults: None,
                },
            },
        }
    }

    /// The history of the run as a scenario: what it began with, and every action applied
    /// since, resolved, at its time. Running it gives the same run without interpreting
    /// anything again, and pauses where this run stands now, on the event
    /// [`END_OF_THE_JOURNAL`].
    pub fn journal(&self) -> WrittenScenario {
        let run = &self.run;
        let replay = run
            .entries_after_setup()
            .iter()
            .map(|entry| WrittenStep {
                // Times in a journal are counted from the start of the run.
                at: Duration::femtoseconds(entry.at.time_fs - run.started_at.time_fs),
                asked: entry.asked.clone(),
                actions: entry.actions.clone(),
                by: entry.by.clone(),
            })
            .collect();

        let starts_from_a_world = run.beginning.world.is_some();
        WrittenScenario {
            format: FORMAT,
            parameters: BTreeMap::new(),
            model: run.beginning.model.clone(),
            // A journal has every molecule that was added in its resolved actions.
            molecules: NamedMolecules::new(),
            world: run.beginning.world.clone(),
            setup: (!starts_from_a_world).then(|| run.beginning.setup.clone()),
            events: vec![WrittenEvent {
                name: END_OF_THE_JOURNAL.to_string(),
                when: WrittenElapsed {
                    elapsed: Duration::femtoseconds(self.world.time_fs - run.started_at.time_fs),
                },
                pause: true,
            }],
            replay,
            meta: WrittenMeta {
                about: Some(
                    "a journal: what was done at its times, as it was asked for and resolved",
                ),
                parameters: Some(run.beginning.parameters.clone()),
                check: Record {
                    engine_build: self.build_name.clone(),
                    ..Record::default()
                },
            },
        }
    }

    /// One step of physics with the events it brought. On a failure the world stays at its
    /// last boundary.
    fn advance(&mut self) -> std::result::Result<Vec<Event>, Stall> {
        let world = &mut self.world;
        let calculator = self.calculators.run.as_mut();
        let stall = |world: &World, failure: Failure| Stall {
            event: Event {
                at: world.moment(),
                kind: EventKind::EngineFailed {
                    error: failure.message.clone(),
                    converged: failure.converged,
                },
            },
            failure: failure.message,
        };

        // A step starts from the forces on the world as it stands. They are here from the
        // last step, unless an action has changed the world since. Then they are computed
        // from scratch: the electrons the calculator remembers are those of the world as it
        // was before the action, and only a step leads from one calculation to the next.
        let from_scratch = true;
        let calculation = match &mut self.calculation {
            Some(calculation) => calculation,
            none => match evaluate(world, calculator, from_scratch) {
                Ok(computed) => none.insert(computed),
                Err(failure) => return Err(stall(world, failure)),
            },
        };
        let bonds_before = world.bonds().clone();
        let composition_before = composition_of(world, &bonds_before);
        let restarted = match step(world, calculation, calculator) {
            Ok(restarted) => restarted,
            Err(failure) => return Err(stall(world, failure)),
        };
        let bonds_now = BondGraph::judge(&world.atoms, &world.positions, Some(&bonds_before));
        world.bonds = bonds_now;
        let mut events = Vec::new();
        if let Some(restarted) = restarted {
            events.push(Event {
                at: world.moment(),
                kind: EventKind::ElectronsRestarted {
                    jump: Energy::hartree_as_kcal_per_mol(restarted.jump),
                    agrees_now: restarted.agrees_now,
                },
            });
        }
        events.extend(events_of_change(world, &bonds_before, &composition_before));
        Ok(events)
    }

    /// Applies an action: a live one, or one of a journal that is replayed. The bonds it
    /// made or broke go into the events. It is written into the journal by whoever calls
    /// (see [`Session::write_down`]).
    fn apply(&mut self, action: &Action, want_report: bool) -> Result<Applied> {
        let bonds_before = self.world.bonds().clone();
        let composition_before = composition_of(&self.world, &bonds_before);
        let outcome = perform(&mut self.world, &mut self.calculators, action, want_report)?;
        // What was computed held for the world as it was.
        if outcome
            .resolved
            .iter()
            .any(ResolvedAction::changes_the_energy)
        {
            self.calculation = None;
        }

        let mut events = events_of_change(&self.world, &bonds_before, &composition_before);
        // A molecule comes with its bonds. They did not form in this world, and are no news.
        let brought: Vec<&String> = outcome
            .resolved
            .iter()
            .filter_map(|resolved| match resolved {
                ResolvedAction::Add { atoms, .. } => Some(atoms),
                _ => None,
            })
            .flatten()
            .map(|atom| &atom.id)
            .collect();
        events.retain(|event| match &event.kind {
            EventKind::BondFormed { atoms } => !atoms.iter().all(|id| brought.contains(&id)),
            _ => true,
        });
        self.run.events.extend(events.iter().cloned());
        Ok(Applied { outcome, events })
    }

    /// Writes one thing done into the journal: the action as it was asked for, and what it
    /// came to. An action that came to nothing did nothing to the world, and is not
    /// written. Returns the entry.
    fn write_down(
        &mut self,
        at: Moment,
        by: &str,
        asked: Option<Value>,
        actions: Vec<ResolvedAction>,
    ) -> Option<JournalEntry> {
        if actions.is_empty() {
            return None;
        }
        let entry = JournalEntry {
            at,
            by: by.to_string(),
            asked,
            actions,
        };
        self.run.journal.push(entry.clone());
        Some(entry)
    }

    /// What happens at the boundary the world stands at, after the step that led to it:
    /// the journal that is replayed does what it did here, and the events are looked at.
    fn look_at_boundary(&mut self, events: Vec<Event>) -> Boundary {
        self.run.events.extend(events.iter().cloned());
        let mut boundary = Boundary {
            at: self.world.moment(),
            events,
            applied: Vec::new(),
            errors: Vec::new(),
            run: RunState::Ready,
        };

        let looked = self
            .replay_at_boundary(&mut boundary)
            .and_then(|()| self.look_for_events(&mut boundary));
        match looked {
            Ok(paused_on) if !paused_on.is_empty() => {
                self.run.state = RunState::Paused { on: paused_on };
            }
            Ok(_) => {}
            // The run cannot go on. The error says where.
            Err(error) => {
                boundary.errors.push(error.message.clone());
                self.run.state = RunState::Failed {
                    failure: error.message,
                };
            }
        }
        boundary.run = self.run.state.clone();
        boundary
    }

    /// Does the entries of the replayed journal whose time has come.
    ///
    /// A resolved action is exact. If it does not fit the world, the world is not the one
    /// it was resolved for, and a replay that went on without it would be another run: the
    /// error stops this one.
    fn replay_at_boundary(&mut self, boundary: &mut Boundary) -> Result<()> {
        let since_start_fs = self.world.time_fs - self.run.started_at.time_fs;
        while self.replayed < self.replay.len() {
            let number = self.replayed;
            if !time_has_come(since_start_fs, self.replay[number].at_fs) {
                break;
            }
            self.replayed += 1;
            let step = self.replay[number].clone();
            let at = self.world.moment();
            // What the entry has in `do` is done, in its order. What was asked for is
            // carried into the journal of this run, and not read.
            let mut resolved = Vec::new();
            for (part, action) in step.actions.iter().enumerate() {
                let applied = self.apply(action, false).map_err(|error| {
                    error.in_context(&format!("replay[{number}].do[{part}]"))
                })?;
                resolved.extend(applied.outcome.resolved);
                boundary.events.extend(applied.events);
            }
            let entry = self.write_down(at, &step.by, step.asked, resolved);
            boundary.applied.extend(entry);
        }
        Ok(())
    }

    /// Looks at every event that has not happened, in their order. Those whose condition
    /// holds have happened: they are recorded and reported. Returns the names of those that
    /// pause the run.
    ///
    /// An event whose condition cannot be told (the calculator failed, an atom it asks
    /// about has left) does not happen, and says so once. One that asks what cannot be
    /// asked of this world at all is an error, and the run does not go on.
    fn look_for_events(&mut self, boundary: &mut Boundary) -> Result<Vec<String>> {
        let at = self.world.moment();
        let mut paused_on = Vec::new();
        let mut still_waiting = Vec::new();

        // The loop stops at a mistake; whatever it has not come to stays in this iterator.
        let mut not_looked_at = std::mem::take(&mut self.waiting).into_iter();
        let mut mistake = None;
        for mut waiting in not_looked_at.by_ref() {
            let place = format!("event \"{}\"", waiting.event.name);
            let run_so_far = RunSoFar {
                started_fs: self.run.started_at.time_fs,
                happened: &self.run.happened,
            };
            let mut troubles = Vec::new();
            let looked = waiting.event.condition.look(
                &self.world,
                &run_so_far,
                self.calculation.as_ref(),
                &mut self.calculators,
                &mut waiting.since,
                "",
                &mut troubles,
            );
            let seen = match looked {
                Ok(seen) => seen,
                Err(error) => {
                    mistake = Some(error.in_context(&place));
                    still_waiting.push(waiting);
                    break;
                }
            };
            // A trouble that lasts is reported when it begins, not at every boundary.
            if troubles != waiting.troubles {
                for trouble in &troubles {
                    boundary.errors.push(format!("{place}: {trouble}"));
                }
                waiting.troubles = troubles;
            }
            if seen != Seen::Holds {
                still_waiting.push(waiting);
                continue;
            }

            // The earliest moment a part of the condition that had to hold began to.
            let held_since = waiting.since.values().copied().reduce(|earliest, moment| {
                if moment.time_fs < earliest.time_fs {
                    moment
                } else {
                    earliest
                }
            });
            let name = waiting.event.name;
            let happened = Event {
                at,
                kind: EventKind::Named {
                    name: name.clone(),
                    held_since,
                },
            };
            self.run.events.push(happened.clone());
            boundary.events.push(happened);
            self.run.happened.insert(name.clone(), at);
            if waiting.event.pauses {
                paused_on.push(name);
            }
        }
        // Those not looked at because of a mistake before them are waited for still.
        still_waiting.extend(not_looked_at);
        self.waiting = still_waiting;

        match mistake {
            Some(error) => Err(error),
            None => Ok(paused_on),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::calculator::{Calculator, Computed, MadeBy, Request};
    use crate::fields::Fields;
    use crate::integrate::tests::Springs;
    use crate::parameters::ParameterValues;
    use crate::quantity::written::{angstrom, fs, kcal_mol, kelvin};
    use crate::scenario::tests::two_hydrogens;
    use crate::shape::{Field, Kind};
    use crate::units::angstrom_to_bohr;
    use serde_json::{json, Value};

    /// An engine whose calculator `springs` is made by this function.
    pub(crate) fn engine_on<F>(make: F) -> Engine
    where
        F: Fn() -> Box<dyn Calculator> + Send + Sync + 'static,
    {
        let mut engine = Engine::new();
        engine.register_calculator(MadeBy("springs", make)).unwrap();
        engine
    }

    fn engine() -> Engine {
        engine_on(|| Box::new(Springs::new())).with_build_name("springs")
    }

    fn start_with(written: &Value, given: &[(&str, f64)]) -> Result<Session> {
        let given: ParameterValues = given
            .iter()
            .map(|(name, value)| (name.to_string(), *value))
            .collect();
        engine().start(Scenario::from_json(written, &given)?)
    }

    fn start(written: &Value) -> Session {
        start_with(written, &[]).unwrap()
    }

    fn run_until_it_stops(session: &mut Session) -> Vec<Boundary> {
        let mut boundaries = Vec::new();
        while let Some(boundary) = session.next_boundary() {
            boundaries.push(boundary);
        }
        boundaries
    }

    /// An event that pauses the run when it has gone on for this many femtoseconds.
    fn time_is_up(femtoseconds: i64) -> Value {
        json!({ "name": "time is up", "when": { "elapsed": fs(femtoseconds) }, "pause": true })
    }

    /// The names of the events that have happened, with their times, in the order of time.
    fn happened(session: &Session) -> Vec<(String, f64)> {
        let mut happened: Vec<(String, f64)> = session
            .run()
            .happened()
            .iter()
            .map(|(name, at)| (name.clone(), at.time_fs))
            .collect();
        happened.sort_by(|first, second| first.1.total_cmp(&second.1));
        happened
    }

    fn paused_on(names: &[&str]) -> RunState {
        RunState::Paused {
            on: names.iter().map(|name| name.to_string()).collect(),
        }
    }

    fn query(written: Value) -> Query {
        Query::from_json(&written).unwrap()
    }

    fn action(written: Value) -> Action {
        Action::from_json(&written).unwrap()
    }

    fn gap(session: &mut Session) -> f64 {
        let answer = session
            .observe(&query(
                json!({ "query": "distance", "from": ["H1", "H2"], "to": ["H3", "H4"] }),
            ))
            .unwrap();
        answer.written()["amount"].as_f64().unwrap()
    }

    fn push_left_at_right() -> Action {
        action(
            json!({ "action": "push", "what": ["H1", "H2"], "toward": ["H3", "H4"], "energy": kcal_mol(3) }),
        )
    }

    #[test]
    fn a_scenario_builds_its_world() {
        let mut session = start(&two_hydrogens());
        assert_eq!(session.world().ids(), ["H1", "H2", "H3", "H4"]);
        assert!(session.potential_energy().is_some());
        assert_eq!(session.run().journal().len(), 3, "the building, resolved");
        assert!(session
            .run()
            .journal()
            .iter()
            .all(|entry| entry.by == "scenario"));
        assert!((gap(&mut session) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn parameters_change_what_is_built() {
        let mut session = start_with(&two_hydrogens(), &[("gap", 4.5)]).unwrap();
        assert!((gap(&mut session) - 4.5).abs() < 1e-9);
        let error = start_with(&two_hydrogens(), &[("gap", 9.0)]).err().unwrap();
        assert!(error.message.contains("outside its range"));
    }

    /// A kind of calculator with a setting of its own, `patience`: springs that count how
    /// many calculators were made.
    struct Counted {
        made: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl CalculatorKind for Counted {
        fn name(&self) -> &str {
            "counted"
        }

        fn about(&self) -> &str {
            "springs that count how many calculators were made"
        }

        fn settings(&self) -> &'static [Field] {
            const SETTINGS: &[Field] = &[Field::required(
                "patience",
                Kind::Count,
                "how many tries it is given; at least 1",
            )];
            SETTINGS
        }

        fn make(&self, fields: &Fields) -> Result<Box<dyn Calculator>> {
            let patience: u32 = fields.required("patience")?;
            if patience == 0 {
                return Err(Error::action(format!(
                    "{} must be at least 1",
                    fields.name_of("patience")
                )));
            }
            self.made.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(Box::new(Springs::new()))
        }
    }

    /// An engine with the kind `counted`, and the count of the calculators it has made.
    fn engine_that_counts() -> (Engine, Arc<std::sync::atomic::AtomicUsize>) {
        let made = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut engine = Engine::new();
        let kind = Counted {
            made: Arc::clone(&made),
        };
        engine.register_calculator(kind).unwrap();
        (engine, made)
    }

    /// The scenario of two hydrogen molecules, computed by this calculator.
    fn two_hydrogens_computed_by(calculator: Value) -> Value {
        let mut scenario = two_hydrogens();
        scenario["model"]["calculator"] = calculator;
        scenario
    }

    fn start_on(engine: &Engine, written: &Value) -> Result<Session> {
        engine.start(Scenario::from_json(written, &ParameterValues::new())?)
    }

    #[test]
    fn the_scenario_names_its_calculator_and_the_engine_must_have_it() {
        let (mut engine, made) = engine_that_counts();
        assert!(engine.calculator_names().contains(&"counted".to_string()));

        let counted = json!({ "name": "counted", "settings": { "patience": 3 } });
        let session = start_on(&engine, &two_hydrogens_computed_by(counted)).unwrap();
        assert_eq!(
            made.load(std::sync::atomic::Ordering::SeqCst),
            2,
            "run, side"
        );
        // The model says what the world is computed with, as it was written.
        assert_eq!(session.world().model().calculator.name, "counted");

        // A calculator the engine does not have is refused with those it has.
        let unknown = json!({ "name": "GFN9", "settings": {} });
        let refused = start_on(&engine, &two_hydrogens_computed_by(unknown))
            .err()
            .unwrap();
        assert!(
            refused
                .message
                .starts_with("model: calculator.name: no calculator \"GFN9\"; this engine has: "),
            "{}",
            refused.message
        );
        assert!(refused.message.ends_with("counted"), "{}", refused.message);

        // A name means one calculator: it cannot be registered again.
        let again = Counted {
            made: Arc::clone(&made),
        };
        let taken = engine.register_calculator(again).unwrap_err();
        assert_eq!(
            taken.message,
            "there is a calculator called \"counted\" already"
        );
    }

    #[test]
    fn the_settings_of_a_calculator_are_its_own_and_it_refuses_what_it_does_not_know() {
        let (engine, made) = engine_that_counts();
        let refusal = |settings: Value| {
            let calculator = json!({ "name": "counted", "settings": settings });
            let refused = start_on(&engine, &two_hydrogens_computed_by(calculator));
            refused.err().unwrap().message
        };
        assert_eq!(
            refusal(json!({})),
            "model: missing field `calculator.settings.patience`"
        );
        assert_eq!(
            refusal(json!({ "patience": 3, "scf_accuracy": 0.1 })),
            "model: unknown field `calculator.settings.scf_accuracy`; it may have: patience"
        );
        assert_eq!(
            refusal(json!({ "patience": 0 })),
            "model: calculator.settings.patience must be at least 1"
        );
        assert_eq!(made.load(std::sync::atomic::Ordering::SeqCst), 0);

        // Another kind has other settings: springs have none.
        let springs = json!({ "name": "springs", "settings": { "patience": 3 } });
        let refused = start_with(&two_hydrogens_computed_by(springs), &[]);
        assert_eq!(
            refused.err().unwrap().message,
            "model: unknown field `calculator.settings.patience`; nothing may be written here"
        );
    }

    #[test]
    fn a_setting_changed_in_the_run_makes_the_calculators_anew_or_changes_nothing() {
        let (engine, made) = engine_that_counts();
        let made_so_far = || made.load(std::sync::atomic::Ordering::SeqCst);
        let counted = json!({ "name": "counted", "settings": { "patience": 3 } });
        let mut session = start_on(&engine, &two_hydrogens_computed_by(counted)).unwrap();
        let patience =
            |session: &Session| session.world().model().calculator.settings["patience"].clone();
        for _ in 0..4 {
            session.next_boundary().unwrap();
        }

        // The settings it names change, and the two calculators are made with them.
        let more =
            action(json!({ "action": "set", "calculator": { "settings": { "patience": 7 } } }));
        let done = session.intervene(&more, None, "ai", false).unwrap();
        assert_eq!(patience(&session), json!(7));
        assert_eq!(made_so_far(), 4);
        assert_eq!(
            done.resolved[0].to_json(),
            json!({ "action": "set", "calculator": { "settings": { "patience": 7 } } })
        );
        assert!(
            session.potential_energy().is_none(),
            "what was computed was computed otherwise"
        );

        // What the calculator refuses changes nothing: not the model, not the calculators.
        let refused_changes = [
            (
                json!({ "settings": { "patience": 0 } }),
                "set: calculator.settings.patience must be at least 1",
            ),
            (
                json!({ "settings": { "patiense": 9 } }),
                "set: unknown field `calculator.settings.patiense`; it may have: patience",
            ),
            (
                json!({ "name": "springs", "settings": {} }),
                "set: calculator.name cannot be changed in a run: a world computed by another \
                 calculator is another scenario. Only its settings can be changed",
            ),
        ];
        for (change, message) in refused_changes {
            // With another change beside it, which must not be made either.
            let written = json!({
                "action": "set", "calculator": change, "thermostat": { "temperature": kelvin(900) }
            });
            let refused = match Action::from_json(&written) {
                Ok(action) => session.intervene(&action, None, "ai", false).unwrap_err(),
                Err(refused_when_read) => refused_when_read,
            };
            assert_eq!(refused.message, message);
            assert_eq!(patience(&session), json!(7));
            let thermostat = session.world().model().dynamics.thermostat.clone().unwrap();
            assert_eq!(thermostat.temperature_kelvin(), 300.0);
        }
        assert_eq!(made_so_far(), 4);

        // A change that the model refuses leaves the calculators as they were, too.
        let bad_step = action(json!({
            "action": "set", "calculator": { "settings": { "patience": 9 } },
            "dynamics": { "dt": fs(-1) }
        }));
        assert!(session.intervene(&bad_step, None, "ai", false).is_err());
        assert_eq!(patience(&session), json!(7));

        // The run goes on, and its journal replays it with the same change at the same time.
        run_until_it_stops(&mut session);
        let mut replay = start_on(&engine, &session.journal().to_json()).unwrap();
        run_until_it_stops(&mut replay);
        assert_eq!(patience(&replay), json!(7));
        assert_eq!(replay.world().positions(), session.world().positions());
        assert_eq!(replay.world().velocities(), session.world().velocities());
    }

    #[test]
    fn a_setup_may_change_the_settings_of_the_calculator() {
        let (engine, made) = engine_that_counts();
        let counted = json!({ "name": "counted", "settings": { "patience": 3 } });
        let mut scenario = two_hydrogens_computed_by(counted);
        let setup = scenario["setup"].as_array_mut().unwrap();
        setup.push(json!({ "action": "set", "calculator": { "settings": { "patience": 5 } } }));
        let session = start_on(&engine, &scenario).unwrap();
        assert_eq!(
            session.world().model().calculator.settings["patience"],
            json!(5)
        );
        assert_eq!(made.load(std::sync::atomic::Ordering::SeqCst), 4);

        let setup = scenario["setup"].as_array_mut().unwrap();
        setup.push(json!({ "action": "set", "calculator": { "settings": { "patience": 0 } } }));
        let refused = start_on(&engine, &scenario).err().unwrap();
        assert_eq!(
            refused.message,
            "setup[4]: set: calculator.settings.patience must be at least 1"
        );
    }

    #[test]
    fn a_setup_that_cannot_be_carried_out_is_refused_with_the_place() {
        let mut scenario = two_hydrogens();
        scenario["setup"][1]["center"] = scenario["setup"][0]["center"].clone();
        let error = start_with(&scenario, &[]).err().unwrap();
        assert!(
            error.message.starts_with("setup[1]: add: "),
            "{}",
            error.message
        );
    }

    #[test]
    fn the_run_pauses_on_its_event_and_every_boundary_is_a_step() {
        let mut session = start(&two_hydrogens());
        assert_eq!(session.boundary_at_start().at.step, 0);
        assert!(session.is_sure_to_pause());
        let boundaries = run_until_it_stops(&mut session);
        assert_eq!(
            boundaries[0].at.step, 1,
            "the first boundary taken is one step on"
        );
        assert_eq!(boundaries.len(), 40, "40 steps of 0.5 fs");
        let last = boundaries.last().unwrap();
        assert_eq!(last.run, paused_on(&["time is up"]));
        // The event is among what happened at that boundary, by its name.
        assert_eq!(
            last.events.last().unwrap().kind,
            EventKind::Named {
                name: "time is up".into(),
                held_since: None
            }
        );
        assert_eq!(session.state(), &paused_on(&["time is up"]));
        assert!((session.world().time_fs() - 20.0).abs() < 1e-9);
        assert!(
            session.next_boundary().is_none(),
            "a paused run does not go on by itself"
        );
        assert!((session.world().time_fs() - 20.0).abs() < 1e-9);

        // Told to, it goes on. The event has happened and does not happen again.
        assert!(session.resume());
        assert!(!session.is_sure_to_pause());
        for _ in 0..4 {
            let boundary = session.next_boundary().unwrap();
            assert_eq!(boundary.run, RunState::Ready);
        }
        assert_eq!(happened(&session).len(), 1);
        assert!((session.world().time_fs() - 22.0).abs() < 1e-9);
        assert!(!session.resume(), "it was not paused");
    }

    #[test]
    fn two_runs_of_one_scenario_are_the_same_to_the_bit() {
        let mut first = start(&two_hydrogens());
        let mut second = start(&two_hydrogens());
        run_until_it_stops(&mut first);
        run_until_it_stops(&mut second);
        assert_eq!(first.world().positions(), second.world().positions());
        assert_eq!(first.world().velocities(), second.world().velocities());
        assert_eq!(first.run().events(), second.run().events());
    }

    #[test]
    fn events_happen_on_conditions_and_after_one_another_and_pause_if_they_say_so() {
        let mut scenario = two_hydrogens();
        scenario["events"] = json!([
            {
                "name": "impossible", "pause": true,
                "when": { "ask": { "query": "distance", "from": ["H1", "H2"], "to": ["H3", "H4"] }, "below": angstrom(0.01) }
            },
            {
                // The two atoms are bonded from the start: it has held for 3 fs at 3 fs.
                "name": "bonded", "pause": false,
                "when": { "ask": { "query": "bond", "between": ["H1", "H2"] }, "is": true, "hold": fs(3) }
            },
            { "name": "later", "pause": true, "when": { "after": "bonded", "plus": fs(5) } },
            { "name": "same time", "pause": true, "when": { "after": "later", "plus": fs(0) } },
            time_is_up(500)
        ]);
        let mut session = start(&scenario);
        let boundaries = run_until_it_stops(&mut session);

        // An event that does not pause is recorded and the run goes on.
        let at_three = boundaries.iter().find(|b| b.at.time_fs == 3.0).unwrap();
        assert_eq!(at_three.run, RunState::Ready);
        assert_eq!(
            at_three.events.last().unwrap().kind,
            EventKind::Named {
                name: "bonded".into(),
                held_since: Some(Moment {
                    step: 0,
                    time_fs: 0.0
                })
            }
        );

        // Two that pause at one boundary are both said.
        assert_eq!(session.state(), &paused_on(&["later", "same time"]));
        assert_eq!(session.world().time_fs(), 8.0);
        assert_eq!(
            happened(&session),
            [
                ("bonded".to_string(), 3.0),
                ("later".to_string(), 8.0),
                ("same time".to_string(), 8.0)
            ]
        );
        assert_eq!(session.names_waited_for(), ["impossible", "time is up"]);
        // The named events are in the run's events with the bonds and the compositions.
        let named = session
            .run()
            .events()
            .iter()
            .filter(|event| matches!(event.kind, EventKind::Named { .. }))
            .count();
        assert_eq!(named, 3);

        // Nothing was done to the world: the journal has the building of it and no more.
        assert!(session.run().entries_after_setup().is_empty());
        assert!(boundaries
            .iter()
            .all(|boundary| boundary.applied.is_empty()));
    }

    #[test]
    fn an_event_that_holds_at_the_start_happens_at_the_start() {
        let mut scenario = two_hydrogens();
        scenario["events"] = json!([{
            "name": "bonded", "pause": true,
            "when": { "ask": { "query": "bond", "between": ["H1", "H2"] }, "is": true }
        }]);
        let mut session = start(&scenario);
        assert_eq!(session.boundary_at_start().run, paused_on(&["bonded"]));
        assert!(session.next_boundary().is_none(), "paused before any step");
        assert!(session.resume());
        assert_eq!(session.next_boundary().unwrap().at.step, 1);
    }

    #[test]
    fn whoever_drives_the_run_acts_on_what_the_pause_shows() {
        // What is to be done in the middle of a run is done by whoever looks at a pause.
        let mut scenario = two_hydrogens();
        scenario["events"] = json!([
            { "name": "a while", "when": { "elapsed": fs(5) }, "pause": true },
            time_is_up(10)
        ]);
        let mut session = start(&scenario);
        run_until_it_stops(&mut session);
        assert_eq!(session.state(), &paused_on(&["a while"]));

        // Paused, the world is asked about and acted on as at any boundary.
        assert!(gap(&mut session) > 0.0);
        session
            .intervene(&push_left_at_right(), None, "ai", false)
            .unwrap();
        assert_eq!(
            session.state(),
            &paused_on(&["a while"]),
            "acting does not resume"
        );

        assert!(session.resume());
        run_until_it_stops(&mut session);
        assert_eq!(session.state(), &paused_on(&["time is up"]));
        assert_eq!(session.world().time_fs(), 10.0);
        // What was done at the pause is in the journal at its time.
        let done = session.run().entries_after_setup();
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].at.time_fs, 5.0);
    }

    #[test]
    fn events_can_be_looked_for_and_given_up_while_the_run_goes() {
        let mut scenario = two_hydrogens();
        scenario["events"] = json!([]);
        let mut session = start(&scenario);
        assert!(!session.is_sure_to_pause());
        // An event is read knowing the events the run has, as a host that speaks JSON does.
        let watch = |session: &mut Session, written: Value| -> Result<()> {
            let event = crate::api::read_event(session, &written)?;
            session.watch(event)
        };

        for _ in 0..4 {
            session.next_boundary().unwrap();
        }
        // It holds already. It is looked at when the next boundary is taken.
        let bonded = json!({
            "name": "bonded", "pause": true, "when": { "ask": { "query": "bond", "between": ["H1", "H2"] }, "is": true }
        });
        watch(&mut session, bonded.clone()).unwrap();
        assert_eq!(session.state(), &RunState::Ready);
        let next = session.next_boundary().unwrap();
        assert_eq!(next.run, paused_on(&["bonded"]));
        assert_eq!(next.at.time_fs, 2.5);

        // A name tells one moment of the run: it is not given twice, happened or not.
        let twice = watch(&mut session, bonded).unwrap_err();
        assert!(
            twice
                .message
                .starts_with("event: there is an event called \"bonded\" already"),
            "{}",
            twice.message
        );
        // The atoms and fragments it asks about are those of the world as it is.
        let close = json!({
            "name": "close", "pause": true,
            "when": { "ask": { "query": "distance", "from": "lefft", "to": ["H3", "H4"] }, "below": angstrom(1) }
        });
        let slip = watch(&mut session, close).unwrap_err();
        assert!(
            slip.message.starts_with(
                "event \"close\".when: \"lefft\" is not an atom of the world. Atoms are named by"
            ),
            "{}",
            slip.message
        );
        // `elapsed` is counted from the start of the run, whenever the event was given.
        watch(&mut session, time_is_up(4)).unwrap();
        // An event may wait for another event of this run, and for no other.
        let later = json!({
            "name": "later", "pause": true, "when": { "after": "time is up", "plus": fs(1) }
        });
        watch(&mut session, later).unwrap();
        let after_nobody = json!({
            "name": "never", "pause": true, "when": { "after": "nobody", "plus": fs(1) }
        });
        let refused = watch(&mut session, after_nobody).unwrap_err();
        assert!(
            refused.message.contains(
                "\"nobody\" is not: the events before this one are: bonded, time is up, later"
            ),
            "{}",
            refused.message
        );

        // Giving up: not what happened, not what another waits for, not what is not there.
        let happened_already = session.stop_watching("bonded").unwrap_err();
        assert_eq!(
            happened_already.message,
            "\"bonded\" happened at 2.5 fs: it is no longer looked for"
        );
        let waited_for = session.stop_watching("time is up").unwrap_err();
        assert_eq!(
            waited_for.message,
            "\"later\" waits for \"time is up\": stop looking for that one first"
        );
        let unknown = session.stop_watching("laterr").unwrap_err();
        assert_eq!(
            unknown.message,
            "no event is called \"laterr\"; those looked for are: time is up, later"
        );
        session.stop_watching("later").unwrap();

        assert!(session.resume());
        run_until_it_stops(&mut session);
        assert_eq!(session.state(), &paused_on(&["time is up"]));
        assert_eq!(session.world().time_fs(), 4.0);
        session.resume();
        for _ in 0..10 {
            assert_eq!(session.next_boundary().unwrap().run, RunState::Ready);
        }
    }

    #[test]
    fn an_event_about_what_the_world_does_not_have_does_not_start() {
        let mut scenario = two_hydrogens();
        // "lefft" is a slip of the pen: the world has ["H1", "H2"].
        scenario["events"] = json!([
            time_is_up(20),
            {
                "name": "close", "pause": true,
                "when": { "ask": { "query": "distance", "from": "lefft", "to": ["H3", "H4"] }, "below": angstrom(1) }
            }
        ]);
        // Whoever starts it is told: there is no run that waits for what never comes.
        let refused = start_with(&scenario, &[]).err().unwrap();
        assert!(
            refused
                .message
                .starts_with("events[1].when: \"lefft\" is not an atom of the world."),
            "{}",
            refused.message
        );
    }

    #[test]
    fn a_condition_on_a_value_that_is_not_there_is_neither_yes_nor_no() {
        let mut scenario = two_hydrogens();
        // Without a thermostat a collision has no thermal energy to compare with.
        scenario["model"]["dynamics"]["thermostat"] = json!(null);
        scenario["setup"].as_array_mut().unwrap().pop();
        let thermal = json!({
            "ask": { "query": "collision", "of": ["H1", "H2"], "with": ["H3", "H4"] }, "field": "thermal", "above": kcal_mol(0)
        });
        scenario["events"] = json!([
            { "name": "warm", "pause": false, "when": thermal },
            { "name": "not warm", "pause": false, "when": { "not": thermal } },
            {
                // At rest the two aim nowhere: there is no impact parameter either.
                "name": "aimed", "pause": false,
                "when": {
                    "ask": { "query": "collision", "of": ["H1", "H2"], "with": ["H3", "H4"] }, "field": "impact",
                    "below": angstrom(1)
                }
            },
            time_is_up(4)
        ]);
        let mut session = start(&scenario);
        let boundaries = run_until_it_stops(&mut session);

        // Nothing is wrong, so the run goes on to its pause. And nothing is known, so
        // neither the event nor its opposite happens.
        assert_eq!(session.state(), &paused_on(&["time is up"]));
        let names: Vec<String> = happened(&session)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        // The impact parameter is there as soon as the two move, and then its event happens.
        assert_eq!(names, ["aimed", "time is up"]);

        // What cannot be told is said once, where it begins, and not at every boundary.
        let mut told: Vec<String> = vec![];
        told.extend(session.boundary_at_start().errors.iter().cloned());
        told.extend(boundaries.iter().flat_map(|b| b.errors.iter().cloned()));
        let about_the_scale: Vec<&String> = told
            .iter()
            .filter(|trouble| trouble.starts_with("event \"warm\""))
            .collect();
        assert_eq!(about_the_scale.len(), 1, "{told:?}");
        assert!(about_the_scale[0].contains("there is no such value now"));
    }

    #[test]
    fn a_journal_that_does_not_fit_the_world_stops_the_run() {
        // A resolved action is exact, as a journal has it. If it does not fit, the world is
        // not the one it was resolved for, and going on would be another run.
        let mut scenario = two_hydrogens_and_one_that_left();
        scenario["replay"] = json!([{
            "at": fs(1), "by": "ai",
            "do": [{ "action": "translate", "atoms": ["H5"], "by": { "unit": "bohr", "amount": [0, 0, 1] } }]
        }]);
        let mut session = start(&scenario);
        let boundaries = run_until_it_stops(&mut session);

        let last = boundaries.last().unwrap();
        assert_eq!(last.at.time_fs, 1.0);
        let RunState::Failed { failure } = session.state() else {
            panic!("the run stopped: {:?}", session.state());
        };
        assert_eq!(
            failure,
            "replay[0].do[0]: translate: atom H5 has left the world"
        );
        assert_eq!(&last.errors[0], failure);
        assert!(
            session.next_boundary().is_none(),
            "a failed run does not go on"
        );
        assert!(!session.resume(), "it is not paused");
        assert!(
            !session.retry_after_stall(),
            "and there is nothing to retry"
        );

        // The same from an agent is refused, says it is no mistake, and the run goes on.
        let mut session = start(&two_hydrogens());
        let nothing_there =
            json!({ "action": "remove", "what": { "bonded_to": ["H1", "H2"] }, "charge": 0 });
        let refused = session
            .intervene(&action(nothing_there), None, "ai", false)
            .unwrap_err();
        assert_eq!(refused.consequence, crate::error::Consequence::NotNow);
        assert_eq!(session.state(), &RunState::Ready);
    }

    #[test]
    fn not_makes_no_yes_of_a_question_that_has_no_answer() {
        let mut scenario = two_hydrogens();
        // H5 will have left the world. Whether it is far from H1 or near it cannot be told
        // then, and the opposite of what cannot be told cannot be told either.
        let far = json!({ "ask": { "query": "distance", "from": "H1", "to": "H5" }, "above": angstrom(50) });
        let near = json!({ "ask": { "query": "distance", "from": "H1", "to": "H5" }, "below": angstrom(1) });
        // A charge by an atom that is not among those asked about is not there either.
        let no_charge =
            json!({ "ask": { "query": "charges", "of": ["H1", "H2"] }, "field": "H3", "below": 5 });
        scenario["events"] = json!([]);
        let mut session = start(&scenario);
        let third = action(json!({
            "action": "add", "center": angstrom([0, 8, 0]),
            "molecule": { "charge": 0, "elements": ["H", "H"],
            "positions": angstrom([[0.0, 0.0, 0.0], [0.74, 0.0, 0.0]]) }
        }));
        session.intervene(&third, None, "ai", false).unwrap();
        let events = [
            json!({ "name": "far", "pause": false, "when": far }),
            json!({ "name": "not near", "pause": false, "when": { "not": near } }),
            json!({ "name": "charged", "pause": false, "when": no_charge.clone() }),
            json!({ "name": "not charged", "pause": false, "when": { "not": no_charge } }),
            json!({ "name": "what is known decides", "pause": false, "when": { "any": [
                { "ask": { "query": "bond", "between": ["H1", "H2"] }, "is": true },
                { "ask": { "query": "distance", "from": "H1", "to": "H5" }, "below": angstrom(1) }
            ] } }),
            time_is_up(3),
        ];
        for written in events {
            let event = crate::api::read_event(&session, &written).unwrap();
            session.watch(event).unwrap();
        }
        // The molecule the events ask about leaves before they are first looked at.
        let leave = action(json!({ "action": "remove", "what": ["H5", "H6"], "charge": 0 }));
        session.intervene(&leave, None, "ai", false).unwrap();
        run_until_it_stops(&mut session);

        assert_eq!(session.state(), &paused_on(&["time is up"]));
        let names: Vec<String> = happened(&session)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["what is known decides", "time is up"]);
    }

    /// Springs whose questions on the side (those asked afresh) fail when `fails` says so,
    /// by the number of the question. The steps of the run are never afresh and never fail;
    /// the run asks afresh only after an action, and the tests that use this make none.
    struct SideFails {
        springs: Springs,
        questions: usize,
        fails: fn(usize) -> bool,
    }

    impl Calculator for SideFails {
        fn compute(&mut self, request: &Request) -> std::result::Result<Computed, Failure> {
            if request.fresh {
                let number = self.questions;
                self.questions += 1;
                if (self.fails)(number) {
                    return Err(Failure {
                        message: "did not converge".into(),
                        converged: false,
                    });
                }
            }
            self.springs.compute(request)
        }
    }

    fn start_where_questions_fail(scenario: &Value, fails: fn(usize) -> bool) -> Session {
        let engine = engine_on(move || {
            Box::new(SideFails {
                springs: Springs::new(),
                questions: 0,
                fails,
            })
        });
        let scenario = Scenario::from_json(scenario, &ParameterValues::new()).unwrap();
        engine.start(scenario).unwrap()
    }

    /// A condition that needs the calculator and always holds when it can be told.
    fn charge_is_small() -> Value {
        json!({ "ask": { "query": "charges", "of": "H1" }, "field": "H1", "below": 5 })
    }

    #[test]
    fn an_event_happens_at_the_first_boundary_its_condition_can_be_told_at() {
        let mut scenario = two_hydrogens();
        scenario["events"] = json!([
            { "name": "small", "pause": false, "when": charge_is_small() },
            time_is_up(5)
        ]);
        // No answer for the first five questions; then the condition is found to hold.
        let mut session = start_where_questions_fail(&scenario, |number| number < 5);
        let mut boundaries = vec![session.boundary_at_start().clone()];
        boundaries.extend(run_until_it_stops(&mut session));

        assert_eq!(
            session.run().happened()["small"].time_fs,
            2.5,
            "the first boundary it could be told at"
        );
        // A trouble that lasts is told when it begins, not at every boundary.
        let reported: Vec<&String> = boundaries.iter().flat_map(|b| &b.errors).collect();
        assert_eq!(reported.len(), 1, "{reported:?}");
        assert!(reported[0].starts_with("event \"small\": "), "{reported:?}");
        assert!(reported[0].contains("did not converge"), "{reported:?}");
        assert_eq!(session.state(), &paused_on(&["time is up"]));
    }

    #[test]
    fn a_live_action_goes_into_the_journal_under_its_author() {
        let mut session = start(&two_hydrogens());
        let done = session
            .intervene(&push_left_at_right(), None, "ai", true)
            .unwrap();
        assert_eq!(done.resolved[0].name(), "set_state");
        assert_eq!(session.run().journal().last().unwrap().by, "ai");

        let at_nobody = action(
            json!({ "action": "push", "what": ["H1", "H2"], "toward": "nobody", "energy": kcal_mol(3) }),
        );
        assert!(session.intervene(&at_nobody, None, "ai", true).is_err());
        assert_eq!(
            session.run().journal().len(),
            4,
            "a refused action leaves no trace"
        );
    }

    #[test]
    fn the_run_can_be_asked_for() {
        let mut scenario = two_hydrogens();
        scenario["events"] = json!([
            { "name": "a while", "when": { "elapsed": fs(2) }, "pause": false },
            time_is_up(20)
        ]);
        let mut session = start(&scenario);

        let run = session
            .observe(&query(json!({ "query": "status" })))
            .unwrap()
            .written();
        assert_eq!(run["state"], json!("ready"));
        assert_eq!(run["waiting_for"], json!(["a while", "time is up"]));
        assert_eq!(run["happened"], json!({}));
        assert_eq!(
            run["started"]["time"],
            json!({ "unit": "fs", "amount": 0.0 })
        );

        run_until_it_stops(&mut session);
        let run = session
            .observe(&query(json!({ "query": "status" })))
            .unwrap()
            .written();
        assert_eq!(run["state"], json!("paused"));
        assert_eq!(run["on"], json!(["time is up"]));
        assert_eq!(run["waiting_for"], json!([]));
        assert_eq!(run["happened"]["a while"]["time"], json!(fs(2.0)));
        assert_eq!(run["happened"]["time is up"]["step"], json!(40));

        // What the world has, a session answers as it answers any query.
        let world = session
            .observe(&query(json!({ "query": "world" })))
            .unwrap()
            .written();
        assert_eq!(world["atoms"][0]["id"], json!("H1"));
    }

    #[test]
    fn a_saved_world_keeps_the_molecules_an_add_may_name() {
        let mut scenario = two_hydrogens();
        scenario["events"] = json!([]);
        let session = start(&scenario);
        let saved = session.save_world().to_json();
        assert!(saved["molecules"]["h2"].is_object(), "{saved}");

        let mut loaded = start(&saved);
        let by_name = json!({ "action": "add", "molecule": "h2", "center": angstrom([0, 9, 0]) });
        let read = crate::api::read_action(&loaded, &by_name).unwrap();
        assert!(matches!(read, Action::Add(_)), "{read:?}");

        // A molecule comes with its bonds: they did not form here, and are not events. That
        // there is one fragment more is.
        let added = loaded.intervene(&read, None, "ai", false).unwrap();
        let kinds: Vec<Value> = added
            .events
            .iter()
            .map(|event| serde_json::to_value(event).unwrap()["type"].clone())
            .collect();
        assert_eq!(kinds, [json!("composition")]);
    }

    #[test]
    fn what_an_action_does_to_the_bonds_and_the_composition_is_an_event() {
        let mut session = start(&two_hydrogens());
        let events_before = session.run().events().len();

        // A hydrogen atom added far away changes the composition and no bond.
        let far = action(json!({
            "action": "add", "center": angstrom([0, 9, 0]),
            "molecule": { "charge": 0, "elements": ["H"],
            "positions": angstrom([[0, 0, 0]]) }
        }));
        let added = session.intervene(&far, None, "ai", false).unwrap();
        assert_eq!(
            serde_json::to_value(&added.events).unwrap(),
            json!([{
                "at": { "step": 0, "time": fs(0.0) },
                "type": "composition", "from": "2 H2", "to": "2 H2 + H"
            }])
        );

        // Put next to a molecule, with the bond meant, it bonds: that is an event too.
        let close = action(json!({
            "action": "place", "what": "H5", "may_bond": true,
            "at": { "from": "H1", "distance": angstrom(0.8), "along": { "from": "H2", "to": "H1" } }
        }));
        let placed = session.intervene(&close, None, "ai", false).unwrap();
        let kinds: Vec<&EventKind> = placed.events.iter().map(|event| &event.kind).collect();
        let bond_formed = EventKind::BondFormed {
            atoms: ["H1".to_string(), "H5".to_string()],
        };
        assert_eq!(kinds[0], &bond_formed);
        assert!(matches!(kinds[1], EventKind::Composition { to, .. } if to == "H3 + H2"));

        // The run remembers them with the events of its steps.
        assert_eq!(session.run().events().len(), events_before + 3);
        // The next step sees the bond as there already and does not report it again.
        let next = session.next_boundary().unwrap();
        assert!(!next
            .events
            .iter()
            .any(|event| matches!(event.kind, EventKind::BondFormed { .. })));
    }

    #[test]
    fn times_of_events_and_of_a_journal_are_counted_from_the_start_of_the_run() {
        // A world saved with 5 fs behind it.
        let mut earlier = two_hydrogens();
        earlier["events"] = json!([]);
        let mut session = start(&earlier);
        for _ in 0..10 {
            session.next_boundary();
        }
        let mut saved = session.save_world().to_json();
        assert_eq!(saved["world"]["time"], json!(fs(5.0)));
        assert!(
            saved.get("events").is_none(),
            "a saved world looks for nothing"
        );

        // A run on it does not care where the clock of the world stands.
        saved["events"] = json!([
            { "name": "early", "when": { "elapsed": fs(1) }, "pause": true },
            { "name": "later", "when": { "after": "early", "plus": fs(2) }, "pause": false },
            time_is_up(4)
        ]);
        let mut later = start(&saved);
        run_until_it_stops(&mut later);
        assert_eq!(later.state(), &paused_on(&["early"]));
        later.intervene(&push_left_at_right(), None, "ai", false).unwrap();
        later.resume();
        run_until_it_stops(&mut later);

        assert_eq!(
            happened(&later),
            [
                ("early".to_string(), 6.0),
                ("later".to_string(), 8.0),
                ("time is up".to_string(), 9.0)
            ]
        );
        assert_eq!(later.world().time_fs(), 9.0, "4 fs after it started at 5");

        // Its journal is written the same way, and replays from the same world. It has what
        // was done and where the run stood, not the events the run looked for.
        let journal = later.journal();
        assert_eq!(journal.replay.len(), 1);
        assert_eq!(journal.replay[0].at, Duration::femtoseconds(1.0));
        assert_eq!(journal.events.len(), 1);
        assert_eq!(journal.events[0].when.elapsed, Duration::femtoseconds(4.0));
        let mut replay = start(&journal.to_json());
        run_until_it_stops(&mut replay);
        assert_eq!(replay.state(), &paused_on(&[END_OF_THE_JOURNAL]));
        assert_eq!(replay.world().time_fs(), 9.0);
        assert_eq!(replay.world().positions(), later.world().positions());
    }

    #[test]
    fn what_the_engine_writes_is_what_the_tables_of_a_scenario_say() {
        // A run with every kind of resolved action in its journal.
        let mut session = start(&two_hydrogens());
        let actions = [
            json!({ "action": "push", "what": ["H1", "H2"], "toward": ["H3", "H4"], "energy": kcal_mol(3) }),
            json!({
                "action": "place", "what": ["H3", "H4"],
                "at": { "from": ["H1", "H2"], "distance": angstrom(4) }
            }),
            json!({
                "action": "orient", "what": ["H3", "H4"],
                "axis": { "from": "H3", "to": "H4" }, "toward": ["H1", "H2"]
            }),
            json!({
                "action": "add", "center": angstrom([0, 9, 0]),
                "molecule": { "charge": 0, "elements": ["H", "H"],
                "positions": angstrom([[0.0, 0.0, 0.0], [0.74, 0.0, 0.0]]) }
            }),
            json!({ "action": "remove", "what": ["H5", "H6"], "charge": 0 }),
            json!({ "action": "set", "thermostat": { "temperature": kelvin(350) } }),
        ];
        for written in actions {
            session.intervene(&action(written), None, "ai", false).unwrap();
        }
        session.next_boundary().unwrap();

        let fits_a_scenario = |written: &Value, what: &str| {
            let fitted = crate::shape::fits_fields(written, Scenario::FIELDS, what);
            assert_eq!(fitted, Ok(()), "{what}");
        };
        let journal = session.journal().to_json();
        let ops: Vec<&str> = journal["replay"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|entry| entry["do"].as_array().unwrap())
            .map(|resolved| resolved["action"].as_str().unwrap())
            .collect();
        assert_eq!(
            ops,
            [
                "set_state",
                "translate",
                "rotate",
                "add_atoms",
                "remove_atoms",
                "set"
            ]
        );
        fits_a_scenario(&journal, "journal");
        fits_a_scenario(&session.save_world().to_json(), "saved world");
        // And both are read back.
        assert!(start_with(&journal, &[]).is_ok());
        assert!(start_with(&session.save_world().to_json(), &[]).is_ok());
    }

    #[test]
    fn a_replayed_run_keeps_the_authors_of_its_actions() {
        let mut session = start(&two_hydrogens());
        while let Some(boundary) = session.next_boundary() {
            if boundary.at.time_fs == 5.0 {
                session
                    .intervene(&push_left_at_right(), None, "ai", false)
                    .unwrap();
                let warmer = action(
                    json!({ "action": "set", "thermostat": { "temperature": kelvin(500) } }),
                );
                session.intervene(&warmer, None, "user", false).unwrap();
            }
        }
        let authors = |session: &Session| -> Vec<String> {
            session
                .run()
                .entries_after_setup()
                .iter()
                .map(|entry| entry.by.clone())
                .collect()
        };
        assert_eq!(authors(&session), ["ai", "user"]);

        let mut replay = start(&session.journal().to_json());
        let boundaries = run_until_it_stops(&mut replay);
        assert_eq!(authors(&replay), ["ai", "user"], "as in the run it replays");
        // What a replay does at a boundary, the boundary says.
        let at_five = boundaries.iter().find(|b| b.at.time_fs == 5.0).unwrap();
        assert_eq!(at_five.applied.len(), 2);
        // And so does the journal of the replay: it can be handed on again.
        assert_eq!(replay.journal().replay, session.journal().replay);
        assert_eq!(replay.journal().events, session.journal().events);
    }

    #[test]
    fn the_journal_replays_the_run_to_the_bit() {
        let mut scenario = two_hydrogens();
        scenario["events"] = json!([time_is_up(30)]);
        let mut session = start(&scenario);
        // An action before the first step is replayed before the first step.
        let warmer =
            action(json!({ "action": "set", "thermostat": { "temperature": kelvin(500) } }));
        session.intervene(&warmer, None, "user", false).unwrap();
        while let Some(boundary) = session.next_boundary() {
            if boundary.at.time_fs == 15.0 {
                session
                    .intervene(&push_left_at_right(), None, "ai", false)
                    .unwrap();
            }
        }

        let journal = session.journal();
        assert_eq!(journal.replay.len(), 2);
        assert_eq!(journal.replay[0].at, Duration::femtoseconds(0.0));
        assert_eq!(journal.replay[1].by, "ai");

        // The journal goes through text, as it would between programs.
        let written = serde_json::to_string(&journal).unwrap();
        let mut replay = start(&serde_json::from_str(&written).unwrap());
        assert_eq!(replay.boundary_at_start().applied.len(), 1);
        run_until_it_stops(&mut replay);
        assert_eq!(replay.world().time_fs(), session.world().time_fs());
        assert_eq!(replay.world().positions(), session.world().positions());
        assert_eq!(replay.world().velocities(), session.world().velocities());
    }

    #[test]
    fn the_journal_keeps_what_was_asked_for_beside_what_it_came_to() {
        let mut scenario = two_hydrogens();
        scenario["events"] = json!([time_is_up(10)]);
        let mut session = start(&scenario);
        let asked = json!({
            "action": "push", "what": ["H1", "H2"], "toward": ["H3", "H4"], "energy": kcal_mol(3)
        });
        session
            .intervene(&action(asked.clone()), Some(&asked), "user", false)
            .unwrap();
        let shaken = json!({
            "action": "shake", "molecules": [{ "fragment_of": "H1" }, { "fragment_of": "H3" }],
            "temperature": kelvin(300), "duration": fs(5), "seed": 1
        });
        let done = session
            .intervene(&action(shaken.clone()), Some(&shaken), "ai", false)
            .unwrap();
        run_until_it_stops(&mut session);

        let journal = session.journal().to_json();
        let entries = journal["replay"].as_array().unwrap();
        assert_eq!(entries.len(), 2, "one entry for each thing done");
        assert_eq!(entries[0]["asked"], asked);
        assert_eq!(entries[0]["do"][0]["action"], json!("set_state"));
        assert_eq!(entries[1]["asked"], shaken);
        assert_eq!(entries[1]["do"].as_array().unwrap().len(), done.resolved.len());

        // The replay does what the entries came to, to the bit, and reads nothing of what
        // was asked for: a name the world never had does not stop it.
        let mut with_other_words = journal.clone();
        with_other_words["replay"][0]["asked"] = json!({ "action": "push", "what": "nobody" });
        let mut replay = start(&with_other_words);
        assert_eq!(replay.boundary_at_start().applied.len(), 2);
        run_until_it_stops(&mut replay);
        assert_eq!(replay.world().positions(), session.world().positions());
        assert_eq!(replay.world().velocities(), session.world().velocities());
        // What was asked for is carried into the journal of the replay as it is written.
        let again = replay.journal().to_json();
        assert_eq!(again["replay"][0]["asked"]["what"], json!("nobody"));
        assert_eq!(again["replay"][1], journal["replay"][1]);

        // An entry whose action came to several is done in their order, as one thing done.
        let up = json!({
            "action": "translate", "atoms": ["H1", "H2"], "by": { "unit": "bohr", "amount": [0, 0, 1] }
        });
        let mut twice = two_hydrogens();
        twice["replay"] = json!([{ "at": fs(0), "by": "ai", "do": [up, up] }]);
        let moved = start(&twice);
        let applied = &moved.boundary_at_start().applied;
        assert_eq!(applied.len(), 1);
        assert_eq!(applied[0].actions.len(), 2);
        let height = |session: &Session| session.world().positions()[0][2];
        assert!((height(&moved) - height(&start(&two_hydrogens())) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn a_saved_world_loads_to_the_bit_and_goes_on_the_same() {
        let mut scenario = two_hydrogens();
        scenario["events"] = json!([]);
        let mut session = start(&scenario);
        for _ in 0..10 {
            session.next_boundary();
        }
        let written = serde_json::to_string(&session.save_world()).unwrap();
        let mut loaded = start(&serde_json::from_str(&written).unwrap());
        assert!(loaded.warnings().is_empty(), "{:?}", loaded.warnings());
        assert_eq!(loaded.world().positions(), session.world().positions());
        assert_eq!(loaded.world().velocities(), session.world().velocities());
        assert_eq!(
            loaded.world().model(),
            session.world().model(),
            "the thermostat's stream goes on"
        );

        for _ in 0..20 {
            session.next_boundary();
            loaded.next_boundary();
        }
        assert_eq!(loaded.world().time_fs(), session.world().time_fs());
        assert_eq!(loaded.world().positions(), session.world().positions());
    }

    #[test]
    fn bonds_that_form_are_events() {
        // Springs pull the two molecules together until hydrogens of different ones bond.
        let mut scenario = two_hydrogens();
        scenario["parameters"]["gap"]["value"] = json!(2.0);
        scenario["model"]["dynamics"]["thermostat"] = Value::Null;
        scenario["setup"].as_array_mut().unwrap().pop();
        scenario["events"] = json!([time_is_up(200)]);
        let mut session = start(&scenario);
        run_until_it_stops(&mut session);

        let events = session.run().events();
        let formed = events
            .iter()
            .any(|event| matches!(event.kind, EventKind::BondFormed { .. }));
        let composition_changed = events
            .iter()
            .any(|event| matches!(event.kind, EventKind::Composition { .. }));
        assert!(formed && composition_changed, "{events:?}");
    }

    #[test]
    fn a_saved_world_remembers_its_bonds_and_sees_the_same_events() {
        // Springs pull the molecules together, and bonds between them form and break.
        let mut scenario = two_hydrogens();
        scenario["parameters"]["gap"]["value"] = json!(2.0);
        scenario["model"]["dynamics"]["thermostat"] = Value::Null;
        scenario["setup"].as_array_mut().unwrap().pop();
        scenario["events"] = json!([]);
        let mut session = start(&scenario);

        // Stop at a boundary where some pair is stretched past where a bond would form
        // afresh: there the remembered bonds and a fresh judgement differ.
        let judged_afresh = |session: &Session| {
            let world = session.world();
            BondGraph::judge(world.atoms(), world.positions(), None)
        };
        let mut steps = 0;
        while session.world().bonds == judged_afresh(&session) || steps == 0 {
            session.next_boundary();
            steps += 1;
            assert!(steps < 2000, "the bonds never came to depend on their past");
        }

        let saved = session.save_world();
        let written = serde_json::to_string(&saved).unwrap();
        let mut loaded = start(&serde_json::from_str(&written).unwrap());
        assert_eq!(loaded.world().bonds, session.world().bonds);
        assert_ne!(loaded.world().bonds, judged_afresh(&loaded));

        // From here on both see the same bonds form and break.
        let events_so_far = session.run().events().len();
        loaded.next_boundary();
        for _ in 0..400 {
            session.next_boundary();
            loaded.next_boundary();
        }
        let later_events = &session.run().events()[events_so_far..];
        assert!(!later_events.is_empty(), "something happens after the save");
        assert_eq!(loaded.run().events(), later_events);
    }

    /// Springs that fail on some of their calculations, counted from the first.
    struct FailingSprings {
        springs: Springs,
        fails: fn(usize) -> bool,
    }

    impl Calculator for FailingSprings {
        fn compute(&mut self, request: &Request) -> std::result::Result<Computed, Failure> {
            if (self.fails)(self.springs.calls) {
                self.springs.calls += 1;
                return Err(Failure {
                    message: "did not converge".into(),
                    converged: false,
                });
            }
            self.springs.compute(request)
        }
    }

    fn start_on_failing_springs(fails: fn(usize) -> bool) -> Session {
        let engine = engine_on(move || {
            Box::new(FailingSprings {
                springs: Springs::new(),
                fails,
            })
        });
        let scenario = Scenario::from_json(&two_hydrogens(), &ParameterValues::new()).unwrap();
        engine.start(scenario).unwrap()
    }

    #[test]
    fn a_calculator_that_fails_for_good_ends_the_loop() {
        // Every calculation after the third fails.
        let mut session = start_on_failing_springs(|call| call >= 3);
        let boundaries = run_until_it_stops(&mut session);

        assert!(
            boundaries.len() < 10,
            "the loop ends: {} boundaries",
            boundaries.len()
        );
        let last = boundaries.last().unwrap();
        assert!(matches!(last.run, RunState::Stalled { .. }));
        assert!(matches!(
            last.events[0].kind,
            EventKind::EngineFailed {
                converged: false,
                ..
            }
        ));
        assert_eq!(session.run().events().len(), 1, "one failure, one event");
        assert_eq!(
            session.moment(),
            last.at,
            "the world stayed at its last boundary"
        );

        // Trying again is asked for, and fails the same way, once.
        assert!(session.retry_after_stall());
        let again = session.next_boundary().unwrap();
        assert!(matches!(again.run, RunState::Stalled { .. }));
        assert!(session.next_boundary().is_none());
    }

    #[test]
    fn after_a_stall_the_same_step_can_be_tried_again() {
        // Only the fourth calculation fails.
        let mut session = start_on_failing_springs(|call| call == 3);
        let boundaries = run_until_it_stops(&mut session);
        let stalled_at = boundaries.last().unwrap().at;
        assert!(matches!(session.state(), RunState::Stalled { .. }));

        assert!(session.retry_after_stall());
        let next = session.next_boundary().unwrap();
        assert_eq!(next.run, RunState::Ready);
        assert_eq!(next.at.step, stalled_at.step + 1, "the same step, made now");
    }

    #[test]
    fn electrons_that_went_astray_are_an_event_of_the_run_and_the_run_goes_on() {
        // The run's calculator goes over to another solution on its ninth calculation, which
        // is well into the steps: the first ones are for the world as the scenario built it.
        let engine = engine_on(|| {
            let mut springs = Springs::new();
            springs.goes_astray_at_call = Some(8);
            // Far off: the springs of this world do a great deal of work in a step, and a
            // change of the energy is judged against the work.
            springs.astray_by = -40.0;
            Box::new(springs)
        });
        let scenario = Scenario::from_json(&two_hydrogens(), &ParameterValues::new()).unwrap();
        let mut session = engine.start(scenario).unwrap();

        let mut restarted_at = Vec::new();
        for _ in 0..20 {
            let boundary = session.next_boundary().unwrap();
            assert_eq!(boundary.run, RunState::Ready, "the run goes on");
            for event in &boundary.events {
                if let EventKind::ElectronsRestarted { jump, agrees_now } = &event.kind {
                    assert_eq!(event.at, boundary.at);
                    assert_eq!(jump.unit, crate::quantity::EnergyUnit::KcalPerMol);
                    // In hartree again: forty, give or take the work of the step.
                    let in_hartree = jump.amount / 627.509_474;
                    assert!((in_hartree + 40.0).abs() < 2.0, "{in_hartree}");
                    assert!(agrees_now);
                    restarted_at.push(boundary.at.step);
                }
            }
        }
        assert_eq!(restarted_at.len(), 1, "noticed once: {restarted_at:?}");
        // It is in the events of the run, written as an event is.
        let written = serde_json::to_value(session.run().events()).unwrap();
        let events = written.as_array().unwrap();
        let restarted = events
            .iter()
            .find(|event| event["type"] == json!("electrons-restarted"))
            .expect("the event is kept");
        assert_eq!(restarted["jump"]["unit"], json!("kcal_mol"));
        assert_eq!(restarted["agrees_now"], json!(true));
        assert_eq!(restarted["at"]["step"], json!(restarted_at[0]));
    }

    /// Springs that write down, for every calculation, whether it was asked for from scratch.
    struct NotedSprings {
        springs: Springs,
        asked_from_scratch: Arc<std::sync::Mutex<Vec<bool>>>,
    }

    impl Calculator for NotedSprings {
        fn compute(&mut self, request: &Request) -> std::result::Result<Computed, Failure> {
            let mut noted = self.asked_from_scratch.lock().unwrap();
            noted.push(request.fresh);
            self.springs.compute(request)
        }
    }

    #[test]
    fn the_first_calculation_after_an_action_that_moves_atoms_is_from_scratch() {
        // Both calculators of the session write into one list. Nothing here asks a question
        // that needs a calculation, so the list is that of the run.
        let noted = Arc::new(std::sync::Mutex::new(Vec::new()));
        let for_the_calculators = Arc::clone(&noted);
        let engine = engine_on(move || {
            Box::new(NotedSprings {
                springs: Springs::new(),
                asked_from_scratch: Arc::clone(&for_the_calculators),
            })
        });
        let scenario = Scenario::from_json(&two_hydrogens(), &ParameterValues::new()).unwrap();
        let mut session = engine.start(scenario).unwrap();
        let noted_so_far = || noted.lock().unwrap().clone();

        for _ in 0..3 {
            session.next_boundary().unwrap();
        }
        assert_eq!(
            noted_so_far(),
            [false, false, false, false],
            "the world at the start, then three steps, each from the one before"
        );

        // A molecule is moved by hand: what the calculator remembers is of another world.
        let moved = action(json!({
            "action": "place", "what": ["H3", "H4"], "at": angstrom([0, 4, 0])
        }));
        session.intervene(&moved, None, "ai", false).unwrap();
        session.next_boundary().unwrap();
        session.next_boundary().unwrap();
        assert_eq!(
            noted_so_far()[4..],
            [true, false, false],
            "the moved world from scratch, then two steps, each from the one before"
        );

        // New velocities change how the atoms move, not where the electrons are.
        let warmed = action(json!({
            "action": "thermalize", "temperature": kelvin(300), "seed": 7
        }));
        session.intervene(&warmed, None, "ai", false).unwrap();
        session.next_boundary().unwrap();
        assert_eq!(noted_so_far()[7..], [false], "one step, from the one before");
    }

    /// The scenario of two hydrogen molecules with a third that is added and taken out again
    /// before the velocities are given.
    fn two_hydrogens_and_one_that_left() -> Value {
        let mut scenario = two_hydrogens();
        let setup = scenario["setup"].as_array_mut().unwrap();
        let thermalize = setup.pop().unwrap();
        setup.push(json!({
            "action": "add", "molecule": "h2",
            "center": angstrom([0, 8, 0])
        }));
        setup.push(json!({
            "action": "remove", "what": ["H5", "H6"], "charge": 0
        }));
        setup.push(thermalize);
        scenario
    }

    #[test]
    fn a_world_with_atoms_that_left_runs_as_the_world_without_them() {
        let mut plain = start(&two_hydrogens());
        let mut with_gone = start(&two_hydrogens_and_one_that_left());
        assert_eq!(with_gone.world().atom_count(), 6);
        assert_eq!(with_gone.world().ids(), ["H1", "H2", "H3", "H4"]);

        run_until_it_stops(&mut plain);
        run_until_it_stops(&mut with_gone);
        assert_eq!(
            &with_gone.world().positions()[..4],
            plain.world().positions(),
            "to the bit"
        );
        assert_eq!(
            &with_gone.world().velocities()[..4],
            plain.world().velocities()
        );
        assert_eq!(with_gone.run().events(), plain.run().events());

        let composition = with_gone
            .observe(&query(json!({ "query": "composition" })))
            .unwrap();
        assert_eq!(
            composition.written(),
            json!("2 H2"),
            "what left is not counted"
        );
    }

    #[test]
    fn atoms_that_left_are_saved_with_the_world() {
        let mut scenario = two_hydrogens_and_one_that_left();
        scenario["events"] = json!([]);
        let mut session = start(&scenario);
        for _ in 0..5 {
            session.next_boundary();
        }
        let saved = session.save_world();
        let gone: Vec<&str> = saved
            .world
            .as_ref()
            .unwrap()
            .atoms
            .iter()
            .filter(|atom| atom.gone)
            .map(|atom| atom.id.as_str())
            .collect();
        assert_eq!(gone, ["H5", "H6"]);

        let written = serde_json::to_string(&saved).unwrap();
        let mut loaded = start(&serde_json::from_str(&written).unwrap());
        assert_eq!(loaded.world().positions(), session.world().positions());
        assert_eq!(loaded.world().ids(), ["H1", "H2", "H3", "H4"]);

        // The loaded world still knows which names were taken: new atoms get the next ones.
        let again = action(json!({
            "action": "add", "center": angstrom([0, 9, 0]),
            "molecule": { "charge": 0, "elements": ["H", "H"],
            "positions": angstrom([[0.0, 0.0, 0.0], [0.74, 0.0, 0.0]]) }
        }));
        let added = loaded.intervene(&again, None, "ai", false).unwrap();
        let report = serde_json::to_value(&added.report).unwrap();
        assert_eq!(
            report["atoms"],
            json!(["H7", "H8"]),
            "H5 and H6 are not given again"
        );
        let asked = loaded
            .observe(&query(
                json!({ "query": "distance", "from": "H1", "to": "H6" }),
            ))
            .unwrap_err();
        assert_eq!(asked.message, "atom H6 has left the world");
    }

    #[test]
    fn a_session_and_an_engine_can_be_handed_to_another_thread() {
        fn can_be_sent<T: Send>() {}
        can_be_sent::<Session>();
        can_be_sent::<Engine>();
    }

    #[test]
    fn what_was_computed_is_let_go_of_when_an_action_changes_the_energy() {
        let mut session = start(&two_hydrogens());
        assert!(session.potential_energy().is_some());

        // Velocities change how the atoms move, not what acts on them.
        let faster =
            action(json!({ "action": "thermalize", "temperature": kelvin(500), "seed": 2 }));
        session.intervene(&faster, None, "ai", false).unwrap();
        assert!(session.potential_energy().is_some());

        let moved = action(json!({
            "action": "place", "what": ["H3", "H4"], "at": { "from": ["H1", "H2"], "distance": angstrom(4) }
        }));
        session.intervene(&moved, None, "ai", false).unwrap();
        assert!(
            session.potential_energy().is_none(),
            "it was for the world as it was"
        );
        assert!(session.frame().potential_energy.is_none());

        // The next step computes it for the world as it is now.
        session.next_boundary().unwrap();
        assert!(session.potential_energy().is_some());
    }

    #[test]
    fn a_frame_lists_every_atom_and_says_which_are_present() {
        let session = start(&two_hydrogens_and_one_that_left());
        let frame = session.frame();
        assert_eq!(frame.ids, ["H1", "H2", "H3", "H4", "H5", "H6"]);
        assert_eq!(frame.present, [true, true, true, true, false, false]);
        assert_eq!(frame.positions.amount.len(), 6);
    }

    #[test]
    fn positions_in_a_frame_are_in_bohr() {
        let session = start(&two_hydrogens());
        let frame = session.frame();
        assert_eq!(frame.numbers, [1, 1, 1, 1]);
        assert_eq!(frame.positions.unit, crate::quantity::LengthUnit::Bohr);
        let positions = &frame.positions.amount;
        let h_h = crate::vector::distance(positions[0], positions[1]);
        assert!((h_h - angstrom_to_bohr(0.74)).abs() < 1e-12);
    }
}
