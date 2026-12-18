//! Carrying out an action: resolving it against the world and applying what it resolves to.
//!
//! Every action here works the same way. It reads the world, works out one or more resolved
//! actions, and hands each to [`Performing::emit`], which applies it at once and records it.
//! If anything fails on the way, the world is put back as it was.

use serde::Serialize;

use super::resolved::{apply_resolved, ResolvedAction, ResolvedAtom};
use super::{
    Action, Add, Direction, Molecule, Orient, Place, PlaceTarget, Push, Remove, Shake, Thermalize,
};
use crate::bonds::{bond_changes, bonding_distance_angstrom, formula, BondGraph};
use crate::calculator::Calculators;
use crate::error::{require, require_of_the_world, Error, Result};
use crate::integrate::{evaluate, step, temperature, thermal_velocities};
use crate::model::{Thermostat, ThermostatKind};
use crate::quantity::{Angle, Duration, Length, Temperature, Velocity};
use crate::query::{
    centre_of_mass, collision, contacts, interaction, states_of_parts, Collision, Contact,
    Interaction,
};
use crate::random::RandomStream;
use crate::select::{atoms_of_point, axis, point, resolve_one, resolve_some, Reading, Selector};
use crate::shape::{Described, Field, Kind};
use crate::units::{bohr_to_angstrom, electron_count, Element};
use crate::vector::{
    add, angle_between, apply_matrix, best_rotation, centroid, cross, distance, dot, length,
    rotation_between, scale, subtract, unit, Vec3, ZERO,
};
use crate::world::{check_spin, is_valid_name, Atom, World};

/// What an action came to.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    /// What the action resolved to, in the order it was applied.
    pub resolved: Vec<ResolvedAction>,
    /// What came of it, for whoever acted.
    pub report: Option<Report>,
}

const BOND_CHANGE: &[Field] = &[
    Field::required(
        "type",
        Kind::OneOf(&["bond-formed", "bond-broken"]),
        "whether the bond formed or broke",
    ),
    Field::required(
        "atoms",
        Kind::ListOf(&Kind::Text, 2),
        "the ids of the two atoms",
    ),
];

const INTERACTION_FAILED: &[Field] = &[Field::required(
    "error",
    Kind::Text,
    "why the interaction could not be worked out",
)];

const BONDS_CHANGED: Field = Field::optional(
    "bonds_changed",
    Kind::List(&Kind::Object(BOND_CHANGE)),
    "the bonds the action made or broke",
);

const CONTACTS_LEFT: Field = Field::optional(
    "contacts",
    crate::query::CONTACTS,
    "the closest pairs between the moved atoms and the rest, the most overlapping first",
);

const INTERACTION_LEFT: Field = Field::optional(
    "interaction",
    Kind::Either(&[
        Kind::Object(crate::query::INTERACTION),
        Kind::Object(INTERACTION_FAILED),
    ]),
    "how the moved atoms and the rest interact now, as the query `interaction` answers",
);

const WORLD_CHARGE_NOW: Field = Field::required(
    "world_charge",
    Kind::Integer,
    "the charge the whole world has now",
);

const WORLD_UNPAIRED_NOW: Field = Field::required(
    "world_unpaired",
    Kind::Integer,
    "the unpaired electrons the whole world has now",
);

/// How the report of `add` is written.
pub const ADDED: &[Field] = &[
    Field::required("fragment", Kind::Text, "the name of the new fragment"),
    Field::required(
        "atoms",
        Kind::List(&Kind::Text),
        "the ids the engine gave the new atoms",
    ),
    WORLD_CHARGE_NOW,
    WORLD_UNPAIRED_NOW,
    BONDS_CHANGED,
    CONTACTS_LEFT,
    INTERACTION_LEFT,
];

/// How the report of `remove` is written.
pub const REMOVED: &[Field] = &[
    Field::required(
        "removed",
        Kind::List(&Kind::Text),
        "the ids of the atoms that left",
    ),
    WORLD_CHARGE_NOW,
    WORLD_UNPAIRED_NOW,
];

/// How the report of `place` is written.
pub const PLACED: &[Field] = &[BONDS_CHANGED, CONTACTS_LEFT, INTERACTION_LEFT];

/// How the report of `orient` is written.
pub const ORIENTED: &[Field] = &[
    Field::required("turned", <Angle>::KIND, "how far the atoms were turned"),
    Field::required(
        "rolled",
        <Angle>::KIND,
        "how far they were then rolled about the axis",
    ),
    Field::required(
        "axis_to_target",
        <Angle>::KIND,
        "how far the axis is from pointing at the target after all: zero when it could",
    ),
    BONDS_CHANGED,
    CONTACTS_LEFT,
    INTERACTION_LEFT,
];

/// How the report of `push` is written.
pub const PUSHED: &[Field] = &[Field::required(
    "collision",
    Kind::Object(crate::query::COLLISION),
    "how the two move now, as the query `collision` answers",
)];

/// How the report of `thermalize` is written.
pub const THERMALIZED: &[Field] = &[Field::required(
    "temperature",
    <Temperature>::KIND,
    "the temperature of the atoms that were given velocities",
)];

const SHAKEN_MOLECULE: &[Field] = &[
    Field::required("molecule", Kind::Text, "the molecule, as it was named"),
    Field::required(
        "charge",
        Kind::Integer,
        "the charge it was taken to have on its own",
    ),
    Field::required(
        "unpaired",
        Kind::Integer,
        "the unpaired electrons it was taken to have",
    ),
];

/// How the report of `shake` is written.
pub const SHAKEN: &[Field] = &[
    Field::required(
        "shaken",
        Kind::List(&Kind::Object(SHAKEN_MOLECULE)),
        "the molecules that were shaken",
    ),
    Field::optional(
        "notes",
        Kind::List(&Kind::Text),
        "what was not shaken, and why",
    ),
];

/// What an action left behind.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Report {
    Added {
        fragment: String,
        atoms: Vec<String>,
        /// The charge and the unpaired electrons the world has now.
        world_charge: i64,
        world_unpaired: i64,
        #[serde(flatten)]
        placement: Placement,
    },
    Removed {
        removed: Vec<String>,
        /// The charge and the unpaired electrons the world has now.
        world_charge: i64,
        world_unpaired: i64,
    },
    Placed(Placement),
    Oriented {
        turned: Angle,
        rolled: Angle,
        /// How far the axis is from pointing at the target after all: zero when it could.
        axis_to_target: Angle,
        #[serde(flatten)]
        placement: Placement,
    },
    Pushed {
        collision: Collision,
    },
    Thermalized {
        temperature: Temperature,
    },
    Shaken {
        /// The molecules that were shaken, with the charge and the unpaired electrons each
        /// was taken to have on its own.
        shaken: Vec<ShakenMolecule>,
        /// What was not shaken, and why.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        notes: Vec<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ShakenMolecule {
    pub molecule: String,
    pub charge: i64,
    pub unpaired: i64,
}

/// What moving atoms into place did: the bonds it made or broke, the closest contacts of the
/// moved atoms with the rest, and how the two interact. "Placed with a clash" shows at once.
#[derive(Clone, Debug, PartialEq, Default, Serialize)]
pub struct Placement {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bonds_changed: Option<Vec<BondChangeReport>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contacts: Option<Vec<Contact>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interaction: Option<InteractionReport>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BondChangeReport {
    /// `"bond-formed"` or `"bond-broken"`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub atoms: [String; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum InteractionReport {
    Found(Interaction),
    Failed { error: String },
}

/// The bonds of the world before an action, to tell afterwards what changed.
struct Before {
    bonds: BondGraph,
}

/// An action being carried out.
struct Performing<'a> {
    world: &'a mut World,
    calculators: &'a mut Calculators,
    resolved: Vec<ResolvedAction>,
    /// Work out what placing left behind. It costs four calculations: the whole world, for
    /// the charges of the two parts, then the two together and each alone.
    want_report: bool,
    before: Before,
}

