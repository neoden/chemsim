//! The resolved form of actions, and the only place where the world changes.
//!
//! A resolved action names its atoms by id and gives every amount outright. Applying one
//! needs no reading of the world: it either fits the world as it is and changes it, or it is
//! refused and the world stays as it was.
//!
//! The engine writes resolved actions in the units it computes in (bohr, radians, atomic
//! units of velocity), so that a journal replays to the bit.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::calculator::Settings;
use crate::error::{require, Error, Result};
use crate::fields::Fields;
use crate::model::{Thermostat, ThermostatKind, Wall};
use crate::quantity::{Angle, Duration, Length, Stiffness, Temperature, Velocity};
use crate::shape::{Described, Field, Kind};
use crate::units::Element;
use crate::vector::{add, rotate_about_axis, subtract, Vec3};
use crate::world::{check_names, check_spin, is_valid_name, Atom, Fragment, World};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum ResolvedAction {
    /// New atoms, as one fragment. Written `add_atoms`: `add` is the action that brings a
    /// molecule, and no action is written in two forms.
    #[serde(rename = "add_atoms")]
    Add {
        #[serde(rename = "as")]
        fragment_name: String,
        atoms: Vec<ResolvedAtom>,
        /// Where the atoms are: one position for each, in the order of `atoms`.
        positions: Length<Vec<Vec3>>,
        world_charge: i64,
        world_unpaired: i64,
    },
    /// Atoms taken out of the world. They stay in its list, as gone. Written `remove_atoms`.
    #[serde(rename = "remove_atoms")]
    Remove {
        atoms: Vec<String>,
        world_charge: i64,
        world_unpaired: i64,
    },
    /// Atoms shifted by a vector.
    Translate {
        atoms: Vec<String>,
        by: Length<Vec3>,
    },
    /// Atoms turned about a point. Their velocities turn with them.
    Rotate {
        atoms: Vec<String>,
        center: Length<Vec3>,
        /// The direction of the axis to turn about: a vector of length one.
        axis: Vec3,
        angle: Angle,
    },
    /// New positions and/or velocities of atoms: one for each, in the order of `atoms`.
    SetState {
        atoms: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        positions: Option<Length<Vec<Vec3>>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        velocities: Option<Velocity<Vec<Vec3>>>,
    },
    /// Fields of the model, or the charge and spin of the world.
    Set(ModelPatch),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedAtom {
    pub id: String,
    pub element: Element,
}

const WORLD_CHARGE_ABOUT: &str = "the charge of the whole world after the action";
const WORLD_UNPAIRED_ABOUT: &str = "the unpaired electrons of the whole world after the action";
const ATOMS_ABOUT: &str = "the ids of the atoms it is done to";

const RESOLVED_ATOM: &[Field] = &[
    Field::required("id", Kind::Text, "the id the atom has"),
    Field::required("element", Kind::Element, "its element"),
];

/// The resolved actions that are written only by the engine, each with its fields: what a
/// journal has, and the setup of a journal. (`set` is written the same resolved or not.)
pub const RESOLVED_ACTIONS: &[(&str, &[Field])] = &[
    (
        "add_atoms",
        &[
            Field::required("as", Kind::Text, "the name of the fragment the atoms make"),
            Field::required(
                "atoms",
                Kind::List(&Kind::Object(RESOLVED_ATOM)),
                "the new atoms",
            ),
            Field::required(
                "positions",
                <Length<Vec<Vec3>>>::KIND,
                "where they are, one position for each",
            ),
            Field::required("world_charge", Kind::Integer, WORLD_CHARGE_ABOUT),
            Field::required("world_unpaired", Kind::Integer, WORLD_UNPAIRED_ABOUT),
        ],
    ),
    (
        "remove_atoms",
        &[
            Field::required("atoms", Kind::List(&Kind::Text), ATOMS_ABOUT),
            Field::required("world_charge", Kind::Integer, WORLD_CHARGE_ABOUT),
            Field::required("world_unpaired", Kind::Integer, WORLD_UNPAIRED_ABOUT),
        ],
    ),
    (
        "translate",
        &[
            Field::required("atoms", Kind::List(&Kind::Text), ATOMS_ABOUT),
            Field::required("by", <Length<Vec3>>::KIND, "the shift"),
        ],
    ),
    (
        "rotate",
        &[
            Field::required("atoms", Kind::List(&Kind::Text), ATOMS_ABOUT),
            Field::required(
                "center",
                <Length<Vec3>>::KIND,
                "the point they are turned about",
            ),
            Field::required(
                "axis",
                Kind::ListOf(&Kind::Number, 3),
                "the direction of the axis to turn about: a vector of length one",
            ),
            Field::required("angle", <Angle>::KIND, "how far they are turned"),
        ],
    ),
    (
        "set_state",
        &[
            Field::required("atoms", Kind::List(&Kind::Text), ATOMS_ABOUT),
            Field::optional(
                "positions",
                <Length<Vec<Vec3>>>::KIND,
                "their new positions, one for each",
            ),
            Field::optional(
                "velocities",
                <Velocity<Vec<Vec3>>>::KIND,
                "their new velocities, one for each",
            ),
        ],
    ),
];

impl ResolvedAction {
    pub fn from_json(value: &Value) -> Result<ResolvedAction> {
        let op = value.get("action").and_then(Value::as_str).unwrap_or("?");
        let action: ResolvedAction = serde_json::from_value(value.clone())
            .map_err(|error| Error::action(format!("{op} (resolved): {error}")))?;
        Ok(action)
    }

    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).expect("a resolved action is plain data")
    }

    /// Whether the action makes the energy of the world and the forces on its atoms other
    /// than they were, so that what was computed for the world no longer holds.
    pub fn changes_the_energy(&self) -> bool {
        match self {
            ResolvedAction::Add { .. }
            | ResolvedAction::Remove { .. }
            | ResolvedAction::Translate { .. }
            | ResolvedAction::Rotate { .. } => true,
            // Velocities change how the atoms move, not what acts on them.
            ResolvedAction::SetState { positions, .. } => positions.is_some(),
            ResolvedAction::Set(patch) => patch.changes_the_energy(),
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            ResolvedAction::Add { .. } => "add_atoms",
            ResolvedAction::Remove { .. } => "remove_atoms",
            ResolvedAction::Translate { .. } => "translate",
            ResolvedAction::Rotate { .. } => "rotate",
            ResolvedAction::SetState { .. } => "set_state",
            ResolvedAction::Set(_) => "set",
        }
    }
}

