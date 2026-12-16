//! A session: one world being simulated and the run around it.
//!
//! This is what a user of the engine holds. A session is started from a scenario; then its
//! world is stepped, asked about and acted on, always at a boundary between two steps:
//!
//! ```text
//! let engine = Engine::new(|| Box::new(AxtbCalculator::new()));
//! let mut session = engine.start(Scenario::from_json(&written, &ParameterValues::new())?)?;
//! while let Some(boundary) = session.next_boundary() {
//!     // draw, ask, act ...
//! }
//! // The run is over; session.state() says why.
//! ```
//!
//! Everything here takes and gives types. Whatever a session refuses comes back as an
//! [`Error`]. For a host that speaks JSON there is a thin layer on top, [`crate::json`].
//!
//! The pace is not here. How quickly boundaries are taken, pauses, and the queue of what
//! people and agents want to do are the business of the loop outside.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Serialize;

use crate::action::{perform, Action, Outcome, Report, ResolvedAction};
use crate::bonds::{bond_changes, composition, BondGraph};
use crate::calculator::{Calculator, Calculators, Failure, Shell};
use crate::error::{Consequence, Error, Result};
use crate::integrate::{evaluate, request_for, step, Calculation, RequestOptions};
use crate::molecules::NamedMolecules;
use crate::program::{after_a_look, time_has_come, Due, Program, ProgramStep, StepState, Trigger};
use crate::quantity::{Duration, Energy, Length};
use crate::query::{ask, Answer, Found, Query, RunDescription};
use crate::run::{
    Beginning, Boundary, Done, Event, EventKind, JournalEntry, Run, RunState, Triggered,
};
use crate::scenario::{
    Record, Scenario, WrittenAction, WrittenBeginning, WrittenEnd, WrittenMeta, WrittenProgram,
    WrittenScenario, WrittenStep, FORMAT,
};
use crate::vector::Vec3;
use crate::world::{Moment, World};

/// How far the energy of the initial world may be from what the scenario recorded, in
/// hartree, before a warning is given.
const ENERGY_CHECK_TOLERANCE: f64 = 1e-6;

/// Starts sessions: it knows how to make calculators, and what this build is called.
pub struct Engine {
    make_calculator: Box<dyn Fn() -> Box<dyn Calculator> + Send + Sync>,
    build_name: Option<String>,
}

impl Engine {
    pub fn new(
        make_calculator: impl Fn() -> Box<dyn Calculator> + Send + Sync + 'static,
    ) -> Engine {
        Engine {
            make_calculator: Box::new(make_calculator),
            build_name: None,
        }
    }

    /// Names the build, so that saved worlds and journals record what made them and a
    /// scenario made by another build gives a warning.
    pub fn with_build_name(mut self, name: impl Into<String>) -> Engine {
        self.build_name = Some(name.into());
        self
    }