/// Applies one action at the current boundary.
///
/// On an error the world is as it was and nothing has been resolved.
pub fn perform(
    world: &mut World,
    calculators: &mut Calculators,
    action: &Action,
    want_report: bool,
) -> Result<Outcome> {
    let saved = world.clone();
    let before = Before {
        bonds: world.bonds().clone(),
    };
    let mut performing = Performing {
        world,
        calculators,
        resolved: Vec::new(),
        want_report,
        before,
    };

    match performing.run(action) {
        Ok(report) => Ok(Outcome {
            resolved: performing.resolved,
            report,
        }),
        Err(error) => {
            *performing.world = saved;
            // Every refusal of an action begins with the name of the action, wherever in
            // the engine it was refused.
            let name = action.name();
            if error.message.starts_with(&format!("{name}:")) {
                Err(error)
            } else {
                Err(error.in_context(name))
            }
        }
    }
}

impl Performing<'_> {
    fn run(&mut self, action: &Action) -> Result<Option<Report>> {
        match action {
            Action::Add(add) => self.add(add),
            Action::Remove(remove) => self.remove(remove),
            Action::Place(place) => self.place(place),
            Action::Orient(orient) => self.orient(orient),
            Action::Push(push) => self.push(push),
            Action::Thermalize(thermalize) => self.thermalize(thermalize),
            Action::Shake(shake) => self.shake(shake),
            Action::Set(patch) => {
                self.emit(ResolvedAction::Set(patch.clone()))?;
                Ok(None)
            }
            Action::Resolved(resolved) => {
                self.emit(resolved.clone())?;
                Ok(None)
            }
        }
    }

    /// Applies a resolved action to the world and records it.
    fn emit(&mut self, resolved: ResolvedAction) -> Result<()> {
        // New settings of the calculator are the calculator's to accept: the calculators
        // are made anew with them before the world is told, so that settings it refuses
        // change nothing.
        let settings_now = &self.world.model.calculator.settings;
        let new_settings = match &resolved {
            ResolvedAction::Set(patch) => patch.calculator_settings_after(settings_now),
            _ => None,
        };
        let new_calculators = match &new_settings {
            Some(settings) => Some(
                self.calculators
                    .made_anew(settings, "calculator.settings")?,
            ),
            None => None,
        };

        apply_resolved(self.world, &resolved)?;
        if let Some(calculators) = new_calculators {
            *self.calculators = calculators;
        }
        self.resolved.push(resolved);
        Ok(())
    }

    fn read_world(&mut self) -> Reading {
        Reading::of(self.world)
    }

    fn add(&mut self, action: &Add) -> Result<Option<Report>> {
        let molecule = &action.molecule;
        let elements = &molecule.elements;
        let atom_count = elements.len();
        require(atom_count > 0, || "add: the molecule has no atoms".into())?;
        require(molecule.positions.amount.len() == atom_count, || {
            format!("add: the molecule has one position for each of its {atom_count} atoms")
        })?;

        let ids = new_atom_ids(self.world, elements);
        let fragment_name = match &action.fragment_name {
            Some(name) => name.clone(),
            None => free_fragment_name(self.world, molecule, &ids),
        };
        let world_charge = self.world.charge + molecule.charge;
        let world_unpaired = self.world.unpaired + fewest_unpaired(elements, molecule.charge);

        // The molecule is moved, without turning, so that its centroid is at the centre.
        let written_positions = molecule.positions.in_bohr();
        let mut centroid = ZERO;
        for position in &written_positions {
            centroid = add(centroid, *position);
        }
        centroid = scale(centroid, 1.0 / atom_count as f64);
        let centre = action.center.in_bohr();
        let positions: Vec<Vec3> = written_positions
            .iter()
            .map(|position| add(subtract(*position, centroid), centre))
            .collect();

        let atoms = elements
            .iter()
            .zip(&ids)
            .map(|(element, id)| ResolvedAtom {
                id: id.clone(),
                element: *element,
            })
            .collect();
        self.emit(ResolvedAction::Add {
            fragment_name: fragment_name.clone(),
            atoms,
            positions: Length::bohr(positions),
            world_charge,
            world_unpaired,
        })?;

        let first_new = self.world.atom_count() - atom_count;
        let new_atoms: Vec<usize> = (first_new..self.world.atom_count()).collect();
        self.refuse_unmeant_bonds("add", &new_atoms, action.may_bond)?;
        let placement = if self.want_report {
            self.placement(&new_atoms)
        } else {
            Placement::default()
        };
        // The report always says what the atoms were called: the caller did not choose.
        Ok(Some(Report::Added {
            fragment: fragment_name,
            atoms: ids,
            world_charge,
            world_unpaired,
            placement,
        }))
    }

    fn remove(&mut self, action: &Remove) -> Result<Option<Report>> {
        let reading = self.read_world();
        let atoms = resolve_some(self.world, &reading, &action.what)?;
        let ids = self.world.ids_of(&atoms);
        let elements: Vec<Element> = atoms
            .iter()
            .map(|&atom| self.world.atoms[atom].element)
            .collect();
        let world_charge = self.world.charge - action.charge;
        let leaving_unpaired = match action.unpaired {
            Some(unpaired) => {
                check_spin(&elements, action.charge, unpaired, "the atoms that leave")
                    .map_err(|refused| Error::action(refused.message))?;
                unpaired
            }
            None => fewest_unpaired(&elements, action.charge),
        };
        // The spins of what leaves and of what stays may point the same way or opposite
        // ways: either way the world keeps the difference.
        let world_unpaired = (self.world.unpaired - leaving_unpaired).abs();
        self.emit(ResolvedAction::Remove {
            atoms: ids.clone(),
            world_charge,
            world_unpaired,
        })?;
        Ok(Some(Report::Removed {
            removed: ids,
            world_charge,
            world_unpaired,
        }))
    }

    fn place(&mut self, action: &Place) -> Result<Option<Report>> {
        let reading = self.read_world();
        let world: &World = self.world;
        let moved = resolve_some(world, &reading, &action.what)?;
        let anchor = match &action.anchor {
            Some(spec) => {
                // The anchor is the point of the moved atoms that lands at the target. One
                // made of other atoms would send the moved ones somewhere else.
                let anchor_atoms = atoms_of_point(world, &reading, spec)?;
                let outside = anchor_atoms.iter().find(|atom| !moved.contains(atom));
                if let Some(&atom) = outside {
                    return Err(Error::action(format!(
                        "place: the anchor has {}, which is not among the atoms being moved",
                        world.atoms[atom].id
                    )));
                }
                point(world, &reading, spec)?
            }
            None => centroid(&world.positions, &moved),
        };

        let target = match &action.at {
            PlaceTarget::Position(position) => position.in_bohr(),
            PlaceTarget::FromPoint {
                from,
                distance,
                along,
            } => {
                let from_atoms = atoms_of_point(world, &reading, from)?;
                require(!from_atoms.iter().any(|atom| moved.contains(atom)), || {
                    "place: \"from\" is among the atoms being moved".into()
                })?;
                let origin = point(world, &reading, from)?;
                let to_anchor = subtract(anchor, origin);
                let direction = match along {
                    None => unit(to_anchor),
                    Some(Direction::Axis(spec)) => {
                        axis(world, &reading, spec)?.direction_towards(to_anchor)
                    }
                    Some(Direction::Toward(spec)) => {
                        unit(subtract(point(world, &reading, spec)?, origin))
                    }
                };
                require_of_the_world(length(direction) > 0.0, || {
                    "place: no direction to place along".into()
                })?;
                add(origin, scale(direction, distance.in_bohr()))
            }
        };

        let ids = self.world.ids_of(&moved);
        self.emit(ResolvedAction::Translate {
            atoms: ids,
            by: Length::bohr(subtract(target, anchor)),
        })?;
        self.refuse_unmeant_bonds("place", &moved, action.may_bond)?;
        if !self.want_report {
            return Ok(None);
        }
        Ok(Some(Report::Placed(self.placement(&moved))))
    }

    fn orient(&mut self, action: &Orient) -> Result<Option<Report>> {
        let reading = self.read_world();
        let turned = resolve_some(self.world, &reading, &action.what)?;
        let axis_before = axis(self.world, &reading, &action.axis)?;
        let origin = axis_before.origin;
        let to_target = unit(subtract(
            point(self.world, &reading, &action.toward)?,
            origin,
        ));
        require_of_the_world(length(to_target) > 0.0, || {
            "orient: the target is at the origin of the axis".into()
        })?;

        let turn = rotation_between(axis_before.direction_towards(to_target), to_target);
        let ids = self.world.ids_of(&turned);
        self.emit(ResolvedAction::Rotate {
            atoms: ids.clone(),
            center: Length::bohr(origin),
            axis: turn.axis,
            angle: Angle::radians(turn.angle),
        })?;

        let mut rolled = 0.0;
        if let Some(roll) = &action.roll {
            // Turn about the line to the target until the atom faces its own target.
            let reading = self.read_world();
            let atom = resolve_one(self.world, &reading, &roll.atom)?;
            let to_atom = subtract(self.world.positions[atom], origin);
            let to_goal = subtract(point(self.world, &reading, &roll.toward)?, origin);
            let atom_across = subtract(to_atom, scale(to_target, dot(to_atom, to_target)));
            let goal_across = subtract(to_goal, scale(to_target, dot(to_goal, to_target)));
            if length(atom_across) > 1e-6 && length(goal_across) > 1e-6 {
                rolled = dot(cross(atom_across, goal_across), to_target)
                    .atan2(dot(atom_across, goal_across));
                self.emit(ResolvedAction::Rotate {
                    atoms: ids,
                    center: Length::bohr(origin),
                    axis: to_target,
                    angle: Angle::radians(rolled),
                })?;
            }
        }

        self.refuse_unmeant_bonds("orient", &turned, action.may_bond)?;
        if !self.want_report {
            return Ok(None);
        }
        let reading = self.read_world();
        let axis_after = axis(self.world, &reading, &action.axis)?;
        let target_from_axis = subtract(
            point(self.world, &reading, &action.toward)?,
            axis_after.origin,
        );
        let off_target = angle_between(axis_after.direction_towards(to_target), target_from_axis);
        Ok(Some(Report::Oriented {
            turned: Angle::radians_as_degrees(turn.angle),
            rolled: Angle::radians_as_degrees(rolled),
            axis_to_target: Angle::radians_as_degrees(off_target),
            placement: self.placement(&turned),
        }))
    }

    fn push(&mut self, action: &Push) -> Result<Option<Report>> {
        let reading = self.read_world();
        let world: &World = self.world;
        let pushed = resolve_some(world, &reading, &action.what)?;
        let target = resolve_some(world, &reading, &action.toward)?;
        require(!pushed.iter().any(|atom| target.contains(atom)), || {
            "push: the two sets overlap".into()
        })?;
        let energy = action.energy.in_hartree();
        require(energy.is_finite() && energy >= 0.0, || {
            "push: energy must not be negative".into()
        })?;

        let masses = world.masses();
        let a = centre_of_mass(world, &pushed, &masses);
        let b = centre_of_mass(world, &target, &masses);
        let total_mass = a.mass + b.mass;
        let reduced_mass = a.mass * b.mass / total_mass;
        let separation = subtract(b.position, a.position);
        let head_on = unit(separation);

        let impact = action.impact.map_or(0.0, |impact| impact.in_bohr());
        let aim = if impact == 0.0 {
            head_on
        } else {
            let side = match &action.side {
                Some(spec) => Some(subtract(point(world, &reading, spec)?, a.position)),
                None => None,
            };
            aim_off_centre(head_on, length(separation), impact, side)?
        };

        // Only the pushed atoms change. Their centre of mass gets the velocity that makes
        // it move, relative to the target as the target moves now, with this energy; the
        // motion they had inside is kept.
        let relative_speed = (2.0 * energy / reduced_mass).sqrt();
        let new_velocity_of_a = add(b.velocity, scale(aim, relative_speed));
        let change = subtract(new_velocity_of_a, a.velocity);

        let velocities: Vec<Vec3> = pushed
            .iter()
            .map(|&atom| add(world.velocities[atom], change))
            .collect();
        let ids = world.ids_of(&pushed);
        self.emit(ResolvedAction::SetState {
            atoms: ids,
            positions: None,
            velocities: Some(Velocity::atomic(velocities)),
        })?;
        Ok(Some(Report::Pushed {
            collision: collision(self.world, &pushed, &target),
        }))
    }

    fn thermalize(&mut self, action: &Thermalize) -> Result<Option<Report>> {
        let kelvin = action.temperature.in_kelvin();
        require(kelvin.is_finite() && kelvin >= 0.0, || {
            "thermalize: temperature must not be negative".into()
        })?;

        let reading = self.read_world();
        let selector = action.what.clone().unwrap_or(Selector::All);
        let atoms = resolve_some(self.world, &reading, &selector)?;
        let masses = self.world.masses();
        let mut velocities = self.world.velocities.clone();
        let mut stream = RandomStream::from_seed(action.seed);
        thermal_velocities(&mut velocities, &masses, &atoms, kelvin, &mut stream);

        let new_velocities: Vec<Vec3> = atoms.iter().map(|&atom| velocities[atom]).collect();
        self.emit(ResolvedAction::SetState {
            atoms: self.world.ids_of(&atoms),
            positions: None,
            velocities: Some(Velocity::atomic(new_velocities)),
        })?;
        let reached = temperature(&self.world.velocities, &masses, &atoms);
        Ok(Some(Report::Thermalized {
            temperature: Temperature::kelvin(reached),
        }))
    }

    fn shake(&mut self, action: &Shake) -> Result<Option<Report>> {
        let duration_fs = action.duration.in_femtoseconds();
        require(duration_fs.is_finite() && duration_fs >= 0.0, || {
            "shake: duration must not be negative".into()
        })?;
        let kelvin = action.temperature.in_kelvin();
        require(kelvin.is_finite() && kelvin >= 0.0, || {
            "shake: temperature must not be negative".into()
        })?;
        if duration_fs == 0.0 {
            return Ok(Some(Report::Shaken {
                shaken: Vec::new(),
                notes: vec!["the duration is zero: nothing to do".into()],
            }));
        }
        let model_tau = self
            .world
            .model
            .dynamics
            .thermostat
            .as_ref()
            .map(|thermostat| thermostat.tau_fs());
        let tau_fs = action
            .tau
            .map(|tau| tau.in_femtoseconds())
            .or(model_tau)
            .filter(|tau| tau.is_finite() && *tau > 0.0)
            .ok_or_else(|| {
                Error::action("shake: tau, or a thermostat in the model to take it from")
            })?;

        // Each item is one molecule, and no atom may be in two of them.
        let reading = self.read_world();
        let mut molecules: Vec<(String, Vec<usize>)> = Vec::new();
        let mut taken: Vec<usize> = Vec::new();
        for molecule in &action.molecules {
            let atoms = resolve_some(self.world, &reading, molecule)?;
            for &atom in &atoms {
                require(!taken.contains(&atom), || {
                    format!(
                        "shake: {} is in two of the molecules",
                        self.world.atoms[atom].id
                    )
                })?;
                taken.push(atom);
            }
            molecules.push((molecule.to_string(), atoms));
        }

        for (name, given) in [("charges", &action.charges), ("unpaired", &action.unpaired)] {
            let count = given.as_ref().map(Vec::len);
            require(count.is_none_or(|count| count == molecules.len()), || {
                format!(
                    "shake: {name} has one number for each molecule: {}",
                    molecules.len()
                )
            })?;
        }

        // Not told the charges, the molecules take those they have in the world.
        let charges_in_the_world = match &action.charges {
            Some(_) => None,
            None => {
                let parts: Vec<&[usize]> = molecules
                    .iter()
                    .map(|(_, atoms)| atoms.as_slice())
                    .collect();
                let side = self.calculators.side.as_mut();
                let (states, _) = states_of_parts(self.world, side, &parts)
                    .map_err(|error| error.in_context("shake: the charges of the molecules"))?;
                Some(states)
            }
        };

        let mut stream = RandomStream::from_seed(action.seed);
        let mut shaken = Vec::new();
        let mut notes = Vec::new();
        let mut moved_atoms = Vec::new();
        let mut new_positions = Vec::new();
        let mut new_velocities = Vec::new();

        for (number, (name, atoms)) in molecules.iter().enumerate() {
            let charge_in_the_world = charges_in_the_world
                .as_ref()
                .map(|states| states[number].charge);
            let state = self.state_of_molecule(action, number, atoms, charge_in_the_world)?;
            if atoms.len() < 2 {
                notes.push(format!(
                    "{name} is one atom: it has no inner geometry to shake. Each item of \
                     \"molecules\" is a molecule of its own"
                ));
                continue;
            }
            let thermal = self.shake_on_its_own(
                name,
                atoms,
                state,
                kelvin,
                tau_fs,
                duration_fs,
                &mut stream,
            )?;
            let laid_back = lay_back_onto(self.world, atoms, &thermal);
            moved_atoms.extend(atoms.iter().copied());
            new_positions.extend(laid_back.positions);
            new_velocities.extend(laid_back.velocities);
            shaken.push(ShakenMolecule {
                molecule: name.clone(),
                charge: state.0,
                unpaired: state.1,
            });
        }

        if !moved_atoms.is_empty() {
            self.emit(ResolvedAction::SetState {
                atoms: self.world.ids_of(&moved_atoms),
                positions: Some(Length::bohr(new_positions)),
                velocities: Some(Velocity::atomic(new_velocities)),
            })?;
        }
        Ok(Some(Report::Shaken { shaken, notes }))
    }

    /// The charge and unpaired electrons to shake a molecule with.
    ///
    /// The charge is the one the action gives for it, or the one it has in the world. The
    /// unpaired electrons are those the action gives, or the fewest that charge allows; a
    /// molecule that is the whole world keeps the world's.
    fn state_of_molecule(
        &self,
        action: &Shake,
        number: usize,
        atoms: &[usize],
        charge_in_the_world: Option<i64>,
    ) -> Result<(i64, i64)> {
        let elements: Vec<_> = atoms
            .iter()
            .map(|&atom| self.world.atoms[atom].element)
            .collect();
        let lowest_spin = |charge: i64| electron_count(&elements, charge).rem_euclid(2);
        let is_the_whole_world = atoms.len() == self.world.present_count();

        let given_charge = action.charges.as_ref().map(|charges| charges[number]);
        let charge = given_charge
            .or(charge_in_the_world)
            .expect("the charges are given, or were read from the world");
        let given_unpaired = action.unpaired.as_ref().map(|unpaired| unpaired[number]);
        let unpaired = match given_unpaired {
            Some(unpaired) => unpaired,
            None if is_the_whole_world && charge == self.world.charge => self.world.unpaired,
            None => lowest_spin(charge),
        };
        check_spin(&elements, charge, unpaired, "shake: a molecule on its own")?;
        Ok((charge, unpaired))
    }

    /// Runs one molecule alone, with a thermostat and without the wall, and returns it as it
    /// is afterwards.
    #[allow(clippy::too_many_arguments)]
    fn shake_on_its_own(
        &mut self,
        name: &str,
        atoms: &[usize],
        (charge, unpaired): (i64, i64),
        kelvin: f64,
        tau_fs: f64,
        duration_fs: f64,
        stream: &mut RandomStream,
    ) -> Result<World> {
        let mut model = self.world.model.clone();
        model.wall = None;
        model.dynamics.thermostat = Some(Thermostat {
            kind: ThermostatKind::Langevin,
            temperature: Temperature::kelvin(kelvin),
            tau: Duration::femtoseconds(tau_fs),
            remove_drift: true,
            seed: stream.state,
        });

        let mut alone = World::empty(model);
        alone.atoms = atoms
            .iter()
            .map(|&atom| self.world.atoms[atom].clone())
            .collect();
        alone.positions = atoms
            .iter()
            .map(|&atom| self.world.positions[atom])
            .collect();
        alone.velocities = vec![ZERO; atoms.len()];
        alone.charge = charge;
        alone.unpaired = unpaired;

        let side = self.calculators.side.as_mut();
        let mut calculation = evaluate(&alone, side, true).map_err(|failure| {
            Error::action(format!(
                "shake: {name} on its own: the calculator failed: {}",
                failure.message
            ))
        })?;

        // The velocities and the thermostat's kicks come from one stream, which goes on to
        // the next molecule afterwards.
        let masses = alone.masses();
        let everyone = alone.present_indices();
        thermal_velocities(&mut alone.velocities, &masses, &everyone, kelvin, stream);
        alone.thermostat_stream = Some(stream.state);

        let step_count = (duration_fs / alone.model.dynamics.dt_fs()).round() as usize;
        for step_number in 0..step_count {
            step(&mut alone, &mut calculation, side).map_err(|failure| {
                Error::action(format!(
                    "shake: {name} failed at step {step_number}: {}",
                    failure.message
                ))
            })?;
        }
        stream.state = alone.thermostat_stream.unwrap_or(stream.state);
        Ok(alone)
    }

    /// Refuses an action that bonded atoms it moved to atoms it did not, unless that was
    /// meant. The refusal names the pairs, how far apart they are and how far they must be.
    fn refuse_unmeant_bonds(&mut self, op: &str, moved: &[usize], may_bond: bool) -> Result<()> {
        if may_bond {
            return Ok(());
        }
        let world: &World = self.world;
        let bonds_now = world.bonds();
        let mut new_bonds = Vec::new();
        for (first, second) in bonds_now.pairs() {
            let joins_moved_and_other = moved.contains(&first) != moved.contains(&second);
            if joins_moved_and_other && !self.before.bonds.has(first, second) {
                let (one, other) = (&world.atoms[first], &world.atoms[second]);
                let apart =
                    bohr_to_angstrom(distance(world.positions[first], world.positions[second]));
                new_bonds.push(format!(
                    "{}-{} ({apart:.2} A apart; they bond below {:.2} A)",
                    one.id,
                    other.id,
                    bonding_distance_angstrom(one, other)
                ));
            }
        }
        require_of_the_world(new_bonds.is_empty(), || {
            format!(
                "{op}: this would bond {}. Put them further apart, or add \"may_bond\": true if \
                 the bond is meant",
                new_bonds.join(", ")
            )
        })
    }

    /// What moving these atoms left behind.
    fn placement(&mut self, moved: &[usize]) -> Placement {
        let reading = self.read_world();
        let world: &World = self.world;
        let mut placement = Placement::default();

        // The bonds of atoms the action took out of the world did not break: they left.
        let bonds_before = self.before.bonds.among_present(&world.atoms);
        let changes = bond_changes(&world.atoms, &bonds_before, &reading.bonds);
        placement.bonds_changed = Some(
            changes
                .into_iter()
                .map(|change| BondChangeReport {
                    kind: if change.formed {
                        "bond-formed"
                    } else {
                        "bond-broken"
                    },
                    atoms: change.atoms,
                })
                .collect(),
        );

        let rest = world.indices_other_than(moved);
        if rest.is_empty() {
            return placement;
        }
        const CONTACTS_LISTED: usize = 3;
        placement.contacts = Some(contacts(world, &reading, moved, &rest, CONTACTS_LISTED));
        let side = self.calculators.side.as_mut();
        placement.interaction = Some(match interaction(world, side, moved, &rest) {
            Ok(found) => InteractionReport::Found(found),
            Err(error) => InteractionReport::Failed {
                error: error.message,
            },
        });
        placement
    }
}