/// Changes the world by one resolved action. If the action is refused, the caller must not
/// rely on the world: [`crate::action::perform`] puts it back.
pub fn apply_resolved(world: &mut World, action: &ResolvedAction) -> Result<()> {
    match action {
        ResolvedAction::Add {
            fragment_name,
            atoms,
            positions,
            world_charge,
            world_unpaired,
        } => apply_add(
            world,
            fragment_name,
            atoms,
            &positions.in_bohr(),
            *world_charge,
            *world_unpaired,
        ),
        ResolvedAction::Remove {
            atoms,
            world_charge,
            world_unpaired,
        } => apply_remove(world, atoms, *world_charge, *world_unpaired),
        ResolvedAction::Translate { atoms, by } => {
            let shift = by.in_bohr();
            for index in world.indices_of(atoms)? {
                world.positions[index] = add(world.positions[index], shift);
            }
            world.judge_bonds_again(&[]);
            Ok(())
        }
        ResolvedAction::Rotate {
            atoms,
            center,
            axis,
            angle,
        } => {
            let centre = center.in_bohr();
            let radians = angle.in_radians();
            for index in world.indices_of(atoms)? {
                let from_centre = subtract(world.positions[index], centre);
                let turned = rotate_about_axis(from_centre, *axis, radians);
                world.positions[index] = add(centre, turned);
                world.velocities[index] =
                    rotate_about_axis(world.velocities[index], *axis, radians);
            }
            world.judge_bonds_again(&[]);
            Ok(())
        }
        ResolvedAction::SetState {
            atoms,
            positions,
            velocities,
        } => {
            let positions = positions.as_ref().map(|positions| positions.in_bohr());
            let velocities = velocities
                .as_ref()
                .map(|velocities| velocities.in_atomic_units());
            apply_set_state(world, atoms, positions.as_deref(), velocities.as_deref())
        }
        ResolvedAction::Set(patch) => patch.apply(world),
    }
}

fn apply_add(
    world: &mut World,
    fragment_name: &str,
    new_atoms: &[ResolvedAtom],
    positions: &[Vec3],
    world_charge: i64,
    world_unpaired: i64,
) -> Result<()> {
    require(!new_atoms.is_empty(), || "add_atoms: no atoms".into())?;
    require(positions.len() == new_atoms.len(), || {
        format!(
            "add_atoms: positions has one entry for each of the {} atoms",
            new_atoms.len()
        )
    })?;
    require(positions.iter().flatten().all(|x| x.is_finite()), || {
        "add_atoms: every position is three numbers".into()
    })?;

    let mut ids_in_this_action: Vec<&str> = Vec::new();
    for atom in new_atoms {
        let id = atom.id.as_str();
        require(is_valid_name(id), || {
            format!("add_atoms: atom id {id:?} is not valid")
        })?;
        match world.index_of(id) {
            Some(index) if world.is_present(index) => {
                return Err(Error::action(format!("add_atoms: atom id {id} is in use")));
            }
            Some(_) => {
                return Err(Error::action(format!(
                    "add_atoms: atom id {id} belongs to an atom that has left the world: ids are \
                     not reused"
                )));
            }
            None => {}
        }
        if ids_in_this_action.contains(&id) {
            return Err(Error::action(format!(
                "add_atoms: atom id {id} is given twice"
            )));
        }
        ids_in_this_action.push(id);
    }

    let mut elements_after = world.present_elements();
    elements_after.extend(new_atoms.iter().map(|atom| atom.element));
    check_spin(
        &elements_after,
        world_charge,
        world_unpaired,
        "the world after add",
    )?;

    let fragment = Fragment {
        name: fragment_name.to_string(),
        atoms: new_atoms.iter().map(|atom| atom.id.clone()).collect(),
    };
    let mut atoms_after = world.atoms.clone();
    atoms_after.extend(new_atoms.iter().map(|atom| Atom {
        id: atom.id.clone(),
        element: atom.element,
        gone: false,
    }));
    let mut fragments_after = world.fragments.clone();
    fragments_after.push(fragment);
    // A name that is taken is a mistake of whoever chose it for this action.
    check_names(&atoms_after, &fragments_after).map_err(|error| Error::action(error.message))?;

    for position in positions {
        world.positions.push(*position);
        world.velocities.push([0.0, 0.0, 0.0]);
    }
    let first_new = world.atoms.len();
    world.atoms = atoms_after;
    world.fragments = fragments_after;
    world.charge = world_charge;
    world.unpaired = world_unpaired;
    let newcomers: Vec<usize> = (first_new..world.atoms.len()).collect();
    world.judge_bonds_again(&newcomers);
    Ok(())
}