    /// Starts a session from a scenario.
    ///
    /// The world is built: a ready world is taken as it is, otherwise the actions of the
    /// setup build it from nothing. Then the forces at the start are computed.
    pub fn start(&self, scenario: Scenario) -> Result<Session> {
        let mut calculators = Calculators::from_factory(&self.make_calculator);
        let model = scenario.model;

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

        let beginning = Beginning {
            model,
            world: world_at_start,
            setup,
            parameters: scenario.parameters,
        };
        scenario.program.check_names(&world)?;
        let run = Run::new(beginning, scenario.program.steps.len(), world.moment());
        let at_start = Boundary {
            at: world.moment(),
            events: Vec::new(),
            triggered: Vec::new(),
            applied: Vec::new(),
            errors: Vec::new(),
            run: RunState::Running,
        };
        let mut session = Session {
            world,
            at_start,
            calculation: Some(calculation),
            program: Arc::new(scenario.program),
            run,
            warnings,
            calculators,
            molecules: scenario.molecules,
            build_name: self.build_name.clone(),
        };
        // The program sees the world before the first step: what it does at time zero is
        // done here, so that every boundary taken afterwards is one step further.
        session.at_start = session.run_program_at_boundary(Vec::new());
        // A program that is wrong from its first moment is a scenario that cannot be run:
        // whoever starts it is told so, and does not get a session that is dead already.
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
    /// What the program did at the start, before any step.
    at_start: Boundary,
    /// What was computed for the world as it stands: the forces a step starts from and the
    /// energy. `None`: the world was changed since, and it is computed again when next
    /// needed. Every change of the world goes through [`Session::apply`], which lets go of
    /// it when the change is one that changes the energy.
    calculation: Option<Calculation>,
    /// The program of the scenario. It does not change while it runs; how far it has got is
    /// in the run.
    program: Arc<Program>,
    run: Run,
    warnings: Vec<String>,
    calculators: Calculators,
    molecules: NamedMolecules,
    build_name: Option<String>,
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

/// An action that was applied: what it came to, and what was written down about it.
struct Applied {
    outcome: Outcome,
    entries: Vec<JournalEntry>,
    events: Vec<Event>,
}

/// The formulas of the pieces the world is in, by the bonds given.
fn composition_of(world: &World, bonds: &BondGraph) -> String {
    composition(&world.atoms, &bonds.pieces(&world.atoms))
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

/// What a viewer needs to draw the world.
///
/// Every atom the world has had is listed, so that an atom keeps its place in the lists from
/// frame to frame. `present` says which of them are in the world now.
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
    /// The orbitals at these positions, in a frame that was asked for with them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orbitals: Option<FrameOrbitals>,
}

/// The orbitals of a frame, with the functions they are built of.
///
/// The functions go atom by atom and shell by shell. A shell has one function for s, three
/// for p (x, y, z) and five for d (xy, yz, z², xz, x²−y²).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FrameOrbitals {
    /// The energy of each orbital, the lowest first.
    pub energies: Energy<Vec<f64>>,
    /// The electrons in each orbital, both spins together: 0 to 2.
    pub occupations: Vec<f64>,
    /// Those of them with spin up: 0 to 1.
    pub occupations_up: Vec<f64>,
    /// `coefficients[orbital][function]`: how much of each function an orbital has.
    pub coefficients: Vec<Vec<f64>>,
    /// The shells of functions. `atom` is the number of the atom in the lists of the frame.
    pub shells: Vec<Shell>,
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

    /// Whether the program names an end. A run without one goes on for as long as boundaries
    /// are taken: it is for the loop outside to stop.
    pub fn has_an_end(&self) -> bool {
        self.program.end.is_some() && !self.run.past_the_end
    }

    /// The boundary at the start of the run, before any step: what the program did at time
    /// zero. Every boundary [`Session::next_boundary`] gives is one step after the last.
    pub fn boundary_at_start(&self) -> &Boundary {
        &self.at_start
    }

    /// Lets a run that has ended go on: the end its program names no longer counts, and the
    /// run goes on for as long as boundaries are taken. The steps of the program that have
    /// not happened yet may still happen. Returns whether the run had ended.
    pub fn go_on_past_the_end(&mut self) -> bool {
        let had_ended = matches!(self.run.state, RunState::Ended);
        if had_ended {
            self.run.past_the_end = true;
            self.run.state = RunState::Running;
        }
        had_ended
    }

    /// The molecules of the scenario, which a live `add` may name.
    pub fn molecules(&self) -> &NamedMolecules {
        &self.molecules
    }

    /// The boundary the world stands at.
    pub fn moment(&self) -> Moment {
        self.world.moment()
    }

    /// Takes the next boundary of the run: one step of physics, then the program.
    ///
    /// Every call that gives a boundary has taken one step: the boundary at the start, where
    /// the program first sees the world, is [`Session::boundary_at_start`]. `None`: the run
    /// does not go on; [`Session::state`] says why. A run
    /// that stalled on the calculator stays stalled until [`Session::retry_after_stall`].
    pub fn next_boundary(&mut self) -> Option<Boundary> {
        if !self.run.state.is_running() {
            return None;
        }
        match self.advance() {
            Ok(events) => Some(self.run_program_at_boundary(events)),
            Err(stall) => {
                self.run.events.push(stall.event.clone());
                self.run.state = RunState::Stalled {
                    failure: stall.failure,
                };
                Some(Boundary {
                    at: self.world.moment(),
                    events: vec![stall.event],
                    triggered: Vec::new(),
                    applied: Vec::new(),
                    errors: Vec::new(),
                    run: self.run.state.clone(),
                })
            }
        }
    }

    /// Lets a run that stalled on the calculator go on: the next boundary tries the same
    /// step again, with whatever has been changed meanwhile. Returns whether the run was
    /// stalled.
    pub fn retry_after_stall(&mut self) -> bool {
        let was_stalled = matches!(self.run.state, RunState::Stalled { .. });
        if was_stalled {
            self.run.state = RunState::Running;
        }
        was_stalled
    }

    /// Answers a query about the world at this boundary.
    pub fn observe(&mut self, query: &Query) -> Result<Answer> {
        // What is about the session, the session answers; the rest is about the world.
        match query {
            Query::Run => return Ok(self.describe_run()),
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

    /// Applies an action at this boundary. What it resolved to goes into the journal under
    /// `by`. An action that fails changes nothing.
    pub fn intervene(
        &mut self,
        action: &Action,
        by: &str,
        want_report: bool,
    ) -> Result<Intervention> {
        self.refuse_names_of_the_program(action)?;
        let applied = self.apply(action, by, want_report)?;
        Ok(Intervention {
            at: self.world.moment(),
            resolved: applied.outcome.resolved,
            events: applied.events,
            report: applied.outcome.report,
        })
    }

    /// Refuses a live action that takes a name the program of the run gives: a mark it
    /// makes, a fragment it adds. The one who is refused can choose another name; the
    /// program, finding its name taken, could only fail.
    fn refuse_names_of_the_program(&self, action: &Action) -> Result<()> {
        match action {
            Action::Mark(mark) if self.program.makes_mark(&mark.name) => {
                Err(Error::action(format!(
                    "mark: the program of this run makes the mark \"{}\": choose another name",
                    mark.name
                )))
            }
            Action::Add(add) => match &add.fragment_name {
                Some(name) if self.program.names_fragment(name) => Err(Error::action(format!(
                    "add: the program of this run adds a fragment called \"{name}\": choose \
                     another name"
                ))),
                _ => Ok(()),
            },
            _ => Ok(()),
        }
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
            orbitals: None,
        }
    }

    /// A frame with the orbitals at its positions, for drawing them.
    ///
    /// The orbitals are computed for the frame, by a calculator of their own: a run never
    /// asks for them, so a run is the same whether or not anybody looked at its orbitals.
    /// A world without atoms has none.
    pub fn frame_with_orbitals(&mut self) -> Result<Frame> {
        let mut frame = self.frame();
        let present = self.world.present_indices();
        if present.is_empty() {
            return Ok(frame);
        }

        let request = request_for(
            &self.world,
            RequestOptions {
                atoms: None,
                charge: self.world.charge,
                unpaired: Some(self.world.unpaired),
                fresh: false,
                orbitals: true,
            },
        );
        let computed = self
            .calculators
            .view
            .compute(&request)
            .map_err(|failure| Error::calculator(failure.message))?;
        let orbitals = computed
            .orbitals
            .ok_or_else(|| Error::calculator("the calculator gave no orbitals"))?;

        // The calculator saw only the atoms that are in the world; the frame lists every
        // atom the world has had.
        let shells = orbitals
            .shells
            .into_iter()
            .map(|shell| Shell {
                atom: present[shell.atom],
                ..shell
            })
            .collect();
        frame.orbitals = Some(FrameOrbitals {
            energies: Energy::hartree(orbitals.energies),
            occupations: orbitals.occupations,
            occupations_up: orbitals.occupations_up,
            coefficients: orbitals.coefficients,
            shells,
        });
        Ok(frame)
    }

    /// The energy of the world as it stands, in hartree: the calculator's plus the wall's.
    /// `None`: the world was changed since it was computed.
    pub fn potential_energy(&self) -> Option<f64> {
        let calculation = self.calculation.as_ref()?;
        Some(calculation.potential_energy)
    }

    /// The answer to the query `run`.
    fn describe_run(&self) -> Answer {
        Answer::plain(Found::Run(RunDescription {
            state: self.run.state.clone(),
            started: self.run.started_at,
            marks: self.run.marks.clone(),
            has_an_end: self.has_an_end(),
        }))
    }

    /// The world as a scenario with an empty program: hand it on, or start from it again.
    pub fn save_world(&self) -> WrittenScenario {
        let world = &self.world;
        WrittenScenario {
            format: FORMAT,
            parameters: BTreeMap::new(),
            model: world.model.clone(),
            molecules: self.molecules.clone(),
            world: Some(world.to_section()),
            setup: None,
            program: WrittenProgram::default(),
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
    /// anything again.
    pub fn journal(&self) -> WrittenScenario {
        let run = &self.run;
        let steps = run
            .entries_after_setup()
            .iter()
            .map(|entry| WrittenStep {
                // Times in a program are counted from the start of the run.
                at: Duration::femtoseconds(entry.at.time_fs - run.started_at.time_fs),
                action: match &entry.done {
                    Done::Action(resolved) => WrittenAction::Resolved(resolved.clone()),
                    Done::Mark(name) => WrittenAction::mark(name),
                },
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
            program: WrittenProgram {
                end: Some(WrittenEnd {
                    at: Duration::femtoseconds(self.world.time_fs - run.started_at.time_fs),
                }),
                steps,
            },
            meta: WrittenMeta {
                about: Some("a journal: the actions applied, resolved, at their times"),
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
        // last step, unless an action has changed the world since.
        let calculation = match &mut self.calculation {
            Some(calculation) => calculation,
            none => match evaluate(world, calculator, false) {
                Ok(computed) => none.insert(computed),
                Err(failure) => return Err(stall(world, failure)),
            },
        };
        let bonds_before = world.bonds().clone();
        let composition_before = composition_of(world, &bonds_before);
        if let Err(failure) = step(world, calculation, calculator) {
            return Err(stall(world, failure));
        }
        let bonds_now = BondGraph::judge(&world.atoms, &world.positions, Some(&bonds_before));
        world.bonds = bonds_now;
        Ok(events_of_change(world, &bonds_before, &composition_before))
    }

    /// Applies an action of the program, or a live one. What it resolved to is written into
    /// the journal, and the bonds it made or broke into the events.
    fn apply(&mut self, action: &Action, by: &str, want_report: bool) -> Result<Applied> {
        let at = self.world.moment();
        let entry = |done: Done| JournalEntry {
            at,
            by: by.to_string(),
            done,
        };

        if let Action::Mark(mark) = action {
            // A mark names one moment. Made again it would name nothing new, and whoever
            // made it would not know.
            if let Some(made) = self.run.marks.get(&mark.name) {
                let made_already = Error::action(format!(
                    "mark: \"{}\" was made at {} fs: a mark is made once",
                    mark.name, made.time_fs
                ));
                // Nothing is wrong with the request: the moment is named already.
                return Err(made_already.not_now());
            }
            self.run.marks.insert(mark.name.clone(), at);
            let entries = vec![entry(Done::Mark(mark.name.clone()))];
            self.run.journal.extend(entries.iter().cloned());
            return Ok(Applied {
                outcome: Outcome {
                    resolved: Vec::new(),
                    report: None,
                },
                entries,
                events: Vec::new(),
            });
        }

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

        let entries: Vec<JournalEntry> = outcome
            .resolved
            .iter()
            .map(|resolved| entry(Done::Action(resolved.clone())))
            .collect();
        self.run.journal.extend(entries.iter().cloned());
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
        Ok(Applied {
            outcome,
            entries,
            events,
        })
    }

    /// Lets the program act at the boundary the world stands at.
    fn run_program_at_boundary(&mut self, events: Vec<Event>) -> Boundary {
        self.run.events.extend(events.iter().cloned());
        let mut boundary = Boundary {
            at: self.world.moment(),
            events,
            triggered: Vec::new(),
            applied: Vec::new(),
            errors: Vec::new(),
            run: RunState::Running,
        };

        let program = Arc::clone(&self.program);
        for (number, program_step) in program.steps.iter().enumerate() {
            if self.run.progress[number].state == StepState::Over {
                continue;
            }
            if let Err(error) = self.run_program_step(number, program_step, &mut boundary) {
                // An action of the program could not be carried out, or a condition could
                // not be asked of this world: the run cannot go on. The error says where.
                let message = format!("program.steps[{number}].{}", error.message);
                boundary.errors.push(message.clone());
                self.run.state = RunState::Failed { failure: message };
                break;
            }
        }

        let end_counts = !self.run.past_the_end;
        let end_has_come = end_counts
            && program.end.as_ref().is_some_and(|end| {
                end.is_reached(
                    &self.run.marks,
                    self.run.started_at.time_fs,
                    self.world.time_fs,
                )
            });
        if end_has_come && self.run.state.is_running() {
            self.run.state = RunState::Ended;
        }
        boundary.run = self.run.state.clone();
        boundary
    }

    /// Does one step of the program if its time or its condition has come.
    fn run_program_step(
        &mut self,
        number: usize,
        program_step: &ProgramStep,
        boundary: &mut Boundary,
    ) -> Result<()> {
        let now_fs = self.world.time_fs;
        let since_start_fs = now_fs - self.run.started_at.time_fs;
        let actions = &program_step.actions;
        let author = program_step.by.as_deref().unwrap_or("scenario");
        match &program_step.trigger {
            Trigger::AtTime { at_fs } => {
                if time_has_come(since_start_fs, *at_fs) {
                    self.run.progress[number].state = StepState::Over;
                    self.apply_all(number, actions, "do", author, boundary)?;
                }
            }
            Trigger::AfterMark { mark, plus_fs } => {
                let time_of_mark = self.run.marks.get(mark).map(|made| made.time_fs);
                if time_of_mark.is_some_and(|made_fs| time_has_come(now_fs - made_fs, *plus_fs)) {
                    self.run.progress[number].state = StepState::Over;
                    self.apply_all(number, actions, "do", author, boundary)?;
                }
            }
            Trigger::When {
                condition,
                once,
                deadline,
            } => {
                let progress = &mut self.run.progress[number];
                let mut troubles = Vec::new();
                let seen = condition
                    .look(
                        &self.world,
                        self.calculation.as_ref(),
                        &mut self.calculators,
                        &mut progress.since,
                        "",
                        &mut troubles,
                    )
                    .map_err(|error| error.in_context("when"))?;
                // A trouble that lasts is reported when it begins, not at every boundary.
                if troubles != progress.troubles {
                    let place = format!("program.steps[{number}].when");
                    for trouble in &troubles {
                        boundary.errors.push(format!("{place}: {trouble}"));
                    }
                    progress.troubles = troubles;
                }

                // The earliest moment any part of the condition began to hold.
                let began_at =
                    progress
                        .since
                        .values()
                        .copied()
                        .fold(boundary.at, |earliest, moment| {
                            if moment.time_fs < earliest.time_fs {
                                moment
                            } else {
                                earliest
                            }
                        });
                let deadline_has_passed = deadline
                    .as_ref()
                    .is_some_and(|deadline| time_has_come(since_start_fs, deadline.within_fs));
                let repeats = !*once;
                let (state, due) = after_a_look(progress.state, seen, repeats, deadline_has_passed);
                progress.state = state;

                match (due, deadline) {
                    (Due::Nothing, _) => {}
                    (Due::TheStep, _) => {
                        boundary.triggered.push(Triggered {
                            condition: number,
                            began_at: Some(began_at),
                            deadline_passed: false,
                        });
                        self.apply_all(number, actions, "do", author, boundary)?;
                    }
                    (Due::TheElse, Some(deadline)) => {
                        boundary.triggered.push(Triggered {
                            condition: number,
                            began_at: None,
                            deadline_passed: true,
                        });
                        self.apply_all(number, &deadline.otherwise, "else", author, boundary)?;
                    }
                    (Due::TheElse, None) => unreachable!("no deadline has passed without one"),
                }
            }
        }
        Ok(())
    }

    /// Applies the actions of a step of the program: those of its `do` or of its `else`,
    /// which `list` names. An action that cannot be done is refused with its place.
    ///
    /// A program cannot be told "no" and try something else, as a person or an agent can.
    /// So an action that cannot be done as the world is now (the mark is made already, the
    /// atom has left) is left out and reported, and the run goes on. An action that is a
    /// mistake, or one the calculator failed on, stops the run.
    fn apply_all(
        &mut self,
        step: usize,
        actions: &[Action],
        list: &str,
        by: &str,
        boundary: &mut Boundary,
    ) -> Result<()> {
        for (number, action) in actions.iter().enumerate() {
            let place = if actions.len() == 1 {
                list.to_string()
            } else {
                format!("{list}[{number}]")
            };
            match self.apply(action, by, false) {
                Ok(applied) => {
                    boundary.applied.extend(applied.entries);
                    boundary.events.extend(applied.events);
                }
                // A resolved action is exact: if it does not fit, the world is not the one it
                // was resolved for, and a journal that went on would be another run.
                Err(error)
                    if error.consequence == Consequence::NotNow
                        && !matches!(action, Action::Resolved(_)) =>
                {
                    let left_out =
                        format!("program.steps[{step}].{place}: left out: {}", error.message);
                    boundary.errors.push(left_out);
                }
                Err(error) => return Err(error.in_context(&place)),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calculator::{Computed, Request};
    use crate::integrate::tests::Springs;
    use crate::parameters::ParameterValues;
    use crate::quantity::written::{angstrom, fs, kcal_mol, kelvin};
    use crate::scenario::tests::two_hydrogens;
    use crate::units::angstrom_to_bohr;
    use serde_json::{json, Value};

    fn engine() -> Engine {
        Engine::new(|| Box::new(Springs::new())).with_build_name("springs")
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

    fn run_to_the_end(session: &mut Session) -> Vec<Boundary> {
        let mut boundaries = Vec::new();
        while let Some(boundary) = session.next_boundary() {
            boundaries.push(boundary);
        }
        boundaries
    }

    fn query(written: Value) -> Query {
        Query::from_json(&written).unwrap()
    }

    fn action(written: Value) -> Action {
        Action::from_json(&written).unwrap()
    }

    fn gap(session: &mut Session) -> f64 {
        let answer = session
            .observe(&query(json!(["distance", "left", "right"])))
            .unwrap();
        answer.written()["amount"].as_f64().unwrap()
    }

    fn push_left_at_right() -> Action {
        action(json!({ "op": "push", "what": "left", "toward": "right", "energy": kcal_mol(3) }))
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

    #[test]
    fn a_setup_that_cannot_be_carried_out_is_refused_with_the_place() {
        let mut scenario = two_hydrogens();
        scenario["setup"][1]["as"] = json!("left");
        let error = start_with(&scenario, &[]).err().unwrap();
        assert_eq!(
            error.message,
            "setup[1]: add: two fragments are called left, or differ only by case"
        );
    }

    #[test]
    fn the_run_ends_at_its_time_and_every_boundary_is_a_step() {
        let mut session = start(&two_hydrogens());
        assert_eq!(session.boundary_at_start().at.step, 0);
        let boundaries = run_to_the_end(&mut session);
        assert_eq!(
            boundaries[0].at.step, 1,
            "the first boundary taken is one step on"
        );
        assert_eq!(boundaries.len(), 40, "40 steps of 0.5 fs");
        assert_eq!(boundaries.last().unwrap().run, RunState::Ended);
        assert_eq!(session.state(), &RunState::Ended);
        assert!((session.world().time_fs() - 20.0).abs() < 1e-9);
        assert!(session.next_boundary().is_none());

        // A run that has ended can be told to go on: its end no longer counts.
        assert!(session.go_on_past_the_end());
        assert!(!session.has_an_end());
        for _ in 0..4 {
            let boundary = session.next_boundary().unwrap();
            assert_eq!(boundary.run, RunState::Running);
        }
        assert!((session.world().time_fs() - 22.0).abs() < 1e-9);
        assert!(!session.go_on_past_the_end(), "it had not ended again");
    }

    #[test]
    fn two_runs_of_one_scenario_are_the_same_to_the_bit() {
        let mut first = start(&two_hydrogens());
        let mut second = start(&two_hydrogens());
        run_to_the_end(&mut first);
        run_to_the_end(&mut second);
        assert_eq!(first.world().positions(), second.world().positions());
        assert_eq!(first.world().velocities(), second.world().velocities());
        assert_eq!(first.run().events(), second.run().events());
    }

    #[test]
    fn the_program_acts_at_times_on_conditions_and_after_marks() {
        let mut scenario = two_hydrogens();
        scenario["program"] = json!({
            "end": { "any": [{ "after_mark": "late", "plus": fs(10) }, { "at": fs(500) }] },
            "steps": [
                {
                    "when": { "ask": ["distance", "left", "right"], "below": angstrom(0.01) },
                    "within": fs(20),
                    "do": { "op": "mark", "name": "impossible" },
                    "else": { "op": "mark", "name": "late" }
                },
                { "after_mark": "late", "plus": fs(5), "do": { "op": "set", "thermostat": null } },
                { "at": fs(2), "do": { "op": "set", "thermostat": { "temperature": kelvin(500) } } }
            ]
        });
        let mut session = start(&scenario);
        let boundaries = run_to_the_end(&mut session);

        let acted: Vec<String> = boundaries
            .iter()
            .filter(|boundary| !boundary.applied.is_empty())
            .map(|boundary| format!("{}", boundary.at.time_fs))
            .collect();
        assert_eq!(acted, ["2", "20", "25"]);
        assert!(
            (session.world().time_fs() - 30.0).abs() < 1e-9,
            "ten femtoseconds after the mark"
        );
        assert!(session.world().model().dynamics.thermostat.is_none());
        let marks = session.run().marks();
        assert!(marks.contains_key("late") && !marks.contains_key("impossible"));

        let deadline = boundaries
            .iter()
            .find(|boundary| !boundary.triggered.is_empty())
            .unwrap();
        assert!(deadline.triggered[0].deadline_passed);
    }

    #[test]
    fn a_deadline_that_was_met_does_not_do_its_else() {
        let mut scenario = two_hydrogens();
        // The two atoms are bonded from the start, so the condition comes true at once and
        // then goes on holding. The step repeats, so it is still there at 4 fs; but the
        // condition never "becomes true again", and at 4 fs it is not firing.
        scenario["program"] = json!({
            "end": { "at": fs(10) },
            "steps": [{
                "when": { "ask": ["bond", "H1", "H2"], "is": true },
                "repeat": true,
                "within": fs(4),
                "do": { "op": "set", "thermostat": { "temperature": kelvin(350) } },
                "else": { "op": "mark", "name": "never seen" }
            }]
        });
        let mut session = start(&scenario);
        let boundaries = run_to_the_end(&mut session);

        let thermostat = session.world().model().dynamics.thermostat.clone().unwrap();
        assert_eq!(thermostat.temperature_kelvin(), 350.0, "the step was done");
        let marks = session.run().marks();
        assert!(
            !marks.contains_key("never seen"),
            "the condition came in time"
        );
        let missed = boundaries
            .iter()
            .flat_map(|boundary| &boundary.triggered)
            .any(|triggered| triggered.deadline_passed);
        assert!(!missed);
    }

    #[test]
    fn an_action_of_the_program_that_cannot_be_done_fails_the_run() {
        let mut scenario = two_hydrogens();
        // Every name is one the world has, but nothing can be pushed at itself.
        scenario["program"] = json!({
            "end": { "at": fs(20) },
            "steps": [{
                "at": fs(2),
                "do": { "op": "push", "what": "left", "toward": "left", "energy": kcal_mol(3) }
            }]
        });
        let mut session = start(&scenario);
        let boundaries = run_to_the_end(&mut session);

        let last = boundaries.last().unwrap();
        assert_eq!(last.at.time_fs, 2.0);
        assert!(matches!(last.run, RunState::Failed { .. }));
        // The failure says which step of the program it was, and which action.
        let RunState::Failed { failure } = &last.run else {
            panic!("the run failed");
        };
        assert_eq!(failure, "program.steps[0].do: push: the two sets overlap");
        assert_eq!(&last.errors[0], failure);
        assert!(
            session.next_boundary().is_none(),
            "a failed run does not go on"
        );
        assert!(
            !session.retry_after_stall(),
            "and there is nothing to retry"
        );
    }

    #[test]
    fn a_program_that_is_wrong_from_the_start_does_not_start() {
        let mut scenario = two_hydrogens();
        // "lefft" is a slip of the pen: the world has "left".
        scenario["program"] = json!({
            "end": { "at": fs(20) },
            "steps": [
                { "at": fs(1), "do": { "op": "mark", "name": "started" } },
                {
                    "when": { "ask": ["distance", "lefft", "right"], "below": angstrom(1) },
                    "within": fs(4),
                    "do": { "op": "mark", "name": "close" },
                    "else": { "op": "mark", "name": "never close" }
                }
            ]
        });
        // Whoever starts it is told: there is no session that is dead already.
        let refused = start_with(&scenario, &[]).err().unwrap();
        assert!(
            refused
                .message
                .starts_with("program.steps[1].when: \"lefft\" is neither an atom nor a fragment"),
            "{}",
            refused.message
        );
        assert!(
            refused.message.contains("neither an atom nor a fragment"),
            "{}",
            refused.message
        );
    }

    #[test]
    fn the_names_a_program_gives_are_its_own() {
        let mut scenario = two_hydrogens();
        scenario["program"] = json!({
            "end": { "at": fs(4) },
            "steps": [
                { "at": fs(1), "do": { "op": "mark", "name": "pushed" } },
                { "at": fs(2), "do": {
                    "op": "add", "molecule": "h2", "as": "third", "center": angstrom([0, 9, 0])
                } }
            ]
        });
        let mut session = start(&scenario);

        // An agent who takes one of them is refused, and can choose another.
        let mark = action(json!({ "op": "mark", "name": "pushed" }));
        let refused = session.intervene(&mark, "ai", false).unwrap_err();
        assert_eq!(
            refused.message,
            "mark: the program of this run makes the mark \"pushed\": choose another name"
        );
        let add = json!({
            "op": "add", "molecule": "h2", "as": "Third", "center": angstrom([0, 12, 0])
        });
        let add = crate::json::read_action(&session, &add).unwrap();
        let refused = session.intervene(&add, "ai", false).unwrap_err();
        assert!(
            refused.message.contains("adds a fragment called \"Third\""),
            "{}",
            refused.message
        );

        // A name that is simply taken is refused as a mistake of the action, by its name.
        let taken = json!({
            "op": "add", "molecule": "h2", "as": "left", "center": angstrom([0, 12, 0])
        });
        let taken = crate::json::read_action(&session, &taken).unwrap();
        let refused = session.intervene(&taken, "ai", false).unwrap_err();
        assert!(refused
            .message
            .starts_with("add: two fragments are called left"));
        assert_eq!(refused.kind, crate::error::ErrorKind::Action);

        // So the program finds its names free, and the run goes to its end.
        run_to_the_end(&mut session);
        assert_eq!(session.state(), &RunState::Ended);
        assert_eq!(session.run().marks()["pushed"].time_fs, 1.0);
        assert_eq!(session.world().present_count(), 6);
    }

    #[test]
    fn a_program_that_makes_a_mark_twice_leaves_the_second_out_and_goes_on() {
        let mut scenario = two_hydrogens();
        scenario["program"] = json!({
            "end": { "at": fs(4) },
            "steps": [
                { "at": fs(1), "do": { "op": "mark", "name": "seen" } },
                { "at": fs(2), "do": [
                    { "op": "mark", "name": "seen" },
                    { "op": "set", "thermostat": { "temperature": kelvin(350) } }
                ] }
            ]
        });
        let mut session = start(&scenario);
        let boundaries = run_to_the_end(&mut session);

        assert_eq!(session.state(), &RunState::Ended);
        assert_eq!(
            session.run().marks()["seen"].time_fs,
            1.0,
            "the first one stands"
        );
        let thermostat = session.world().model().dynamics.thermostat.clone().unwrap();
        assert_eq!(
            thermostat.temperature_kelvin(),
            350.0,
            "the rest of the step was done"
        );
        let reported: Vec<&String> = boundaries.iter().flat_map(|b| &b.errors).collect();
        let left_out = "program.steps[1].do[0]: left out: mark: \"seen\" was made at 1 fs: a mark \
                        is made once";
        assert_eq!(reported, [left_out]);
    }

    #[test]
    fn a_condition_on_a_value_that_is_not_there_is_neither_yes_nor_no() {
        let mut scenario = two_hydrogens();
        // Without a thermostat a collision has no thermal energy to compare with.
        scenario["model"]["dynamics"]["thermostat"] = json!(null);
        scenario["setup"].as_array_mut().unwrap().pop();
        scenario["program"] = json!({
            "end": { "at": fs(4) },
            "steps": [{
                "when": {
                    "ask": ["collision", "left", "right"], "field": "thermal",
                    "above": kcal_mol(0)
                },
                "within": fs(2),
                "do": { "op": "mark", "name": "warm" },
                "else": { "op": "mark", "name": "no scale" }
            }, {
                // At rest the two aim nowhere: there is no impact parameter either.
                "when": {
                    "ask": ["collision", "left", "right"], "field": "impact",
                    "below": angstrom(1)
                },
                "do": { "op": "mark", "name": "aimed" }
            }]
        });
        let mut session = start(&scenario);
        let boundaries = run_to_the_end(&mut session);

        // Nothing is wrong, so the run goes to its end. And nothing is known, so neither
        // the step nor its `else` is done: an `else` is for a condition known not to hold.
        assert_eq!(session.state(), &RunState::Ended);
        let marks = session.run().marks();
        assert!(!marks.contains_key("warm") && !marks.contains_key("no scale"));
        // The impact parameter is there as soon as the two move, and then its step is done.
        assert!(marks.contains_key("aimed"));

        // What cannot be told is said once, where it begins, and not at every boundary.
        let mut told: Vec<String> = vec![];
        told.extend(session.boundary_at_start().errors.iter().cloned());
        told.extend(boundaries.iter().flat_map(|b| b.errors.iter().cloned()));
        let about_the_scale: Vec<&String> = told
            .iter()
            .filter(|trouble| trouble.starts_with("program.steps[0].when"))
            .collect();
        assert_eq!(about_the_scale.len(), 1, "{told:?}");
        assert!(about_the_scale[0].contains("there is no such value now"));
    }

    #[test]
    fn a_program_names_what_it_adds_and_acts_on_nothing_else() {
        let add_h2 = |name: Option<&str>| {
            let mut add = json!({ "op": "add", "molecule": "h2", "center": angstrom([0, 9, 0]) });
            if let Some(name) = name {
                add["as"] = json!(name);
            }
            add
        };
        let with_steps = |steps: Value| {
            let mut scenario = two_hydrogens();
            scenario["program"] = json!({ "end": { "at": fs(4) }, "steps": steps });
            scenario
        };
        let refusal = |steps: Value| start_with(&with_steps(steps), &[]).err().unwrap().message;

        // The name the engine would give depends on who else added what: a program says it.
        let unnamed = refusal(json!([{ "at": fs(1), "do": add_h2(None) }]));
        assert!(
            unnamed.contains("an add in a program names its fragment with \"as\""),
            "{unnamed}"
        );
        // So does the id of an atom it adds: H5 here, unless somebody added atoms before.
        let by_id = refusal(json!([
            { "at": fs(1), "do": add_h2(Some("mine")) },
            { "at": fs(2), "do": { "op": "remove", "what": "H5", "charge": 0 } }
        ]));
        assert!(
            by_id.starts_with("program.steps[1].do: \"H5\" is neither an atom"),
            "{by_id}"
        );
        assert!(by_id.contains("named through their fragment"), "{by_id}");

        // Named by the program, what it adds is what it acts on, whoever else adds what.
        let scenario = with_steps(json!([
            { "at": fs(1), "do": add_h2(Some("mine")) },
            { "at": fs(2), "do": { "op": "remove", "what": "mine", "charge": 0 } }
        ]));
        let mut session = start(&scenario);
        let of_the_agent = json!({
            "op": "add", "molecule": "h2", "center": angstrom([0, 14, 0])
        });
        let of_the_agent = crate::json::read_action(&session, &of_the_agent).unwrap();
        let added = session.intervene(&of_the_agent, "ai", false).unwrap();
        let Some(Report::Added { atoms, .. }) = added.report else {
            panic!("an add reports what it added");
        };
        assert_eq!(
            atoms,
            ["H5", "H6"],
            "the agent came first and has these ids"
        );

        run_to_the_end(&mut session);
        assert_eq!(session.state(), &RunState::Ended);
        // The program removed its own H7 and H8; the agent's molecule is still there.
        assert_eq!(session.world().ids(), ["H1", "H2", "H3", "H4", "H5", "H6"]);
    }

    #[test]
    fn what_does_not_fit_the_world_now_is_left_out_of_a_program_but_stops_a_journal() {
        let with_step = |action: Value| {
            let mut scenario = two_hydrogens_and_one_that_left();
            scenario["program"] = json!({
                "end": { "at": fs(3) },
                "steps": [{ "at": fs(1), "do": action }]
            });
            scenario
        };

        // Nothing is bonded to the molecule but its own atoms: the selector matches nothing
        // now. Nobody wrote anything wrong, and a program goes on without the action.
        let nothing_there = json!({ "op": "remove", "what": "bonded to left", "charge": 0 });
        let mut session = start(&with_step(nothing_there.clone()));
        let boundaries = run_to_the_end(&mut session);
        assert_eq!(session.state(), &RunState::Ended);
        let told: Vec<&String> = boundaries.iter().flat_map(|b| &b.errors).collect();
        assert_eq!(told.len(), 1);
        assert!(
            told[0].starts_with("program.steps[0].do: left out: remove: "),
            "{told:?}"
        );

        // The same request from an agent is refused, and says it is no mistake.
        let mut session = start(&two_hydrogens());
        let refused = session
            .intervene(&action(nothing_there), "ai", false)
            .unwrap_err();
        assert_eq!(refused.consequence, crate::error::Consequence::NotNow);

        // A resolved action is exact, as a journal has it. If it does not fit, the world is
        // not the one it was resolved for, and going on would be another run.
        let resolved = json!({
            "op": "translate", "atoms": ["H5"], "by": { "unit": "bohr", "amount": [0, 0, 1] }
        });
        let mut session = start(&with_step(resolved));
        run_to_the_end(&mut session);
        let RunState::Failed { failure } = session.state() else {
            panic!("the run stopped: {:?}", session.state());
        };
        assert_eq!(
            failure,
            "program.steps[0].do: translate: atom H5 has left the world"
        );
    }

    #[test]
    fn not_makes_no_yes_of_a_question_that_has_no_answer() {
        let mut scenario = two_hydrogens_and_one_that_left();
        // H5 has left the world. Whether it is far from H1 or near it cannot be told, and
        // the opposite of what cannot be told cannot be told either.
        let far = json!({ "ask": ["distance", "H1", "H5"], "above": angstrom(50) });
        let near = json!({ "ask": ["distance", "H1", "H5"], "below": angstrom(50) });
        // A charge by an atom that is not among those asked about is not there either.
        let no_charge = json!({ "ask": ["charges", "left"], "field": "H5", "below": 5 });
        scenario["program"] = json!({
            "end": { "at": fs(3) },
            "steps": [
                { "when": far, "do": { "op": "mark", "name": "far" } },
                { "when": { "not": near }, "do": { "op": "mark", "name": "not near" } },
                { "when": no_charge.clone(), "do": { "op": "mark", "name": "charged" } },
                { "when": { "not": no_charge }, "do": { "op": "mark", "name": "not charged" } },
                { "when": { "any": [
                    { "ask": ["bond", "H1", "H2"], "is": true },
                    { "ask": ["distance", "H1", "H5"], "below": angstrom(50) }
                ] }, "do": { "op": "mark", "name": "what is known decides" } }
            ]
        });
        let mut session = start(&scenario);
        run_to_the_end(&mut session);

        assert_eq!(session.state(), &RunState::Ended);
        let marks: Vec<&String> = session.run().marks().keys().collect();
        assert_eq!(marks, ["what is known decides"]);
    }

    /// Springs whose questions on the side (those asked afresh) fail when `fails` says so,
    /// by the number of the question. The steps of the run are never afresh and never fail.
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
        let engine = Engine::new(move || {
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
        json!({ "ask": ["charges", "H1"], "field": "H1", "below": 5 })
    }

    #[test]
    fn a_step_that_repeats_is_done_once_for_a_condition_that_held_through_a_failure() {
        let mut scenario = two_hydrogens();
        scenario["program"] = json!({
            "end": { "at": fs(5) },
            "steps": [{
                "when": charge_is_small(), "repeat": true,
                "do": { "op": "set", "thermostat": { "temperature": kelvin(350) } }
            }]
        });
        // The calculator cannot answer at the fourth boundary, and can again after it.
        let mut session = start_where_questions_fail(&scenario, |number| number == 3);
        let mut boundaries = vec![session.boundary_at_start().clone()];
        boundaries.extend(run_to_the_end(&mut session));

        let times_done: usize = boundaries.iter().map(|b| b.triggered.len()).sum();
        assert_eq!(times_done, 1, "it held all along: once");
        let reported: Vec<&String> = boundaries.iter().flat_map(|b| &b.errors).collect();
        assert_eq!(reported.len(), 1, "{reported:?}");
        assert!(reported[0].contains("did not converge"), "{reported:?}");
    }

    #[test]
    fn a_deadline_does_not_do_its_else_while_the_calculator_cannot_tell() {
        let mut scenario = two_hydrogens();
        scenario["program"] = json!({
            "end": { "at": fs(5) },
            "steps": [{
                "when": charge_is_small(), "within": fs(1),
                "do": { "op": "mark", "name": "came" },
                "else": { "op": "mark", "name": "never came" }
            }]
        });
        // No answer until after the deadline; then the condition is found to hold.
        let mut session = start_where_questions_fail(&scenario, |number| number < 5);
        let mut boundaries = vec![session.boundary_at_start().clone()];
        boundaries.extend(run_to_the_end(&mut session));

        let marks = session.run().marks();
        assert!(
            !marks.contains_key("never came"),
            "it was never known not to hold"
        );
        assert_eq!(
            marks["came"].time_fs, 2.5,
            "the first boundary it could be told at"
        );
        // A trouble that lasts is told when it begins, not at every boundary.
        let reported: usize = boundaries.iter().map(|b| b.errors.len()).sum();
        assert_eq!(reported, 1);
    }

    #[test]
    fn a_live_action_goes_into_the_journal_under_its_author() {
        let mut session = start(&two_hydrogens());
        let done = session
            .intervene(&push_left_at_right(), "ai", true)
            .unwrap();
        assert_eq!(done.resolved[0].name(), "set_state");
        assert_eq!(session.run().journal().last().unwrap().by, "ai");

        let at_nobody = action(
            json!({ "op": "push", "what": "left", "toward": "nobody", "energy": kcal_mol(3) }),
        );
        assert!(session.intervene(&at_nobody, "ai", true).is_err());
        assert_eq!(
            session.run().journal().len(),
            4,
            "a refused action leaves no trace"
        );

        let mark = action(json!({ "op": "mark", "name": "pushed" }));
        session.intervene(&mark, "user", false).unwrap();
        assert!(session.run().marks().contains_key("pushed"));

        // A mark names one moment: made again, it is refused and not passed over.
        session.next_boundary();
        let again = session.intervene(&mark, "user", false).unwrap_err();
        assert_eq!(
            again.message,
            "mark: \"pushed\" was made at 0 fs: a mark is made once"
        );
        assert_eq!(session.run().marks()["pushed"].time_fs, 0.0);
    }

    #[test]
    fn the_run_can_be_asked_for() {
        let mut session = start(&two_hydrogens());
        let mark = action(json!({ "op": "mark", "name": "here" }));
        session.intervene(&mark, "user", false).unwrap();

        let run = session.observe(&query(json!(["run"]))).unwrap().written();
        assert_eq!(run["state"], json!("running"));
        assert_eq!(run["has_an_end"], json!(true));
        assert_eq!(run["marks"]["here"]["step"], json!(0));
        assert_eq!(
            run["started"]["time"],
            json!({ "unit": "fs", "amount": 0.0 })
        );

        run_to_the_end(&mut session);
        let run = session.observe(&query(json!(["run"]))).unwrap().written();
        assert_eq!(run["state"], json!("ended"));

        // What the world has, a session answers as it answers any query.
        let world = session.observe(&query(json!(["world"]))).unwrap().written();
        assert_eq!(world["fragments"][0]["name"], json!("left"));
    }

    #[test]
    fn a_saved_world_keeps_the_molecules_an_add_may_name() {
        let mut scenario = two_hydrogens();
        scenario["program"] = json!({ "steps": [] });
        let session = start(&scenario);
        let saved = session.save_world().to_json();
        assert!(saved["molecules"]["h2"].is_object(), "{saved}");

        let mut loaded = start(&saved);
        let by_name = json!({ "op": "add", "molecule": "h2", "center": angstrom([0, 9, 0]) });
        let read = crate::json::read_action(&loaded, &by_name).unwrap();
        assert!(matches!(read, Action::Add(_)), "{read:?}");

        // A molecule comes with its bonds: they did not form here, and are not events. That
        // there is one piece more is.
        let added = loaded.intervene(&read, "ai", false).unwrap();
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
            "op": "add", "center": angstrom([0, 9, 0]),
            "molecule": { "charge": 0, "elements": ["H"],
            "positions": angstrom([[0, 0, 0]]) }
        }));
        let added = session.intervene(&far, "ai", false).unwrap();
        assert_eq!(
            serde_json::to_value(&added.events).unwrap(),
            json!([{
                "at": { "step": 0, "time": fs(0.0) },
                "type": "composition", "from": "2 H2", "to": "2 H2 + H"
            }])
        );

        // Put next to a molecule, with the bond meant, it bonds: that is an event too.
        let close = action(json!({
            "op": "place", "what": "H5", "may_bond": true,
            "at": { "from": "H1", "distance": angstrom(0.8), "along": { "from": "H2", "to": "H1" } }
        }));
        let placed = session.intervene(&close, "ai", false).unwrap();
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
    fn times_in_a_program_are_counted_from_the_start_of_the_run() {
        // A world saved with 5 fs behind it.
        let mut earlier = two_hydrogens();
        earlier["program"] = json!({ "steps": [] });
        let mut session = start(&earlier);
        for _ in 0..10 {
            session.next_boundary();
        }
        let mut saved = session.save_world().to_json();
        assert_eq!(saved["world"]["time"], json!(fs(5.0)));

        // A program run on it does not care where the clock of the world stands.
        saved["program"] = json!({
            "end": { "at": fs(4) },
            "steps": [
                { "at": fs(1), "do": { "op": "mark", "name": "early" } },
                {
                    "when": { "ask": ["distance", "left", "right"], "below": angstrom(0.01) },
                    "within": fs(2),
                    "do": { "op": "mark", "name": "never" },
                    "else": { "op": "mark", "name": "late" }
                },
                { "after_mark": "late", "plus": fs(1), "do": { "op": "mark", "name": "later" } }
            ]
        });
        let mut later = start(&saved);
        run_to_the_end(&mut later);

        let times: Vec<(&str, f64)> = later
            .run()
            .marks()
            .iter()
            .map(|(name, made)| (name.as_str(), made.time_fs))
            .collect();
        assert_eq!(times, [("early", 6.0), ("late", 7.0), ("later", 8.0)]);
        assert_eq!(later.world().time_fs(), 9.0, "4 fs after it started at 5");

        // Its journal is written the same way, and replays from the same world.
        let journal = later.journal();
        assert_eq!(journal.program.steps[0].at, Duration::femtoseconds(1.0));
        assert_eq!(
            journal.program.end.as_ref().unwrap().at,
            Duration::femtoseconds(4.0)
        );
        let mut replay = start(&journal.to_json());
        run_to_the_end(&mut replay);
        assert_eq!(replay.world().positions(), later.world().positions());
        assert_eq!(replay.run().marks(), later.run().marks());
    }

    #[test]
    fn a_replayed_run_keeps_the_authors_of_its_actions() {
        let mut session = start(&two_hydrogens());
        while let Some(boundary) = session.next_boundary() {
            if boundary.at.time_fs == 5.0 {
                session
                    .intervene(&push_left_at_right(), "ai", false)
                    .unwrap();
                let mark = action(json!({ "op": "mark", "name": "pushed" }));
                session.intervene(&mark, "user", false).unwrap();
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
        run_to_the_end(&mut replay);
        assert_eq!(authors(&replay), ["ai", "user"], "as in the run it replays");
        // And so does the journal of the replay: it can be handed on again.
        assert_eq!(replay.journal().program, session.journal().program);
    }

    #[test]
    fn the_journal_replays_the_run_to_the_bit() {
        let mut scenario = two_hydrogens();
        scenario["program"] = json!({
            "end": { "at": fs(30) },
            "steps": [
                {
                    "at": fs(10),
                    "do": { "op": "set", "thermostat": { "temperature": kelvin(500) } }
                }
            ]
        });
        let mut session = start(&scenario);
        while let Some(boundary) = session.next_boundary() {
            if boundary.at.time_fs == 15.0 {
                session
                    .intervene(&push_left_at_right(), "ai", false)
                    .unwrap();
            }
        }

        let journal = session.journal();
        assert_eq!(journal.program.steps.len(), 2);
        assert_eq!(journal.program.steps[1].by, "ai");

        // The journal goes through text, as it would between programs.
        let written = serde_json::to_string(&journal).unwrap();
        let mut replay = start(&serde_json::from_str(&written).unwrap());
        run_to_the_end(&mut replay);
        assert_eq!(replay.world().time_fs(), session.world().time_fs());
        assert_eq!(replay.world().positions(), session.world().positions());
        assert_eq!(replay.world().velocities(), session.world().velocities());
    }

    #[test]
    fn a_saved_world_loads_to_the_bit_and_goes_on_the_same() {
        let mut scenario = two_hydrogens();
        scenario["program"] = json!({ "steps": [] });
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
        scenario["program"] = json!({ "steps": [], "end": { "at": fs(200) } });
        let mut session = start(&scenario);
        run_to_the_end(&mut session);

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
        scenario["program"] = json!({ "steps": [] });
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
        let engine = Engine::new(move || {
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
        let boundaries = run_to_the_end(&mut session);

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
        let boundaries = run_to_the_end(&mut session);
        let stalled_at = boundaries.last().unwrap().at;
        assert!(matches!(session.state(), RunState::Stalled { .. }));

        assert!(session.retry_after_stall());
        let next = session.next_boundary().unwrap();
        assert_eq!(next.run, RunState::Running);
        assert_eq!(next.at.step, stalled_at.step + 1, "the same step, made now");
    }

    /// The scenario of two hydrogen molecules with a third that is added and taken out again
    /// before the velocities are given.
    fn two_hydrogens_and_one_that_left() -> Value {
        let mut scenario = two_hydrogens();
        let setup = scenario["setup"].as_array_mut().unwrap();
        let thermalize = setup.pop().unwrap();
        setup.push(json!({
            "op": "add", "molecule": "h2", "as": "third",
            "center": angstrom([0, 8, 0])
        }));
        setup.push(json!({
            "op": "remove", "what": "third", "charge": 0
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

        run_to_the_end(&mut plain);
        run_to_the_end(&mut with_gone);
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

        let composition = with_gone.observe(&query(json!(["composition"]))).unwrap();
        assert_eq!(
            composition.written(),
            json!("2 H2"),
            "what left is not counted"
        );
    }

    #[test]
    fn atoms_that_left_are_saved_with_the_world() {
        let mut scenario = two_hydrogens_and_one_that_left();
        scenario["program"] = json!({ "steps": [] });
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
            "op": "add", "center": angstrom([0, 9, 0]),
            "molecule": { "charge": 0, "elements": ["H", "H"],
            "positions": angstrom([[0.0, 0.0, 0.0], [0.74, 0.0, 0.0]]) }
        }));
        let added = loaded.intervene(&again, "ai", false).unwrap();
        let report = serde_json::to_value(&added.report).unwrap();
        assert_eq!(
            report["atoms"],
            json!(["H7", "H8"]),
            "H5 and H6 are not given again"
        );
        assert_eq!(report["fragment"], json!("h2_1"), "named by its formula");
        let asked = loaded
            .observe(&query(json!(["distance", "H1", "H6"])))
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
        let faster = action(json!({ "op": "thermalize", "temperature": kelvin(500), "seed": 2 }));
        session.intervene(&faster, "ai", false).unwrap();
        assert!(session.potential_energy().is_some());

        let moved = action(json!({
            "op": "place", "what": "right", "at": { "from": "left", "distance": angstrom(4) }
        }));
        session.intervene(&moved, "ai", false).unwrap();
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
    fn a_frame_has_orbitals_only_when_asked_and_asking_does_not_change_the_run() {
        let mut looked_at = start(&two_hydrogens_and_one_that_left());
        let mut left_alone = start(&two_hydrogens_and_one_that_left());
        assert!(looked_at.frame().orbitals.is_none());

        for _ in 0..5 {
            let frame = looked_at.frame_with_orbitals().unwrap();
            let orbitals = frame.orbitals.unwrap();
            // The shells are on the atoms that are in the world, by their numbers in the
            // frame: atoms 4 and 5 have left.
            let on_atoms: Vec<usize> = orbitals.shells.iter().map(|shell| shell.atom).collect();
            assert_eq!(on_atoms, [0, 1, 2, 3]);
            assert_eq!(orbitals.energies.amount.len(), 4);
            looked_at.next_boundary().unwrap();
            left_alone.next_boundary().unwrap();
        }
        assert_eq!(
            looked_at.world().positions(),
            left_alone.world().positions()
        );
        assert_eq!(
            looked_at.world().velocities(),
            left_alone.world().velocities()
        );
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