/// The fewest unpaired electrons a set of atoms with this charge can have: none if its
/// electrons are even in number, one if they are odd.
fn fewest_unpaired(elements: &[Element], charge: i64) -> i64 {
    electron_count(elements, charge).rem_euclid(2)
}

/// The number in an id made of an element's symbol and a number: 7 for `H7` and `H`.
fn number_in_id(id: &str, symbol: &str) -> Option<u64> {
    id.strip_prefix(symbol)?.parse().ok()
}

/// Whether a name is taken in the world, by an atom (one that left included) or a fragment.
/// A name that differs from one of theirs only by case is taken too.
fn name_is_taken(world: &World, name: &str) -> bool {
    world.name_like(name).is_some()
}

/// Ids for new atoms: the symbol of the element and the next number no atom of that element
/// has had in this world.
fn new_atom_ids(world: &World, elements: &[Element]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for element in elements {
        let symbol = element.symbol();
        let highest = world
            .atoms
            .iter()
            .map(|atom| atom.id.as_str())
            .chain(ids.iter().map(String::as_str))
            .filter_map(|id| number_in_id(id, symbol))
            .max()
            .unwrap_or(0);
        let mut number = highest + 1;
        while name_is_taken(world, &format!("{symbol}{number}")) {
            number += 1;
        }
        ids.push(format!("{symbol}{number}"));
    }
    ids
}