fn apply_remove(
    world: &mut World,
    ids: &[String],
    world_charge: i64,
    world_unpaired: i64,
) -> Result<()> {
    let removed = world.indices_of(ids)?;
    let kept = world.indices_other_than(&removed);

    let elements_after: Vec<Element> = kept
        .iter()
        .map(|&index| world.atoms[index].element)
        .collect();
    check_spin(
        &elements_after,
        world_charge,
        world_unpaired,
        "the world after remove",
    )?;

    // The atoms stay in the world as gone, with the place and the motion they left with.
    for &index in &removed {
        world.atoms[index].gone = true;
    }
    world.charge = world_charge;
    world.unpaired = world_unpaired;
    world.judge_bonds_again(&[]);
    Ok(())
}

fn apply_set_state(
    world: &mut World,
    ids: &[String],
    positions: Option<&[Vec3]>,
    velocities: Option<&[Vec3]>,
) -> Result<()> {
    let indices = world.indices_of(ids)?;
    for (name, values) in [("positions", positions), ("velocities", velocities)] {
        if let Some(values) = values {
            let is_sound =
                values.len() == indices.len() && values.iter().flatten().all(|x| x.is_finite());
            require(is_sound, || {
                format!("set_state: {name} needs three numbers for each atom")
            })?;
        }
    }

    if let Some(positions) = positions {
        for (&index, position) in indices.iter().zip(positions) {
            world.positions[index] = *position;
        }
        world.judge_bonds_again(&[]);
    }
    if let Some(velocities) = velocities {
        for (&index, velocity) in indices.iter().zip(velocities) {
            world.velocities[index] = *velocity;
        }
    }
    Ok(())
}

/// A change to the model, or to the charge and spin of the world: only what is to change.
///
/// A field that is not written stays as it is. For the thermostat and the wall, which a
/// model may be without, `null` takes them away and an object changes the fields it names.
#[derive(Clone, Debug, PartialEq, Default, Serialize)]
pub struct ModelPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calculator: Option<CalculatorPatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dynamics: Option<DynamicsPatch>,
    /// Short for `dynamics.thermostat`.
    #[serde(skip_serializing_if = "Change::is_keep")]
    pub thermostat: Change<ThermostatPatch>,
    #[serde(skip_serializing_if = "Change::is_keep")]
    pub wall: Change<WallPatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub world_charge: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub world_unpaired: Option<i64>,
}

/// What to do with a part of the model that may be absent.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Change<T> {
    /// Not written: leave it as it is.
    #[default]
    Keep,
    /// Written as `null`: take it away.
    Remove,
    /// Written as an object: change the fields it names, or make it if there is none.
    Set(T),
}

impl<T> Change<T> {
    fn is_keep(&self) -> bool {
        matches!(self, Change::Keep)
    }

    /// Reads a field that is not written, `null`, or an object for `read` to read.
    fn of_field(
        fields: &Fields,
        key: &str,
        read: fn(&Value, &str) -> Result<T>,
    ) -> Result<Change<T>> {
        match fields.written(key) {
            None => Ok(Change::Keep),
            Some(Value::Null) => Ok(Change::Remove),
            Some(value) => Ok(Change::Set(read(value, &fields.name_of(key))?)),
        }
    }
}

impl<T: Serialize> Serialize for Change<T> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        match self {
            // `Keep` is not written at all: the field is skipped.
            Change::Keep | Change::Remove => serializer.serialize_none(),
            Change::Set(patch) => patch.serialize(serializer),
        }
    }
}

/// A change to the settings of the calculator: the settings it names take these values, and
/// the others stay. Which calculator it is cannot be changed in a run.
#[derive(Clone, Debug, PartialEq, Default, Serialize)]
pub struct CalculatorPatch {
    pub settings: Settings,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize)]
pub struct DynamicsPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dt: Option<Duration>,
    #[serde(skip_serializing_if = "Change::is_keep")]
    pub thermostat: Change<ThermostatPatch>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize)]
pub struct ThermostatPatch {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<ThermostatKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<Temperature>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tau: Option<Duration>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remove_drift: Option<bool>,
    /// Start a new stream of random kicks from this seed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize)]
pub struct WallPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<Length<Vec3>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<Length>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub k: Option<Stiffness>,
}

impl ModelPatch {
    /// Reads a patch from the fields of a `set` action. A refusal names the field.
    /// The fields of `set`: only what is to change is written.
    pub const FIELDS: &'static [Field] = &[
        Field::optional(
            "calculator",
            Kind::Object(CalculatorPatch::FIELDS),
            "new settings of the calculator. The calculators are made anew with them, and \
             begin the electrons from scratch",
        ),
        Field::optional(
            "dynamics",
            Kind::Object(DynamicsPatch::FIELDS),
            "how the atoms are moved",
        ),
        Field::optional(
            "thermostat",
            Kind::OrNull(&Kind::Object(ThermostatPatch::FIELDS)),
            "short for dynamics.thermostat: the fields to change, or null to take it away",
        ),
        Field::optional(
            "wall",
            Kind::OrNull(&Kind::Object(WallPatch::FIELDS)),
            "the soft spherical wall: the fields to change, or null to take it away",
        ),
        Field::optional(
            "world_charge",
            Kind::Integer,
            "the charge of the whole world",
        ),
        Field::optional(
            "world_unpaired",
            Kind::Integer,
            "the number of unpaired electrons of the whole world",
        ),
    ];

    pub fn from_json(value: &Value) -> Result<ModelPatch> {
        let fields = Fields::of(value, "", ModelPatch::FIELDS)?;
        Ok(ModelPatch {
            calculator: fields.optional_with("calculator", CalculatorPatch::from_json)?,
            dynamics: fields.optional_with("dynamics", DynamicsPatch::from_json)?,
            thermostat: Change::of_field(&fields, "thermostat", ThermostatPatch::from_json)?,
            wall: Change::of_field(&fields, "wall", WallPatch::from_json)?,
            world_charge: fields.optional("world_charge")?,
            world_unpaired: fields.optional("world_unpaired")?,
        })
    }
}

impl CalculatorPatch {
    pub const FIELDS: &'static [Field] = &[Field::required(
        "settings",
        Kind::Anything,
        "the settings to change, by their names; the others stay. Which settings there are \
         depends on the calculator: the query `calculator` describes them",
    )];

    fn from_json(value: &Value, path: &str) -> Result<CalculatorPatch> {
        // Which calculator it is, is not a setting: said in words rather than as a field
        // that is unknown.
        if value.get("name").is_some() {
            return Err(Error::action(format!(
                "{path}.name cannot be changed in a run: a world computed by another calculator \
                 is another scenario. Only its settings can be changed"
            )));
        }
        let fields = Fields::of(value, path, CalculatorPatch::FIELDS)?;
        Ok(CalculatorPatch {
            settings: fields.required("settings")?,
        })
    }
}

impl DynamicsPatch {
    pub const FIELDS: &'static [Field] = &[
        Field::optional("dt", <Duration>::KIND, "the time step"),
        Field::optional(
            "thermostat",
            Kind::OrNull(&Kind::Object(ThermostatPatch::FIELDS)),
            "the fields of the thermostat to change, or null to take it away",
        ),
    ];

    fn from_json(value: &Value, path: &str) -> Result<DynamicsPatch> {
        let fields = Fields::of(value, path, DynamicsPatch::FIELDS)?;
        Ok(DynamicsPatch {
            dt: fields.optional("dt")?,
            thermostat: Change::of_field(&fields, "thermostat", ThermostatPatch::from_json)?,
        })
    }
}

impl ThermostatPatch {
    /// The fields of a thermostat, each optional: a thermostat that is there changes in
    /// those written; where there is none, all of them make a new one.
    pub const FIELDS: &'static [Field] = &[
        Field::optional("type", ThermostatKind::KIND, "the kind of thermostat"),
        Field::optional(
            "temperature",
            <Temperature>::KIND,
            "the temperature it holds",
        ),
        Field::optional(
            "tau",
            <Duration>::KIND,
            "how quickly it acts: the time over which a velocity is forgotten",
        ),
        Field::optional(
            "remove_drift",
            Kind::YesNo,
            "take away the drift of the whole after the kicks",
        ),
        Field::optional(
            "seed",
            Kind::Count,
            "start a new stream of random kicks from this seed",
        ),
    ];

    fn from_json(value: &Value, path: &str) -> Result<ThermostatPatch> {
        let fields = Fields::of(value, path, ThermostatPatch::FIELDS)?;
        Ok(ThermostatPatch {
            kind: fields.optional("type")?,
            temperature: fields.optional("temperature")?,
            tau: fields.optional("tau")?,
            remove_drift: fields.optional("remove_drift")?,
            seed: fields.optional("seed")?,
        })
    }
}

impl WallPatch {
    pub const FIELDS: &'static [Field] = &[
        Field::optional("center", <Length<Vec3>>::KIND, "the centre of the wall"),
        Field::optional(
            "radius",
            <Length>::KIND,
            "the radius beyond which it pushes back",
        ),
        Field::optional(
            "k",
            <Stiffness>::KIND,
            "how hard it pushes back for every unit of length squared beyond the radius",
        ),
    ];

    fn from_json(value: &Value, path: &str) -> Result<WallPatch> {
        let fields = Fields::of(value, path, WallPatch::FIELDS)?;
        Ok(WallPatch {
            center: fields.optional("center")?,
            radius: fields.optional("radius")?,
            k: fields.optional("k")?,
        })
    }
}