/// A name for a new fragment that nothing in the world has: the name of the molecule, or its
/// formula in small letters, with a number: `nh3_1`, then `nh3_2`.
///
/// The number is always there. A formula alone would be an atom's name but for its case
/// (`h2` beside the atom `H2`), and a name that is sometimes numbered is harder to foresee
/// than one that always is.
fn free_fragment_name(world: &World, molecule: &Molecule, new_ids: &[String]) -> String {
    let given = molecule.name.as_deref().filter(|name| is_valid_name(name));
    let base = match given {
        Some(name) => name.to_string(),
        None => {
            let atoms: Vec<Atom> = molecule
                .elements
                .iter()
                .map(|element| Atom {
                    id: String::new(),
                    element: *element,
                    gone: false,
                })
                .collect();
            let everyone: Vec<usize> = (0..atoms.len()).collect();
            formula(&atoms, &everyone).to_lowercase()
        }
    };
    let is_free = |name: &str| {
        let is_a_new_atom = new_ids.iter().any(|id| id.eq_ignore_ascii_case(name));
        !name_is_taken(world, name) && !is_a_new_atom
    };

    let mut number = 1;
    loop {
        let name = format!("{base}_{number}");
        if is_free(&name) {
            return name;
        }
        number += 1;
    }
}

/// The direction to push in so as to pass `impact` from the other's centre. Lengths are in
/// bohr.
///
/// `side` says which way to miss; without it the aim is off towards +z, or towards +x if the
/// line of the centres is along z.
fn aim_off_centre(head_on: Vec3, distance: f64, impact: f64, side: Option<Vec3>) -> Result<Vec3> {
    require_of_the_world(impact < distance, || {
        format!(
            "push: the impact, {:.3} A, is not less than the distance between the two, {:.3} A",
            bohr_to_angstrom(impact),
            bohr_to_angstrom(distance)
        )
    })?;

    let lies_on_the_line =
        |reference: Vec3| length(cross(reference, head_on)) < 1e-6 * length(reference);
    let reference = match side {
        Some(side) => {
            require(!lies_on_the_line(side), || {
                "push: \"side\" lies on the line of the centres".into()
            })?;
            side
        }
        None if lies_on_the_line([0.0, 0.0, 1.0]) => [1.0, 0.0, 0.0],
        None => [0.0, 0.0, 1.0],
    };
    let sideways = unit(subtract(reference, scale(head_on, dot(reference, head_on))));
    let angle = (impact / distance).asin();
    Ok(add(
        scale(head_on, angle.cos()),
        scale(sideways, angle.sin()),
    ))
}