// A patch inside a resolved action is read the same way, so that its refusals are the same.
impl<'de> Deserialize<'de> for ModelPatch {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        ModelPatch::from_json(&value).map_err(serde::de::Error::custom)
    }
}

impl ModelPatch {
    /// The settings the calculator has after this change, if the change is to them: the
    /// settings it names take their new values, the others stay as they are in `now`.
    ///
    /// Whether they are settings the calculator can have, only the calculator can say:
    /// whoever applies the change makes the calculators anew with them first.
    pub fn calculator_settings_after(&self, now: &Settings) -> Option<Settings> {
        let patch = self.calculator.as_ref()?;
        let mut settings = now.clone();
        for (name, value) in &patch.settings {
            settings.insert(name.clone(), value.clone());
        }
        Some(settings)
    }

    fn apply(&self, world: &mut World) -> Result<()> {
        let mut model = world.model.clone();

        if let Some(settings) = self.calculator_settings_after(&model.calculator.settings) {
            model.calculator.settings = settings;
        }
        if let Some(dynamics) = &self.dynamics {
            if let Some(dt) = dynamics.dt {
                model.dynamics.dt = dt;
            }
            dynamics
                .thermostat
                .apply_to(&mut model.dynamics.thermostat)?;
        }
        self.thermostat.apply_to(&mut model.dynamics.thermostat)?;
        self.wall.apply_to(&mut model.wall)?;
        model
            .check()
            .map_err(|error| Error::action(format!("set: {}", error.message)))?;

        let charge = self.world_charge.unwrap_or(world.charge);
        let unpaired = self.world_unpaired.unwrap_or(world.unpaired);
        check_spin(
            &world.present_elements(),
            charge,
            unpaired,
            "the world after set",
        )?;

        world.model = model;
        world.charge = charge;
        world.unpaired = unpaired;

        // A thermostat that is taken away, or given a seed, has no stream that goes on: the
        // next one begins from the seed. Any other change leaves the stream where it is.
        let ends_the_stream = |change: &Change<ThermostatPatch>| match change {
            Change::Keep => false,
            Change::Remove => true,
            Change::Set(patch) => patch.seed.is_some(),
        };
        let in_dynamics = self.dynamics.as_ref().map(|dynamics| &dynamics.thermostat);
        if ends_the_stream(&self.thermostat) || in_dynamics.is_some_and(ends_the_stream) {
            world.thermostat_stream = None;
        }

        Ok(())
    }

    /// Whether the change makes the energy and the forces other than they were: another way
    /// of computing, another wall, other electrons. The thermostat and the time step do not.
    fn changes_the_energy(&self) -> bool {
        self.calculator.is_some()
            || !self.wall.is_keep()
            || self.world_charge.is_some()
            || self.world_unpaired.is_some()
    }
}

/// A patch of a part of the model that may be absent: it changes the part that is there, or
/// makes a new one, for which it must be complete.
trait PatchOf<Part> {
    fn change(&self, part: &mut Part) -> Result<()>;
    fn make(&self) -> Result<Part>;
}

impl<Patch> Change<Patch> {
    fn apply_to<Part>(&self, part: &mut Option<Part>) -> Result<()>
    where
        Patch: PatchOf<Part>,
    {
        match (self, part.as_mut()) {
            (Change::Keep, _) => {}
            (Change::Remove, _) => *part = None,
            (Change::Set(patch), Some(existing)) => patch.change(existing)?,
            (Change::Set(patch), None) => *part = Some(patch.make()?),
        }
        Ok(())
    }
}

impl PatchOf<Thermostat> for ThermostatPatch {
    fn change(&self, thermostat: &mut Thermostat) -> Result<()> {
        if let Some(kind) = self.kind {
            thermostat.kind = kind;
        }
        if let Some(temperature) = self.temperature {
            thermostat.temperature = temperature;
        }
        if let Some(tau) = self.tau {
            thermostat.tau = tau;
        }
        if let Some(remove_drift) = self.remove_drift {
            thermostat.remove_drift = remove_drift;
        }
        if let Some(seed) = self.seed {
            thermostat.seed = seed;
        }
        Ok(())
    }

    fn make(&self) -> Result<Thermostat> {
        let incomplete = || {
            Error::action(
                "set: there is no thermostat to change; a new one needs type, temperature, tau, \
                 remove_drift and seed",
            )
        };
        Ok(Thermostat {
            kind: self.kind.ok_or_else(incomplete)?,
            temperature: self.temperature.ok_or_else(incomplete)?,
            tau: self.tau.ok_or_else(incomplete)?,
            remove_drift: self.remove_drift.ok_or_else(incomplete)?,
            seed: self.seed.ok_or_else(incomplete)?,
        })
    }
}

impl PatchOf<Wall> for WallPatch {
    fn change(&self, wall: &mut Wall) -> Result<()> {
        if let Some(center) = self.center {
            wall.center = center;
        }
        if let Some(radius) = self.radius {
            wall.radius = radius;
        }
        if let Some(k) = self.k {
            wall.k = k;
        }
        Ok(())
    }

    fn make(&self) -> Result<Wall> {
        let incomplete = || {
            Error::action("set: there is no wall to change; a new one needs center, radius and k")
        };
        Ok(Wall {
            center: self.center.ok_or_else(incomplete)?,
            radius: self.radius.ok_or_else(incomplete)?,
            k: self.k.ok_or_else(incomplete)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::bohr_to_angstrom;
    use crate::vector::distance;
    use crate::world::tests::water;
    use serde_json::json;
    use std::f64::consts::PI;

    fn apply(world: &mut World, action: Value) -> Result<()> {
        apply_resolved(world, &ResolvedAction::from_json(&action)?)
    }

    fn bohr(amount: Value) -> Value {
        json!({ "unit": "bohr", "amount": amount })
    }

    fn kelvin(amount: f64) -> Value {
        json!({ "unit": "K", "amount": amount })
    }

    fn fs(amount: f64) -> Value {
        json!({ "unit": "fs", "amount": amount })
    }

    #[test]
    fn a_resolved_action_is_written_as_it_is_read() {
        let rotate = json!({
            "action": "rotate", "atoms": ["H1"], "center": bohr(json!([0.0, 0.0, 0.0])),
            "axis": [0.0, 0.0, 1.0], "angle": { "unit": "rad", "amount": 0.5 }
        });
        assert_eq!(
            ResolvedAction::from_json(&rotate).unwrap().to_json(),
            rotate
        );

        let set = json!({ "action": "set", "thermostat": null });
        assert_eq!(ResolvedAction::from_json(&set).unwrap().to_json(), set);

        let velocities = json!({
            "action": "set_state", "atoms": ["O1"],
            "velocities": { "unit": "au", "amount": [[0.0, 0.0, 1e-4]] }
        });
        assert_eq!(
            ResolvedAction::from_json(&velocities).unwrap().to_json(),
            velocities
        );
    }

    #[test]
    fn an_unknown_field_of_a_resolved_action_is_refused() {
        let error = ResolvedAction::from_json(
            &json!({ "action": "translate", "atoms": ["H1"], "by_bohr": [0, 0, 1] }),
        )
        .unwrap_err();
        assert!(
            error.message.contains("translate (resolved)"),
            "{}",
            error.message
        );
    }

    #[test]
    fn translate_and_rotate_move_the_atoms() {
        let mut world = water();
        apply(
            &mut world,
            json!({ "action": "translate", "atoms": ["O1"], "by": bohr(json!([0.0, 0.0, 2.0])) }),
        )
        .unwrap();
        assert_eq!(world.positions[0], [0.0, 0.0, 2.0]);

        let before = world.positions[1];
        let half_turn_about_z = json!({
            "action": "rotate", "atoms": ["H1"], "center": bohr(json!([0.0, 0.0, 0.0])),
            "axis": [0.0, 0.0, 1.0], "angle": { "unit": "rad", "amount": PI }
        });
        apply(&mut world, half_turn_about_z).unwrap();
        assert!(distance(world.positions[1], [-before[0], -before[1], before[2]]) < 1e-12);
    }

    #[test]
    fn a_resolved_action_may_be_written_in_other_units() {
        let mut world = water();
        let one_angstrom_up = json!({
            "action": "translate", "atoms": ["O1"], "by": { "unit": "A", "amount": [0.0, 0.0, 1.0] }
        });
        apply(&mut world, one_angstrom_up).unwrap();
        assert!((bohr_to_angstrom(world.positions[0][2]) - 1.0).abs() < 1e-12);

        let quarter_turn = json!({
            "action": "rotate", "atoms": ["H1"], "center": bohr(json!([0.0, 0.0, 0.0])),
            "axis": [0.0, 0.0, 1.0], "angle": { "unit": "deg", "amount": 90 }
        });
        let before = world.positions[1];
        apply(&mut world, quarter_turn).unwrap();
        assert!(distance(world.positions[1], [-before[1], before[0], before[2]]) < 1e-12);
    }

    #[test]
    fn an_action_says_whether_what_was_computed_still_holds() {
        let changes = |action: Value| {
            ResolvedAction::from_json(&action)
                .unwrap()
                .changes_the_energy()
        };
        let moved =
            json!({ "action": "translate", "atoms": ["H1"], "by": bohr(json!([0.1, 0.0, 0.0])) });
        assert!(changes(moved));
        assert!(changes(json!({ "action": "set", "world_charge": 1 })));
        assert!(changes(json!({ "action": "set", "wall": null })));

        let velocities = json!({
            "action": "set_state", "atoms": ["H1"],
            "velocities": { "unit": "au", "amount": [[1e-4, 0.0, 0.0]] }
        });
        assert!(!changes(velocities), "velocities do not change the forces");
        let hotter = json!({ "action": "set", "thermostat": { "temperature": kelvin(600.0) } });
        assert!(!changes(hotter));
    }

    fn extra_hydrogen() -> Value {
        json!({
            "action": "add_atoms", "as": "extra", "world_charge": 0, "world_unpaired": 1,
            "atoms": [{ "id": "H3", "element": "H" }],
            "positions": bohr(json!([[0.0, 5.0, 0.0]]))
        })
    }

    fn remove(ids: Value, unpaired: i64) -> Value {
        json!({
            "action": "remove_atoms", "atoms": ids, "world_charge": 0, "world_unpaired": unpaired
        })
    }

    #[test]
    fn atoms_are_added_as_a_fragment() {
        let mut world = water();
        apply(&mut world, extra_hydrogen()).unwrap();
        assert_eq!(world.atom_count(), 4);
        assert_eq!(world.fragments.last().unwrap().name, "extra");
        assert_eq!(world.positions[3], [0.0, 5.0, 0.0]);

        let mut too_few = extra_hydrogen();
        too_few["atoms"] = json!([{ "id": "H4", "element": "H" }, { "id": "H5", "element": "H" }]);
        let error = apply(&mut world, too_few).unwrap_err();
        assert!(error.message.contains("one entry for each of the 2 atoms"));
    }

    #[test]
    fn a_removed_atom_stays_in_the_world_as_gone() {
        let mut world = water();
        apply(&mut world, extra_hydrogen()).unwrap();
        // The first hydrogen of the water goes; the atoms after it keep their numbers.
        apply(&mut world, remove(json!(["H1"]), 2)).unwrap();

        assert_eq!(world.atom_count(), 4, "the list is as long as it was");
        assert_eq!(world.present_count(), 3);
        assert_eq!(world.ids(), ["O1", "H2", "H3"]);
        assert!(world.atoms[1].gone);
        assert_eq!(world.index_of("H3"), Some(3), "H3 is still atom number 3");
        assert_eq!(world.positions[1], [1.43, 1.11, 0.0], "it is where it left");
        assert_eq!(world.fragments.len(), 2, "fragments are history and stay");
    }

    #[test]
    fn an_atom_that_is_gone_cannot_be_acted_on_and_its_id_is_not_reused() {
        let mut world = water();
        apply(&mut world, extra_hydrogen()).unwrap();
        apply(&mut world, remove(json!(["H3"]), 0)).unwrap();

        let again = apply(&mut world, extra_hydrogen()).unwrap_err();
        assert!(
            again.message.contains("has left the world"),
            "{}",
            again.message
        );
        assert!(again.message.contains("not reused"), "{}", again.message);

        let moved =
            json!({ "action": "translate", "atoms": ["H3"], "by": bohr(json!([0.0, 0.0, 1.0])) });
        let error = apply(&mut world, moved).unwrap_err();
        assert_eq!(error.message, "atom H3 has left the world");
        let twice = apply(&mut world, remove(json!(["H3"]), 0)).unwrap_err();
        assert_eq!(twice.message, "atom H3 has left the world");
    }

    #[test]
    fn removing_checks_the_spin_of_what_is_left() {
        let mut world = water();
        // Water without one hydrogen has an odd number of electrons.
        let error = apply(&mut world, remove(json!(["H1"]), 0)).unwrap_err();
        assert!(
            error.message.contains("the world after remove"),
            "{}",
            error.message
        );
        assert_eq!(world.present_count(), 3, "nothing was removed");
    }

    #[test]
    fn an_id_in_use_and_a_spin_that_does_not_fit_are_refused() {
        let mut world = water();
        let mut in_use = extra_hydrogen();
        in_use["atoms"][0]["id"] = json!("H1");
        let error = apply(&mut world, in_use).unwrap_err();
        assert!(error.message.contains("in use"), "{}", error.message);

        let mut wrong_spin = extra_hydrogen();
        wrong_spin["world_unpaired"] = json!(0);
        let error = apply(&mut world, wrong_spin).unwrap_err();
        assert!(
            error.message.contains("cannot have 0 unpaired"),
            "{}",
            error.message
        );
    }

    #[test]
    fn set_changes_the_named_fields_and_keeps_the_rest() {
        let mut world = water();
        apply(
            &mut world,
            json!({ "action": "set", "thermostat": { "temperature": kelvin(600.0) } }),
        )
        .unwrap();
        let thermostat = world.model.dynamics.thermostat.clone().unwrap();
        assert_eq!(thermostat.temperature_kelvin(), 600.0);
        assert_eq!(thermostat.tau_fs(), 100.0);
        assert_eq!(thermostat.seed, 1);

        apply(
            &mut world,
            json!({ "action": "set", "dynamics": { "dt": fs(0.25), "thermostat": null } }),
        )
        .unwrap();
        assert_eq!(world.model.dynamics.dt_fs(), 0.25);
        assert!(world.model.dynamics.thermostat.is_none());
    }

    #[test]
    fn the_stream_of_kicks_goes_on_unless_the_thermostat_gets_a_seed_or_goes() {
        let seed_of = |world: &World| world.model.dynamics.thermostat.as_ref().unwrap().seed;
        let mut world = water();
        world.thermostat_stream = Some(777);

        // Another temperature is the same thermostat: its kicks go on where they were.
        let hotter = json!({ "action": "set", "thermostat": { "temperature": kelvin(600.0) } });
        apply(&mut world, hotter).unwrap();
        assert_eq!(world.thermostat_stream, Some(777));

        // A seed begins a new stream.
        apply(
            &mut world,
            json!({ "action": "set", "thermostat": { "seed": 9 } }),
        )
        .unwrap();
        assert_eq!(seed_of(&world), 9);
        assert_eq!(world.thermostat_stream, None, "it begins from the seed");

        world.thermostat_stream = Some(777);
        apply(
            &mut world,
            json!({ "action": "set", "dynamics": { "thermostat": null } }),
        )
        .unwrap();
        assert_eq!(world.thermostat_stream, None);

        let old_field = json!({ "action": "set", "thermostat": { "rng_state": 5 } });
        let message = apply(&mut world, old_field).unwrap_err().message;
        assert!(
            message.contains("unknown field `thermostat.rng_state`"),
            "{message}"
        );
    }

    fn a_wall() -> Value {
        json!({
            "center": { "unit": "A", "amount": [0.0, 0.0, 0.0] },
            "radius": { "unit": "A", "amount": 3.0 },
            "k": { "unit": "kcal_mol_A2", "amount": 200 }
        })
    }

    #[test]
    fn set_puts_up_a_wall_and_takes_it_away() {
        let mut world = water();
        apply(&mut world, json!({ "action": "set", "wall": a_wall() })).unwrap();
        assert_eq!(world.model.wall.as_ref().unwrap().radius.amount, 3.0);

        let wider =
            json!({ "action": "set", "wall": { "radius": { "unit": "bohr", "amount": 8.0 } } });
        apply(&mut world, wider).unwrap();
        let wall = world.model.wall.as_ref().unwrap();
        assert_eq!(wall.radius_bohr(), 8.0, "in whatever unit it was given");
        assert_eq!(wall.k.amount, 200.0, "the rest is kept");

        apply(&mut world, json!({ "action": "set", "wall": null })).unwrap();
        assert!(world.model.wall.is_none());
    }

    #[test]
    fn a_patch_of_the_wrong_shape_is_refused_when_it_is_read() {
        let refusal = |patch: Value| ResolvedAction::from_json(&patch).unwrap_err().message;
        // Each refusal names the field that is wrong, with the path to it.
        let bare_number = refusal(json!({ "action": "set", "dynamics": { "dt": 0.25 } }));
        assert!(
            bare_number.contains("dynamics.dt: a time is written with its unit"),
            "{bare_number}"
        );
        let wrong_unit = refusal(json!({ "action": "set", "wall": { "radius": kelvin(5.0) } }));
        assert!(
            wrong_unit.contains("wall.radius: \"K\" is not a unit of length"),
            "{wrong_unit}"
        );
        let unknown = refusal(json!({ "action": "set", "wall": { "radius_A": 5 } }));
        assert!(
            unknown.contains("unknown field `wall.radius_A`"),
            "{unknown}"
        );
        assert!(
            unknown.contains("center, radius, k"),
            "it says what a wall has: {unknown}"
        );
        let wrong_kind = refusal(json!({ "action": "set", "thermostat": { "type": "nose" } }));
        assert!(
            wrong_kind.contains("thermostat.type: unknown variant `nose`"),
            "{wrong_kind}"
        );
        let nested =
            refusal(json!({ "action": "set", "dynamics": { "thermostat": { "tau": [] } } }));
        assert!(nested.contains("dynamics.thermostat.tau"), "{nested}");
    }

    #[test]
    fn a_new_thermostat_or_wall_must_be_complete() {
        let mut world = water();
        apply(&mut world, json!({ "action": "set", "thermostat": null })).unwrap();
        let incomplete = json!({ "action": "set", "thermostat": { "temperature": kelvin(300.0) } });
        let error = apply(&mut world, incomplete).unwrap_err();
        assert!(
            error.message.contains("no thermostat to change"),
            "{}",
            error.message
        );

        let complete = json!({ "action": "set", "thermostat": {
            "type": "langevin", "temperature": kelvin(300.0), "tau": fs(50.0),
            "remove_drift": true, "seed": 4
        } });
        apply(&mut world, complete).unwrap();
        assert_eq!(world.model.dynamics.thermostat.as_ref().unwrap().seed, 4);

        let half_a_wall = json!({ "action": "set", "wall": { "radius": bohr(json!(6.0)) } });
        let error = apply(&mut world, half_a_wall).unwrap_err();
        assert!(error.message.contains("no wall to change"));
    }

    #[test]
    fn set_refuses_what_the_model_cannot_be() {
        let mut world = water();
        let unknown = apply(
            &mut world,
            json!({ "action": "set", "temperature": kelvin(300.0) }),
        );
        let message = unknown.unwrap_err().message;
        assert!(message.contains("unknown field `temperature`"), "{message}");

        let negative = apply(
            &mut world,
            json!({ "action": "set", "dynamics": { "dt": fs(-1.0) } }),
        );
        assert_eq!(
            negative.unwrap_err().message,
            "set: dynamics.dt must be a positive time"
        );
        let spin = apply(&mut world, json!({ "action": "set", "world_unpaired": 1 })).unwrap_err();
        assert!(
            spin.message.contains("the world after set"),
            "{}",
            spin.message
        );
    }
}