/// New positions and velocities for a molecule, in the order of its atoms.
struct LaidBack {
    positions: Vec<Vec3>,
    velocities: Vec<Vec3>,
}

/// Lays a shaken molecule back onto the place it has in the world: its centre of mass onto
/// the old one, turned to overlay the old geometry as well as it can (mass-weighted). The
/// velocities turn with it.
fn lay_back_onto(world: &World, atoms: &[usize], shaken: &World) -> LaidBack {
    let masses: Vec<f64> = atoms
        .iter()
        .map(|&atom| world.atoms[atom].element.mass())
        .collect();
    let total_mass: f64 = masses.iter().sum();
    let centre_of = |positions: &[Vec3]| -> Vec3 {
        positions
            .iter()
            .zip(&masses)
            .fold(ZERO, |centre, (position, mass)| {
                add(centre, scale(*position, mass / total_mass))
            })
    };

    let old_positions: Vec<Vec3> = atoms.iter().map(|&atom| world.positions[atom]).collect();
    let old_centre = centre_of(&old_positions);
    let new_centre = centre_of(&shaken.positions);
    let old_about_centre: Vec<Vec3> = old_positions
        .iter()
        .map(|p| subtract(*p, old_centre))
        .collect();
    let new_about_centre: Vec<Vec3> = shaken
        .positions
        .iter()
        .map(|p| subtract(*p, new_centre))
        .collect();
    let rotation = best_rotation(&new_about_centre, &old_about_centre, &masses);

    LaidBack {
        positions: new_about_centre
            .iter()
            .map(|position| add(old_centre, apply_matrix(&rotation, *position)))
            .collect(),
        velocities: shaken
            .velocities
            .iter()
            .map(|velocity| apply_matrix(&rotation, *velocity))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calculator::{Calculator, Computed, Failure, Request};
    use crate::integrate::tests::Springs;
    use crate::quantity::written::{angstrom, fs, kcal_mol, kelvin};
    use crate::query::{ask, Query};
    use crate::select::tests::ammonia_and_borane;
    use serde_json::{json, Value};

    fn calculators() -> Calculators {
        Calculators::from_factory(|| Box::new(Springs::new()))
    }

    fn act(world: &mut World, action: Value) -> Result<Outcome> {
        let action = Action::from_json(&action)?;
        perform(world, &mut calculators(), &action, true)
    }

    fn measure(world: &mut World, query: Value) -> f64 {
        let query = Query::from_json(&query).unwrap();
        let answer = ask(world, None, &mut calculators(), &query)
            .unwrap()
            .written();
        answer["amount"].as_f64().unwrap()
    }

    fn report_of(outcome: &Outcome) -> Value {
        serde_json::to_value(outcome.report.as_ref().unwrap()).unwrap()
    }

    #[test]
    fn place_puts_the_anchor_at_a_distance_along_an_axis() {
        let mut world = ammonia_and_borane();
        let outcome = act(
            &mut world,
            json!({
                "action": "place", "what": "bh3", "anchor": "B1",
                "at": { "from": "N1", "along": { "lone_pair_of": "nh3" }, "distance": angstrom(2.5) }
            }),
        )
        .unwrap();
        assert!(
            (measure(
                &mut world,
                json!({ "query": "distance", "from": "N1", "to": "B1" })
            ) - 2.5)
                .abs()
                < 1e-9
        );
        assert_eq!(outcome.resolved.len(), 1);
        assert_eq!(outcome.resolved[0].name(), "translate");
        let report = report_of(&outcome);
        assert_eq!(report["contacts"].as_array().unwrap().len(), 3);
        assert_eq!(report["bonds_changed"], json!([]));
        assert!(report["interaction"]["energy"]["amount"].is_number());
    }

    #[test]
    fn place_follows_a_direction_from_one_atom_to_another() {
        let mut world = ammonia_and_borane();
        // 4 Å from the nitrogen, on the side away from the boron.
        act(
            &mut world,
            json!({
                "action": "place", "what": "bh3", "anchor": "B1",
                "at": {
                    "from": "N1", "along": { "from": "B1", "to": "N1" }, "distance": angstrom(4)
                }
            }),
        )
        .unwrap();
        assert!(
            (measure(
                &mut world,
                json!({ "query": "distance", "from": "N1", "to": "B1" })
            ) - 4.0)
                .abs()
                < 1e-9
        );
        assert!(
            world.positions[4][0] < 0.0,
            "the boron is now at negative x"
        );
    }

    /// Borane put 1.66 Å from the nitrogen, where the two bond.
    fn place_borane_at_bonding_distance(may_bond: bool) -> Value {
        json!({
            "action": "place", "what": "bh3", "anchor": "B1", "may_bond": may_bond,
            "at": { "from": "N1", "along": { "lone_pair_of": "nh3" }, "distance": angstrom(1.66) }
        })
    }

    #[test]
    fn placing_within_bonding_distance_is_refused_unless_the_bond_is_meant() {
        let mut world = ammonia_and_borane();
        let before = world.positions.clone();
        let error = act(&mut world, place_borane_at_bonding_distance(false)).unwrap_err();
        assert_eq!(
            error.message,
            "place: this would bond N1-B1 (1.66 A apart; they bond below 1.86 A). Put them \
             further apart, or add \"may_bond\": true if the bond is meant"
        );
        assert_eq!(world.positions, before, "nothing was moved");

        let outcome = act(&mut world, place_borane_at_bonding_distance(true)).unwrap();
        assert_eq!(
            report_of(&outcome)["bonds_changed"],
            json!([{ "type": "bond-formed", "atoms": ["N1", "B1"] }])
        );
    }

    #[test]
    fn an_atom_added_on_top_of_another_is_refused() {
        let mut world = ammonia_and_borane();
        // 0.3 Å from the boron.
        let mut on_top = hydrogen_atom_at(0.0);
        on_top["center"]["amount"] = json!([3.2, 0.3, 0.0]);
        let error = act(&mut world, on_top).unwrap_err();
        assert!(
            error.message.starts_with("add: this would bond"),
            "{}",
            error.message
        );
        assert!(error.message.contains("B1-H7"), "{}", error.message);
        assert_eq!(world.atom_count(), 8, "nothing was added");
    }

    #[test]
    fn a_stretched_bond_survives_an_action_elsewhere() {
        let mut world = ammonia_and_borane();
        // The N1-H1 bond is 1.01 Å. Stretch it to 1.4 Å: beyond where it would be judged a
        // bond afresh (1.34 Å), within where a bond holds (1.49 Å).
        let stretched = world.positions[0][0] - 1.4 / 0.529177210903;
        Reading::of(&mut world);
        world.positions[1] = [stretched, 0.0, 0.0];
        world.judge_bonds_again(&[]);
        assert!(world.bonds().has(0, 1));

        // Moving the borane away does not make the engine forget that bond.
        act(
            &mut world,
            json!({ "action": "place", "what": "bh3", "at": angstrom([8, 0, 0]) }),
        )
        .unwrap();
        assert!(world.bonds().has(0, 1));
    }

    #[test]
    fn a_turn_keeps_the_point_its_axis_starts_from_and_moves_the_other_atoms() {
        // Two turns to aim two molecules at each other: the lone pair of ammonia at borane,
        // then the normal of borane at the nitrogen. The second turns borane about its
        // middle, which in a borane that is not quite symmetric is not the boron.
        let lone_pair = json!({ "lone_pair_of": "nh3" });
        let angle_to = |world: &mut World, target: &str| {
            let query = json!({ "query": "axis_angle", "axis": lone_pair, "to": target });
            measure(world, query)
        };
        let aim_borane = json!({
            "action": "orient", "what": "bh3", "axis": { "normal_of": "bh3" }, "toward": "N1",
            "may_bond": true
        });
        let aim_ammonia_at = |target: &str| {
            json!({
                "action": "orient", "what": "nh3", "axis": lone_pair, "toward": target,
                "may_bond": true
            })
        };
        // One hydrogen pulled out, as a vibration does: the middle of borane is then beside
        // the boron. And borane tilted, so that the second turn has something to do.
        let stretch = json!({
            "action": "translate", "atoms": ["H4"],
            "by": { "unit": "bohr", "amount": [0.0, 0.5, 0.2] }
        });
        let tilt = json!({
            "action": "rotate", "atoms": ["B1", "H4", "H5", "H6"],
            "center": { "unit": "bohr", "amount": [6.0, 0.3, 0.1] },
            "axis": [0.0, 0.0, 1.0], "angle": { "unit": "deg", "amount": 25 }
        });

        // Aimed at the boron: the second turn moves the boron, and the aim is a little off.
        let mut at_the_atom = ammonia_and_borane();
        act(&mut at_the_atom, stretch.clone()).unwrap();
        act(&mut at_the_atom, tilt.clone()).unwrap();
        let nitrogen_before = at_the_atom.positions[0];
        act(&mut at_the_atom, aim_ammonia_at("B1")).unwrap();
        assert_eq!(
            at_the_atom.positions[0], nitrogen_before,
            "the lone pair starts at the nitrogen, which stays"
        );
        assert!(angle_to(&mut at_the_atom, "B1") < 1e-4);
        let boron_before = at_the_atom.positions[4];
        act(&mut at_the_atom, aim_borane.clone()).unwrap();
        assert_ne!(at_the_atom.positions[4], boron_before, "the boron moved");
        let off = angle_to(&mut at_the_atom, "B1");
        assert!(off > 0.05 && off < 5.0, "{off} deg off the boron");

        // Aimed at borane as a whole: its middle stays through the second turn, and so does
        // the aim.
        let mut at_the_whole = ammonia_and_borane();
        act(&mut at_the_whole, stretch).unwrap();
        act(&mut at_the_whole, tilt).unwrap();
        act(&mut at_the_whole, aim_ammonia_at("bh3")).unwrap();
        act(&mut at_the_whole, aim_borane).unwrap();
        let off = angle_to(&mut at_the_whole, "bh3");
        assert!(off < 1e-4, "{off} deg off the middle of borane");
    }

    #[test]
    fn orient_turns_an_axis_onto_a_point() {
        let mut world = ammonia_and_borane();
        let outcome = act(
            &mut world,
            json!({
                "action": "orient", "what": "nh3", "axis": { "from": "N1", "to": "H1" }, "toward": "B1"
            }),
        )
        .unwrap();
        assert!(
            measure(
                &mut world,
                json!({ "query": "angle", "from": "H1", "at": "N1", "to": "B1" })
            ) < 1e-6
        );
        assert_eq!(outcome.resolved[0].name(), "rotate");
        assert!(
            report_of(&outcome)["axis_to_target"]["amount"]
                .as_f64()
                .unwrap()
                < 1e-6
        );
    }

    #[test]
    fn a_failure_halfway_puts_the_world_back() {
        let mut world = ammonia_and_borane();
        let before = world.positions.clone();
        // The turn itself is fine; then the roll finds three atoms where it needs one.
        let error = act(
            &mut world,
            json!({
                "action": "orient", "what": "nh3", "axis": { "from": "N1", "to": "H1" }, "toward": "B1",
                "roll": { "atom": { "bonded_to": "N1", "element": "H" }, "toward": "B1" }
            }),
        )
        .unwrap_err();
        assert!(error.message.contains("ambiguous"), "{}", error.message);
        assert_eq!(error.candidates, ["H1", "H2", "H3"]);
        assert_eq!(world.positions, before);
    }

    #[test]
    fn push_sends_atoms_at_a_target_that_is_left_as_it_was() {
        let mut world = ammonia_and_borane();
        // The borane drifts, and the ammonia vibrates: one of its hydrogens moves.
        for atom in 4..8 {
            world.velocities[atom] = [0.0, 2e-4, 0.0];
        }
        world.velocities[1] = [0.0, 0.0, 3e-4];
        let before = world.velocities.clone();

        let outcome = act(
            &mut world,
            json!({
                "action": "push", "what": "nh3", "toward": "bh3",
                "energy": kcal_mol(5), "impact": angstrom(0.5), "side": "H4"
            }),
        )
        .unwrap();

        // The energy is that of the motion relative to the target, however the target moves.
        let found = &report_of(&outcome)["collision"];
        assert!((found["kinetic"]["amount"].as_f64().unwrap() - 5.0).abs() < 1e-9);
        assert!((found["impact"]["amount"].as_f64().unwrap() - 0.5).abs() < 1e-9);
        assert!(found["closing_speed"]["amount"].as_f64().unwrap() > 0.0);

        assert_eq!(
            world.velocities[4..],
            before[4..],
            "the target knows nothing"
        );
        let Some(ResolvedAction::SetState { atoms, .. }) = outcome.resolved.first() else {
            panic!("push resolves to set_state");
        };
        assert_eq!(
            atoms,
            &["N1", "H1", "H2", "H3"],
            "only the pushed atoms are set"
        );

        // The motion inside the pushed atoms is kept: all of them changed by the same.
        let change_of = |atom: usize| subtract(world.velocities[atom], before[atom]);
        for atom in 1..4 {
            assert!(distance(change_of(atom), change_of(0)) < 1e-15);
        }
    }

    #[test]
    fn push_with_no_energy_makes_the_atoms_move_with_the_target() {
        let mut world = ammonia_and_borane();
        act(
            &mut world,
            json!({ "action": "thermalize", "temperature": kelvin(300), "seed": 7 }),
        )
        .unwrap();
        let outcome = act(
            &mut world,
            json!({
                "action": "push", "what": "nh3", "toward": "bh3", "energy": kcal_mol(0)
            }),
        )
        .unwrap();
        let kinetic = report_of(&outcome)["collision"]["kinetic"]["amount"]
            .as_f64()
            .unwrap();
        assert!(kinetic < 1e-12, "{kinetic} kcal/mol is left");
    }

    #[test]
    fn thermalize_gives_the_same_velocities_from_the_same_seed() {
        let mut world = ammonia_and_borane();
        let outcome = act(
            &mut world,
            json!({ "action": "thermalize", "temperature": kelvin(300), "seed": 3 }),
        )
        .unwrap();
        let first = world.velocities.clone();
        act(
            &mut world,
            json!({ "action": "thermalize", "temperature": kelvin(300), "seed": 3 }),
        )
        .unwrap();
        assert_eq!(world.velocities, first);
        assert!(
            (report_of(&outcome)["temperature"]["amount"]
                .as_f64()
                .unwrap()
                - 300.0)
                .abs()
                < 1e-9
        );
    }

    #[test]
    fn add_and_remove_change_the_atoms_of_the_world() {
        let mut world = ammonia_and_borane();
        let water = json!({
            "charge": 0,
            "elements": ["O", "H", "H"],
            "positions": angstrom([[0.0, 0.0, 0.0], [0.76, 0.59, 0.0], [-0.76, 0.59, 0.0]])
        });
        let outcome = act(
            &mut world,
            json!({
                "action": "add", "molecule": water, "as": "h2o", "center": angstrom([0, 6, 0])
            }),
        )
        .unwrap();
        assert_eq!(world.atom_count(), 11);
        let report = report_of(&outcome);
        assert_eq!(report["fragment"], json!("h2o"));
        assert_eq!(report["atoms"], json!(["O1", "H7", "H8"]));
        let centre = measure(
            &mut world,
            json!({ "query": "distance", "from": "h2o", "to": angstrom([0, 6, 0]) }),
        );
        assert!(
            centre < 1e-9,
            "the centroid is {centre} A from where it was put"
        );

        let removed = act(
            &mut world,
            json!({ "action": "remove", "what": "h2o", "charge": 0 }),
        )
        .unwrap();
        assert_eq!(report_of(&removed)["removed"], json!(["O1", "H7", "H8"]));
        assert_eq!(world.present_count(), 8);
        assert_eq!(world.atom_count(), 11, "the water is still listed, as gone");

        // What is gone is not found by what it was, and is named as gone by its id.
        let nothing = act(
            &mut world,
            json!({ "action": "thermalize", "what": "h2o", "temperature": kelvin(300), "seed": 1 }),
        )
        .unwrap_err();
        assert_eq!(nothing.message, "thermalize: \"h2o\" matches no atom");
        let gone = act(
            &mut world,
            json!({ "action": "thermalize", "what": "O1", "temperature": kelvin(300), "seed": 1 }),
        )
        .unwrap_err();
        assert_eq!(gone.message, "thermalize: atom O1 has left the world");
    }

    /// A lone proton, for adding a charge to a world.
    fn add_a_proton(extra: Value) -> Value {
        let mut action = json!({
            "action": "add", "center": angstrom([0, 9, 0]),
            "molecule": { "charge": 1, "elements": ["H"],
            "positions": angstrom([[0, 0, 0]]) }
        });
        for (key, value) in extra.as_object().unwrap() {
            action[key] = value.clone();
        }
        action
    }

    fn hydrogen_atom_at(y: f64) -> Value {
        json!({
            "action": "add", "center": angstrom([0.0, y, 0.0]),
            "molecule": { "charge": 0, "elements": ["H"],
            "positions": angstrom([[0, 0, 0]]) }
        })
    }

    #[test]
    fn the_engine_names_new_atoms_and_fragments() {
        let mut world = ammonia_and_borane();
        let first = report_of(&act(&mut world, hydrogen_atom_at(9.0)).unwrap());
        assert_eq!(first["atoms"], json!(["H7"]), "the world has H1 to H6");
        assert_eq!(
            first["fragment"],
            json!("h_1"),
            "the formula in small letters, with a number"
        );

        let second = report_of(&act(&mut world, hydrogen_atom_at(12.0)).unwrap());
        assert_eq!(second["atoms"], json!(["H8"]));
        assert_eq!(second["fragment"], json!("h_2"));

        // A name is given once: an atom that left keeps its own.
        act(
            &mut world,
            json!({ "action": "remove", "what": "H8", "charge": 0 }),
        )
        .unwrap();
        let third = report_of(&act(&mut world, hydrogen_atom_at(12.0)).unwrap());
        assert_eq!(third["atoms"], json!(["H9"]));

        let mut named = hydrogen_atom_at(15.0);
        named["molecule"]["name"] = json!("radical");
        let fourth = report_of(&act(&mut world, named).unwrap());
        assert_eq!(
            fourth["fragment"],
            json!("radical_1"),
            "the molecule's own name"
        );

        let mut ids_given = hydrogen_atom_at(18.0);
        ids_given["ids"] = json!(["H1"]);
        let error = act(&mut world, ids_given).unwrap_err();
        assert!(
            error.message.contains("unknown field `ids`"),
            "{}",
            error.message
        );
    }

    #[test]
    fn the_spin_follows_what_is_added_and_removed_and_set_says_otherwise() {
        let mut world = ammonia_and_borane();
        assert_eq!(world.unpaired, 0);
        act(&mut world, hydrogen_atom_at(9.0)).unwrap();
        assert_eq!(
            world.unpaired, 1,
            "a hydrogen atom brings one unpaired electron"
        );
        act(&mut world, hydrogen_atom_at(12.0)).unwrap();
        assert_eq!(
            world.unpaired, 2,
            "a second one makes two, until told otherwise"
        );

        // Neither action says the spin of the world: where two of the three pair up, `set`
        // says so. The report of `add` says what the world has, so there is no guessing.
        let outcome = act(&mut world, hydrogen_atom_at(15.0)).unwrap();
        assert_eq!(report_of(&outcome)["world_unpaired"], json!(3));
        let with_spin = hydrogen_atom_at(18.0);
        let mut with_spin = with_spin;
        with_spin["world_unpaired"] = json!(1);
        let refused = act(&mut world, with_spin).unwrap_err().message;
        assert!(
            refused.starts_with("add: unknown field `world_unpaired`"),
            "{refused}"
        );
        act(&mut world, json!({ "action": "set", "world_unpaired": 1 })).unwrap();
        assert_eq!(world.unpaired, 1);

        act(
            &mut world,
            json!({ "action": "remove", "what": "H9", "charge": 0 }),
        )
        .unwrap();
        assert_eq!(
            world.unpaired, 0,
            "what leaves takes its unpaired electron along"
        );
    }

    #[test]
    fn what_leaves_takes_the_unpaired_electrons_the_action_says() {
        // Ammonia and borane, each with an even number of electrons, and the world said to
        // have two unpaired electrons.
        let mut world = ammonia_and_borane();
        act(&mut world, json!({ "action": "set", "world_unpaired": 2 })).unwrap();
        let first_molecule = json!("bh3");

        // Not said, a molecule with an even number of electrons takes none along.
        let mut not_said = world.clone();
        let removed = json!({ "action": "remove", "what": first_molecule, "charge": 0 });
        act(&mut not_said, removed).unwrap();
        assert_eq!(not_said.unpaired, 2);

        // Said, it takes them, and the world keeps the rest.
        let mut said = world.clone();
        let removed =
            json!({ "action": "remove", "what": first_molecule, "charge": 0, "unpaired": 2 });
        let outcome = act(&mut said, removed).unwrap();
        assert_eq!(said.unpaired, 0);
        assert_eq!(report_of(&outcome)["world_unpaired"], json!(0));

        // A number the leaving atoms cannot have is refused, and nothing changes.
        for impossible in [1, 8, -1] {
            let removed = json!({
                "action": "remove", "what": first_molecule, "charge": 0, "unpaired": impossible
            });
            let refused = act(&mut world, removed).unwrap_err();
            assert!(
                refused.message.starts_with("remove: the atoms that leave"),
                "{}",
                refused.message
            );
            assert_eq!(world.unpaired, 2);
        }
    }

    #[test]
    fn adding_a_charged_molecule_changes_the_charge_of_the_world_by_its_charge() {
        let mut world = ammonia_and_borane();
        let outcome = act(&mut world, add_a_proton(json!({}))).unwrap();
        assert_eq!(world.charge, 1);
        act(
            &mut world,
            add_a_proton(json!({ "center": angstrom([0, 12, 0]) })),
        )
        .unwrap();
        assert_eq!(world.charge, 2, "each one adds its own");

        // What goes into the journal says the charge of the world outright.
        assert_eq!(outcome.resolved[0].to_json()["world_charge"], json!(1));
    }

    #[test]
    fn the_charge_of_the_world_is_not_for_add_to_say() {
        let mut world = ammonia_and_borane();
        let error = act(&mut world, add_a_proton(json!({ "world_charge": 0 }))).unwrap_err();
        assert!(error.message.contains("world_charge"), "{}", error.message);
        assert_eq!(world.charge, 0);

        let mut no_charge = add_a_proton(json!({}));
        no_charge["molecule"]
            .as_object_mut()
            .unwrap()
            .remove("charge");
        let error = act(&mut world, no_charge).unwrap_err();
        assert!(
            error.message.contains("missing field `charge`"),
            "{}",
            error.message
        );
    }

    #[test]
    fn removing_atoms_takes_their_charge_out_of_the_world() {
        let mut world = ammonia_and_borane();
        act(&mut world, add_a_proton(json!({}))).unwrap();
        assert_eq!(world.charge, 1);

        let outcome = act(
            &mut world,
            json!({ "action": "remove", "what": "H7", "charge": 1 }),
        )
        .unwrap();
        assert_eq!(world.charge, 0);
        assert_eq!(outcome.resolved[0].to_json()["world_charge"], json!(0));

        // Taking a neutral hydrogen atom out leaves the charge and changes the spin.
        act(
            &mut world,
            json!({ "action": "remove", "what": "H6", "charge": 0 }),
        )
        .unwrap();
        assert_eq!((world.charge, world.unpaired), (0, 1));
    }

    #[test]
    fn taking_atoms_out_breaks_no_bonds_of_those_that_stay() {
        let mut world = ammonia_and_borane();
        let outcome = act(
            &mut world,
            json!({ "action": "remove", "what": "H3", "charge": 0 }),
        )
        .unwrap();
        assert_eq!(outcome.resolved[0].name(), "remove_atoms");
        assert_eq!(measure(&mut world, json!({ "query": "temperature" })), 0.0);

        let reading = Reading::of(&mut world);
        assert!(reading.bonds.has(0, 1) && reading.bonds.has(0, 2));
        assert!(!reading.bonds.has(0, 3), "the atom that left has no bonds");
        assert_eq!(reading.pieces.list.len(), 2);
    }

    #[test]
    fn shake_is_told_the_charges_of_its_molecules() {
        let shake = |extra: Value| {
            let mut action = json!({
                "action": "shake", "molecules": ["nh3", "bh3"],
                "temperature": kelvin(300), "duration": fs(5), "seed": 1
            });
            for (key, value) in extra.as_object().unwrap() {
                action[key] = value.clone();
            }
            act(&mut ammonia_and_borane(), action)
        };
        assert!(
            shake(json!({})).is_ok(),
            "neutral with the lowest spin when not told"
        );
        assert!(shake(json!({ "charges": [1, -1], "unpaired": [1, 1] })).is_ok());

        let wrong_count = shake(json!({ "charges": [1] })).unwrap_err();
        assert!(wrong_count
            .message
            .contains("one number for each molecule: 2"));
        let wrong_spin = shake(json!({ "charges": [0, 0], "unpaired": [1, 0] })).unwrap_err();
        assert!(
            wrong_spin.message.contains("shake: a molecule on its own"),
            "{}",
            wrong_spin.message
        );
    }

    #[test]
    fn shake_changes_the_inner_geometry_and_keeps_the_arrangement() {
        let mut world = ammonia_and_borane();
        let bond_before = measure(
            &mut world,
            json!({ "query": "distance", "from": "N1", "to": "H1" }),
        );
        let centre_before = measure(
            &mut world,
            json!({ "query": "distance", "from": "nh3", "to": "bh3" }),
        );
        let outcome = act(
            &mut world,
            json!({
                "action": "shake", "molecules": ["nh3", "bh3"],
            "temperature": kelvin(300), "duration": fs(50), "seed": 1
            }),
        )
        .unwrap();
        assert_eq!(
            report_of(&outcome)["shaken"],
            json!([
                { "molecule": "nh3", "charge": 0, "unpaired": 0 },
                { "molecule": "bh3", "charge": 0, "unpaired": 0 }
            ])
        );
        assert_eq!(outcome.resolved[0].name(), "set_state");

        let bond_after = measure(
            &mut world,
            json!({ "query": "distance", "from": "N1", "to": "H1" }),
        );
        assert!(bond_after != bond_before);
        // The centroids move only as far as the inner geometry changed.
        let centre_after = measure(
            &mut world,
            json!({ "query": "distance", "from": "nh3", "to": "bh3" }),
        );
        assert!((centre_after - centre_before).abs() < 0.2);

        let mut again = ammonia_and_borane();
        let the_same_shake = json!({
            "action": "shake", "molecules": ["nh3", "bh3"],
            "temperature": kelvin(300), "duration": fs(50), "seed": 1
        });
        act(&mut again, the_same_shake).unwrap();
        assert_eq!(
            again.positions, world.positions,
            "the same seed gives the same geometry"
        );
    }

    #[test]
    fn the_anchor_of_place_is_a_point_of_what_is_moved() {
        let mut world = ammonia_and_borane();
        let before = world.positions.clone();
        let anchored_elsewhere = json!({
            "action": "place", "what": "bh3", "anchor": "N1",
            "at": { "from": "H1", "distance": angstrom(4) }
        });
        let error = act(&mut world, anchored_elsewhere).unwrap_err();
        assert_eq!(
            error.message,
            "place: the anchor has N1, which is not among the atoms being moved"
        );
        assert_eq!(world.positions, before);
    }

    #[test]
    fn shake_takes_a_list_of_molecules_and_says_what_it_did_not_shake() {
        let mut world = ammonia_and_borane();
        let shake = |molecules: Value| {
            json!({
                "action": "shake", "molecules": molecules,
                "temperature": kelvin(300), "duration": fs(5), "seed": 1
            })
        };

        // Two atoms, each an item: two molecules of one atom, and there is nothing to shake
        // in either. That is said, not passed over.
        let outcome = act(&mut world, shake(json!(["H1", "H2"]))).unwrap();
        let report = report_of(&outcome);
        assert_eq!(report["shaken"], json!([]));
        let notes = report["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 2);
        assert!(
            notes[0].as_str().unwrap().starts_with("H1 is one atom"),
            "{report}"
        );
        assert!(outcome.resolved.is_empty());

        // A list inside the list is one molecule made of those atoms.
        let outcome = act(&mut world, shake(json!([["N1", "H1", "H2", "H3"]]))).unwrap();
        assert_eq!(report_of(&outcome)["shaken"].as_array().unwrap().len(), 1);

        let not_a_list = act(&mut world, shake(json!("nh3"))).unwrap_err().message;
        assert!(
            not_a_list.starts_with("shake: molecules is a list with one item for each molecule"),
            "{not_a_list}"
        );
        let mut old_field = shake(json!(["nh3"]));
        old_field["what"] = json!("nh3");
        let message = act(&mut world, old_field).unwrap_err().message;
        assert!(
            message.starts_with("shake: unknown field `what`"),
            "{message}"
        );
    }

    /// Springs for the forces, with a charge of +0.9 on every boron.
    struct ChargedBoron {
        springs: Springs,
    }

    impl Calculator for ChargedBoron {
        fn compute(&mut self, request: &Request) -> std::result::Result<Computed, Failure> {
            let mut computed = self.springs.compute(request)?;
            for (charge, &atomic_number) in computed.charges.iter_mut().zip(&request.atomic_numbers)
            {
                if atomic_number == 5 {
                    *charge = 0.9;
                }
            }
            Ok(computed)
        }
    }

    #[test]
    fn shake_takes_the_charges_the_molecules_have_in_the_world_unless_told() {
        let mut calculators = Calculators::from_factory(|| {
            Box::new(ChargedBoron {
                springs: Springs::new(),
            })
        });
        let shake = |charges: Option<Value>| {
            let mut shake = json!({
                "action": "shake", "molecules": ["nh3", "bh3"],
                "temperature": kelvin(300), "duration": fs(5), "seed": 1
            });
            if let Some(charges) = charges {
                shake["charges"] = charges;
            }
            Action::from_json(&shake).unwrap()
        };
        let charged_world = || {
            let mut world = ammonia_and_borane();
            world.charge = 1;
            world.unpaired = 1;
            world
        };

        // The world is a cation, and the charge sits on the borane.
        let mut world = charged_world();
        let outcome = perform(&mut world, &mut calculators, &shake(None), true).unwrap();
        assert_eq!(
            report_of(&outcome)["shaken"],
            json!([
                { "molecule": "nh3", "charge": 0, "unpaired": 0 },
                { "molecule": "bh3", "charge": 1, "unpaired": 1 }
            ])
        );

        // Told otherwise, it is as told.
        let mut world = charged_world();
        let told = shake(Some(json!([1, 0])));
        let outcome = perform(&mut world, &mut calculators, &told, true).unwrap();
        assert_eq!(report_of(&outcome)["shaken"][0]["charge"], json!(1));
    }
}
