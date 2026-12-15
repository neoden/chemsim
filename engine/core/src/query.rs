//! Queries: what the engine answers about the world as it is now.
//!
//! A query is written as a list, `[kind, ...arguments]`, where the arguments that name places
//! are selectors, points and axes (see [`crate::select`]). The answer says, where the engine
//! had to interpret the world, by what rule it did so. Every amount in an answer is a
//! quantity with its unit (see [`crate::quantity`]).
//!
//! Queries that need a calculation (the interaction of two parts, charges, the energy of a
//! world that was just changed) use the side calculator and start each time from scratch.
//! The run's calculator keeps its own history, and no answer depends on what was asked
//! before.

use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::bonds::{composition, formula, BOND_RULE};
use crate::calculator::{Calculator, Calculators, Computed};
use crate::error::{Error, Result};
use crate::integrate::{
    add_wall, kinetic_energy, request_for, temperature, Calculation, RequestOptions,
};
use crate::quantity::{
    Angle, AngleUnit, Energy, EnergyUnit, Force, ForceUnit, Length, LengthUnit, Temperature,
    TemperatureUnit, Unit, Velocity, VelocityUnit,
};
use crate::select::{
    atoms_of_point, axis, point, resolve, resolve_one, AxisSpec, PointSpec, Reading, Selector,
};
use crate::units::{bohr_to_angstrom, electron_count, BOLTZMANN};
use crate::vector::{
    add, angle_between, centroid, cross, distance, dot, length, scale, subtract, unit, Vec3, ZERO,
};
use crate::world::World;

const CONTACT_RULE: &str = "van der Waals radii: Bondi, Alvarez for the rest, 2.0 A where neither \
     has one; bonded pairs left out";
const PARTS_RULE: &str = "charges of the parts: the Mulliken charges of the whole world, summed \
     over each part and rounded; unpaired electrons: 0 or 1 by the parity of the electron count";

/// The kinds of query, as they are written.
pub const QUERY_KINDS: [&str; 20] = [
    "world",
    "model",
    "run",
    "position",
    "distance",
    "angle",
    "dihedral",
    "axis_angle",
    "bond",
    "bonds",
    "composition",
    "pieces",
    "near",
    "contacts",
    "interaction",
    "collision",
    "charges",
    "part",
    "energy",
    "temperature",
];

/// A question to the engine.
#[derive(Clone, Debug, PartialEq)]
pub enum Query {
    /// Where the atoms of a selector are, in ångström.
    Position(Selector),
    /// The distance between two points, in ångström.
    Distance(PointSpec, PointSpec),
    /// The angle at the middle point, in degrees.
    Angle(PointSpec, PointSpec, PointSpec),
    /// The dihedral angle of four points, in degrees.
    Dihedral(PointSpec, PointSpec, PointSpec, PointSpec),
    /// The angle between an axis and the direction from its origin to a point.
    AxisAngle(AxisSpec, PointSpec),
    /// Whether two atoms are bonded.
    Bond(Selector, Selector),
    /// The bonded pairs: all of them, or those that touch a selector.
    Bonds(Option<Selector>),
    /// The formulas of the pieces.
    Composition,
    /// Each piece with its formula and atoms.
    Pieces,
    /// The atoms within a radius of a point.
    Near(PointSpec, Length),
    /// The closest non-bonded pairs: between two sets, or between the pieces.
    Contacts(Option<(Selector, Option<Selector>)>),
    /// The interaction energy of two sets (the second defaults to the rest).
    Interaction(Selector, Option<Selector>),
    /// The relative motion of two sets (the second defaults to the rest).
    Collision(Selector, Option<Selector>),
    /// The Mulliken charges of the chosen atoms.
    Charges(Selector),
    /// The charge and unpaired electrons a part would have if it were taken away.
    Part(Selector),
    Energy,
    Temperature,
    /// What the world has: its charge, its unpaired electrons, its atoms and its fragments.
    World,
    /// The model the world is computed with, as it stands now.
    Model,
    /// The run: its state, when it started and its marks. A session answers it; a condition
    /// of a program cannot ask it.
    Run,
}

impl Query {
    /// The kind of the query, as it is written.
    pub fn kind(&self) -> &'static str {
        match self {
            Query::Position(_) => "position",
            Query::Distance(..) => "distance",
            Query::Angle(..) => "angle",
            Query::Dihedral(..) => "dihedral",
            Query::AxisAngle(..) => "axis_angle",
            Query::Bond(..) => "bond",
            Query::Bonds(_) => "bonds",
            Query::Composition => "composition",
            Query::Pieces => "pieces",
            Query::Near(..) => "near",
            Query::Contacts(_) => "contacts",
            Query::Interaction(..) => "interaction",
            Query::Collision(..) => "collision",
            Query::Charges(_) => "charges",
            Query::Part(_) => "part",
            Query::Energy => "energy",
            Query::World => "world",
            Query::Model => "model",
            Query::Run => "run",
            Query::Temperature => "temperature",
        }
    }

    /// What the answer looks like, as far as it can be told before asking. A program is
    /// checked against it when it is read: a field the answer does not have, or a limit of
    /// another kind, is refused at the start and not at some boundary.
    pub fn shape(&self) -> Shape {
        const LENGTH: Part = Part::Quantity(LengthUnit::MEASURES);
        const ANGLE: Part = Part::Quantity(AngleUnit::MEASURES);
        const ENERGY: Part = Part::Quantity(EnergyUnit::MEASURES);
        match self {
            Query::Distance(..) => Shape::One(LENGTH),
            Query::Angle(..) | Query::Dihedral(..) | Query::AxisAngle(..) => Shape::One(ANGLE),
            Query::Temperature => Shape::One(Part::Quantity(TemperatureUnit::MEASURES)),
            Query::Position(_)
            | Query::Bond(..)
            | Query::Bonds(_)
            | Query::Composition
            | Query::Pieces
            | Query::Near(..)
            | Query::Contacts(_) => Shape::One(Part::Other),
            Query::Interaction(..) => Shape::Fields(&[
                ("energy", ENERGY),
                ("force", Part::Quantity(ForceUnit::MEASURES)),
                ("force_in_words", Part::Other),
                ("charges", Part::Other),
                ("unpaired", Part::Other),
            ]),
            Query::Collision(..) => Shape::Fields(&[
                ("distance", LENGTH),
                ("closing_speed", Part::Quantity(VelocityUnit::MEASURES)),
                ("kinetic", ENERGY),
                ("kinetic_along_line", ENERGY),
                ("impact", LENGTH),
                ("thermal", ENERGY),
            ]),
            Query::Charges(_) => Shape::ByAtom(Part::Number),
            Query::Part(_) => {
                Shape::Fields(&[("charge", Part::Number), ("unpaired", Part::Number)])
            }
            Query::Energy => Shape::Fields(&[
                ("potential", ENERGY),
                ("kinetic", ENERGY),
                ("total", ENERGY),
            ]),
            Query::World => Shape::Fields(&[
                ("charge", Part::Number),
                ("unpaired", Part::Number),
                ("atoms", Part::Other),
                ("fragments", Part::Other),
                ("gone", Part::Other),
            ]),
            Query::Model | Query::Run => Shape::Unknown,
        }
    }
}

/// What an answer, or a field of one, is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// An amount of something: what it measures, as a unit says it (`"a length"`).
    Quantity(&'static str),
    /// A plain number: a charge, a count.
    Number,
    /// A word, a yes or no, a list: something `below` and `above` cannot compare.
    Other,
}

/// What the answer of a query looks like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// The answer is one thing.
    One(Part),
    /// The answer is an object with these fields.
    Fields(&'static [(&'static str, Part)]),
    /// The answer is an object with a field for each atom it was asked about, by its id.
    ByAtom(Part),
    /// Not told beforehand.
    Unknown,
}

/// The arguments of a query as they were written, read one by one.
struct Arguments<'a> {
    kind: &'a str,
    items: &'a [Value],
    next: usize,
}

impl<'a> Arguments<'a> {
    fn take(&mut self, what: &str) -> Result<&'a Value> {
        let item = self.items.get(self.next).ok_or_else(|| {
            Error::selector(format!(
                "the query \"{}\" needs {what} as argument {}",
                self.kind,
                self.next + 1
            ))
        })?;
        self.next += 1;
        Ok(item)
    }

    fn take_optional(&mut self) -> Option<&'a Value> {
        let item = self.items.get(self.next)?;
        self.next += 1;
        Some(item)
    }

    fn point(&mut self) -> Result<PointSpec> {
        PointSpec::from_json(self.take("a point")?)
    }

    fn selector(&mut self) -> Result<Selector> {
        Selector::from_json(self.take("a selector")?)
    }

    fn optional_selector(&mut self) -> Result<Option<Selector>> {
        self.take_optional().map(Selector::from_json).transpose()
    }

    fn atom(&mut self) -> Result<Selector> {
        Selector::from_json(self.take("an atom")?)
    }

    fn finish(self) -> Result<()> {
        if self.next < self.items.len() {
            return Err(Error::selector(format!(
                "the query \"{}\" takes {} arguments, not {}",
                self.kind,
                self.next,
                self.items.len()
            )));
        }
        Ok(())
    }
}

impl Query {
    pub fn from_json(value: &Value) -> Result<Query> {
        let not_a_query =
            || Error::selector(format!("a query is [kind, ...arguments], not {value}"));
        let items = value.as_array().ok_or_else(not_a_query)?;
        let kind = items
            .first()
            .and_then(Value::as_str)
            .ok_or_else(not_a_query)?;
        let mut arguments = Arguments {
            kind,
            items: &items[1..],
            next: 0,
        };

        let query = match kind {
            "position" => Query::Position(arguments.selector()?),
            "distance" => Query::Distance(arguments.point()?, arguments.point()?),
            "angle" => Query::Angle(arguments.point()?, arguments.point()?, arguments.point()?),
            "dihedral" => Query::Dihedral(
                arguments.point()?,
                arguments.point()?,
                arguments.point()?,
                arguments.point()?,
            ),
            "axis_angle" => {
                let axis_spec = AxisSpec::from_json(arguments.take("an axis")?)?;
                Query::AxisAngle(axis_spec, arguments.point()?)
            }
            "bond" => Query::Bond(arguments.atom()?, arguments.atom()?),
            "bonds" => Query::Bonds(arguments.optional_selector()?),
            "composition" => Query::Composition,
            "pieces" => Query::Pieces,
            "near" => {
                let centre = arguments.point()?;
                let radius = arguments.take("a radius")?;
                let radius = serde_json::from_value(radius.clone())
                    .map_err(|error| Error::selector(format!("near: the radius: {error}")))?;
                Query::Near(centre, radius)
            }
            "contacts" => match arguments.optional_selector()? {
                Some(first) => Query::Contacts(Some((first, arguments.optional_selector()?))),
                None => Query::Contacts(None),
            },
            "interaction" => {
                Query::Interaction(arguments.selector()?, arguments.optional_selector()?)
            }
            "collision" => Query::Collision(arguments.selector()?, arguments.optional_selector()?),
            "charges" => Query::Charges(arguments.optional_selector()?.unwrap_or(Selector::All)),
            "part" => Query::Part(arguments.selector()?),
            "energy" => Query::Energy,
            "temperature" => Query::Temperature,
            "world" => Query::World,
            "model" => Query::Model,
            "run" => Query::Run,
            _ => {
                return Err(Error::selector(format!(
                    "unknown query \"{kind}\"; known: {}",
                    QUERY_KINDS.join(", ")
                )))
            }
        };
        arguments.finish()?;
        Ok(query)
    }
}

/// What the engine answers.
///
/// An answer that is an amount is a quantity, `{ "unit": "A", "amount": 2.8 }`, and so is
/// every amount inside an answer that is a list or an object.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Answer {
    pub answer: Value,
    /// By what rule the engine read the world, where it had to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// With the answer about a bond: how far apart the two atoms are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance: Option<Length>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

impl Answer {
    fn plain(answer: Value) -> Answer {
        Answer {
            answer,
            rule: None,
            distance: None,
            warning: None,
        }
    }

    /// An answer that is one quantity.
    fn quantity<T: Serialize>(quantity: T) -> Answer {
        Answer::plain(to_json(&quantity))
    }

    fn in_degrees(radians: f64) -> Answer {
        Answer::quantity(Angle::radians_as_degrees(radians))
    }

    fn with_rule(answer: Value, rule: &str) -> Answer {
        Answer {
            rule: Some(rule.to_string()),
            ..Answer::plain(answer)
        }
    }
}

/// Answers a query about the world at this boundary.
///
/// `calculation` is what was computed for the world as it stands, if anything was: the
/// energy is taken from it rather than computed again.
pub fn ask(
    world: &World,
    calculation: Option<&Calculation>,
    calculators: &mut Calculators,
    query: &Query,
) -> Result<Answer> {
    let reading = Reading::of(world);
    let world: &World = world;
    let side = calculators.side.as_mut();

    match query {
        Query::Position(selector) => {
            // One unit for all of them: the amount is the positions by atom id.
            let mut positions = Map::new();
            for index in resolve(world, &reading, selector)? {
                let angstrom = world.positions[index].map(bohr_to_angstrom);
                positions.insert(world.atoms[index].id.clone(), json!(angstrom));
            }
            Ok(Answer::plain(json!({ "unit": "A", "amount": positions })))
        }
        Query::Distance(first, second) => {
            let separation = distance(
                point(world, &reading, first)?,
                point(world, &reading, second)?,
            );
            Ok(Answer::quantity(Length::bohr_as_angstrom(separation)))
        }
        Query::Angle(first, vertex, second) => {
            let vertex = point(world, &reading, vertex)?;
            let to_first = subtract(point(world, &reading, first)?, vertex);
            let to_second = subtract(point(world, &reading, second)?, vertex);
            Ok(Answer::in_degrees(angle_between(to_first, to_second)))
        }
        Query::Dihedral(a, b, c, d) => {
            let points = [
                point(world, &reading, a)?,
                point(world, &reading, b)?,
                point(world, &reading, c)?,
                point(world, &reading, d)?,
            ];
            Ok(Answer::in_degrees(dihedral_angle(points)))
        }
        Query::AxisAngle(axis_spec, toward) => answer_axis(world, &reading, axis_spec, toward),
        Query::Bond(first, second) => {
            let first = resolve_one(world, &reading, first)?;
            let second = resolve_one(world, &reading, second)?;
            let separation = distance(world.positions[first], world.positions[second]);
            Ok(Answer {
                distance: Some(Length::bohr_as_angstrom(separation)),
                ..Answer::with_rule(json!(reading.bonds.has(first, second)), BOND_RULE)
            })
        }
        Query::Bonds(selector) => {
            let touching = match selector {
                Some(selector) => Some(resolve(world, &reading, selector)?),
                None => None,
            };
            let pairs: Vec<[&str; 2]> = reading
                .bonds
                .pairs()
                .filter(|(first, second)| match &touching {
                    Some(atoms) => atoms.contains(first) || atoms.contains(second),
                    None => true,
                })
                .map(|(first, second)| {
                    [
                        world.atoms[first].id.as_str(),
                        world.atoms[second].id.as_str(),
                    ]
                })
                .collect();
            Ok(Answer::with_rule(json!(pairs), BOND_RULE))
        }
        Query::Composition => Ok(Answer::with_rule(
            json!(composition(&world.atoms, &reading.pieces)),
            BOND_RULE,
        )),
        Query::Pieces => {
            let pieces: Vec<Value> = reading
                .pieces
                .list
                .iter()
                .map(|piece| {
                    let piece_formula = formula(&world.atoms, piece);
                    json!({ "formula": piece_formula, "atoms": world.ids_of(piece) })
                })
                .collect();
            Ok(Answer::with_rule(json!(pieces), BOND_RULE))
        }
        Query::Near(centre, radius) => answer_near(world, &reading, centre, radius.in_bohr()),
        Query::Contacts(sets) => answer_contacts(world, &reading, sets.as_ref()),
        Query::Interaction(first, second) => {
            let (first, second) = two_sets(world, &reading, first, second.as_ref())?;
            let found = interaction(world, side, &first, &second)?;
            let rule = format!(
                "{PARTS_RULE}; force: half the difference of the total forces on the two sets \
                 along the line of their centroids"
            );
            Ok(Answer::with_rule(to_json(&found), &rule))
        }
        Query::Collision(first, second) => {
            let (first, second) = two_sets(world, &reading, first, second.as_ref())?;
            require_two_separate_sets(&first, &second)?;
            Ok(Answer::plain(to_json(&collision(world, &first, &second))))
        }
        Query::Charges(selector) => {
            let chosen = resolve(world, &reading, selector)?;
            let computed_atoms = world.present_indices();
            let computed = compute_on_the_side(
                world,
                side,
                &computed_atoms,
                world.charge,
                Some(world.unpaired),
            )?;
            // The calculation has the atoms that are in the world, in their order.
            let mut charges = Map::new();
            for (charge, &index) in computed.charges.iter().zip(&computed_atoms) {
                if chosen.contains(&index) {
                    charges.insert(world.atoms[index].id.clone(), json!(charge));
                }
            }
            Ok(Answer::with_rule(
                Value::Object(charges),
                "Mulliken charges of the whole world",
            ))
        }
        Query::Part(selector) => answer_part(world, &reading, side, selector),
        Query::Energy => answer_energy(world, calculation, side),
        Query::World => Ok(Answer::plain(describe_world(world))),
        Query::Model => Ok(Answer::plain(world.model.to_json())),
        Query::Run => Err(Error::selector(
            "the run is asked of a session; here there is only a world",
        )),
        Query::Temperature => {
            let kelvin = if world.present_count() > 1 {
                temperature(&world.velocities, &world.masses(), &world.present_indices())
            } else {
                0.0
            };
            Ok(Answer {
                rule: Some("kinetic energy over 3N - 3 degrees of freedom".into()),
                ..Answer::quantity(Temperature::kelvin(kelvin))
            })
        }
    }
}

/// What the world has, for somebody who is about to name things in it.
fn describe_world(world: &World) -> Value {
    let mut atoms = Vec::new();
    let mut gone = Vec::new();
    for (index, atom) in world.atoms.iter().enumerate() {
        if world.is_present(index) {
            atoms.push(json!({ "id": atom.id, "element": atom.element }));
        } else {
            gone.push(atom.id.as_str());
        }
    }
    // A fragment is listed with the atoms it still has in the world.
    let mut fragments = Vec::new();
    for fragment in &world.fragments {
        let still_here: Vec<&str> = fragment
            .atoms
            .iter()
            .filter(|id| {
                world
                    .index_of(id)
                    .is_some_and(|index| world.is_present(index))
            })
            .map(String::as_str)
            .collect();
        fragments.push(json!({ "name": fragment.name, "atoms": still_here }));
    }
    json!({
        "charge": world.charge,
        "unpaired": world.unpaired,
        "atoms": atoms,
        "fragments": fragments,
        "gone": gone,
    })
}

fn to_json<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).expect("answers are plain data")
}

fn dihedral_angle(points: [Vec3; 4]) -> f64 {
    let first_bond = subtract(points[1], points[0]);
    let middle_bond = subtract(points[2], points[1]);
    let last_bond = subtract(points[3], points[2]);
    let first_normal = cross(first_bond, middle_bond);
    let second_normal = cross(middle_bond, last_bond);
    let sine = dot(cross(first_normal, second_normal), unit(middle_bond));
    let cosine = dot(first_normal, second_normal);
    sine.atan2(cosine)
}

fn answer_axis(
    world: &World,
    reading: &Reading,
    axis_spec: &AxisSpec,
    toward: &PointSpec,
) -> Result<Answer> {
    let found = axis(world, reading, axis_spec)?;
    let to_target = subtract(point(world, reading, toward)?, found.origin);
    let angle = angle_between(found.direction, to_target);

    let rule = if let Some(centre) = &found.centre {
        Some(format!(
            "lone pair: away from the bonds of {centre}, the most bonded atom of the fragment"
        ))
    } else if found.two_sided {
        Some("normal of the best plane through the fragment, the nearer end".to_string())
    } else {
        None
    };
    // An axis without a preferred end is measured from whichever end is nearer.
    let answer = if found.two_sided {
        angle.min(std::f64::consts::PI - angle)
    } else {
        angle
    };
    Ok(Answer {
        rule,
        ..Answer::in_degrees(answer)
    })
}

fn answer_near(
    world: &World,
    reading: &Reading,
    centre: &PointSpec,
    radius_bohr: f64,
) -> Result<Answer> {
    let centre_point = point(world, reading, centre)?;
    // The atoms that make up the centre are not near it: they are it.
    let centre_atoms = atoms_of_point(world, reading, centre)?;

    let mut found: Vec<(String, f64)> = Vec::new();
    for index in world.present_indices() {
        let separation = distance(world.positions[index], centre_point);
        if !centre_atoms.contains(&index) && separation < radius_bohr {
            found.push((world.atoms[index].id.clone(), separation));
        }
    }
    found.sort_by(|left, right| left.1.total_cmp(&right.1));
    let listed: Vec<Value> = found
        .into_iter()
        .map(|(id, separation)| {
            let separation = Length::bohr_as_angstrom(separation);
            json!({ "id": id, "distance": separation })
        })
        .collect();
    Ok(Answer::plain(json!(listed)))
}

/// Two sets of atoms; the second, when it is not given, is everything outside the first.
fn two_sets(
    world: &World,
    reading: &Reading,
    first: &Selector,
    second: Option<&Selector>,
) -> Result<(Vec<usize>, Vec<usize>)> {
    let first = resolve(world, reading, first)?;
    let second = match second {
        Some(selector) => resolve(world, reading, selector)?,
        None => world.indices_other_than(&first),
    };
    Ok((first, second))
}

/// Two sets of atoms can be told how they act on each other, or how they move relative to
/// each other, only if each has atoms and they share none.
pub fn require_two_separate_sets(first: &[usize], second: &[usize]) -> Result<()> {
    if first.is_empty() {
        return Err(Error::selector("the first set has no atoms"));
    }
    if second.is_empty() {
        return Err(Error::selector(
            "the second set has no atoms: nothing is left of the world outside the first",
        ));
    }
    if first.iter().any(|atom| second.contains(atom)) {
        return Err(Error::selector("the two sets share atoms"));
    }
    Ok(())
}

/// A pair of atoms that are not bonded, with how far their van der Waals spheres overlap.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Contact {
    pub atoms: [String; 2],
    pub distance: Length,
    /// The sum of the van der Waals radii of the two.
    pub vdw_sum: Length,
    /// Positive: the spheres overlap by this much.
    pub overlap: Length,
}

/// The closest pairs between two sets of atoms that are not bonded, the most overlapping
/// first, at most `at_most` of them.
pub fn contacts(
    world: &World,
    reading: &Reading,
    first: &[usize],
    second: &[usize],
    at_most: usize,
) -> Vec<Contact> {
    let mut found = Vec::new();
    for &i in first {
        for &j in second {
            // Where the sets share atoms, each pair is counted once.
            let counted_already = second.contains(&i) && j < i;
            if i == j || counted_already || reading.bonds.has(i, j) {
                continue;
            }
            let separation = bohr_to_angstrom(distance(world.positions[i], world.positions[j]));
            let radii = world.atoms[i].element.van_der_waals_radius_angstrom()
                + world.atoms[j].element.van_der_waals_radius_angstrom();
            found.push(Contact {
                atoms: [world.atoms[i].id.clone(), world.atoms[j].id.clone()],
                distance: Length::angstrom(separation),
                vdw_sum: Length::angstrom(radii),
                overlap: Length::angstrom(radii - separation),
            });
        }
    }
    sort_by_overlap(&mut found);
    found.truncate(at_most);
    found
}

fn sort_by_overlap(contacts: &mut [Contact]) {
    contacts.sort_by(|left, right| right.overlap.amount.total_cmp(&left.overlap.amount));
}

fn answer_contacts(
    world: &World,
    reading: &Reading,
    sets: Option<&(Selector, Option<Selector>)>,
) -> Result<Answer> {
    const LISTED: usize = 5;
    let found = match sets {
        Some((first, second)) => {
            let (first, second) = two_sets(world, reading, first, second.as_ref())?;
            // Two sets may share atoms here, but neither may be empty: one list as the only
            // argument is one set, and a set that is the whole world has nothing to touch.
            if first.is_empty() {
                return Err(Error::selector("the first set has no atoms"));
            }
            if second.is_empty() {
                return Err(Error::selector(
                    "the second set has no atoms: nothing is left of the world outside the \
                     first. For the contacts between two sets give two arguments",
                ));
            }
            contacts(world, reading, &first, &second, LISTED)
        }
        None => {
            // Between every two pieces.
            let pieces = &reading.pieces.list;
            let mut between_pieces = Vec::new();
            for (number, piece) in pieces.iter().enumerate() {
                for other in &pieces[number + 1..] {
                    between_pieces.extend(contacts(world, reading, piece, other, LISTED));
                }
            }
            sort_by_overlap(&mut between_pieces);
            between_pieces.truncate(LISTED);
            between_pieces
        }
    };
    Ok(Answer::with_rule(to_json(&found), CONTACT_RULE))
}

/// A calculation on some atoms of the world, with a charge and spin of their own, that leaves
/// the run alone.
fn compute_on_the_side(
    world: &World,
    side: &mut dyn Calculator,
    atoms: &[usize],
    charge: i64,
    unpaired: Option<i64>,
) -> Result<Computed> {
    let request = request_for(
        world,
        RequestOptions {
            atoms: Some(atoms),
            charge,
            unpaired,
            fresh: true,
            orbitals: false,
        },
    );
    side.compute(&request)
        .map_err(|failure| Error::calculator(format!("the calculator failed: {}", failure.message)))
}

/// The charge and the number of unpaired electrons of a part of the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PartState {
    pub charge: i64,
    pub unpaired: i64,
}

/// What the parts of some atoms are, read from one calculation of all of them together.
struct PartsReading {
    /// The calculation of all the atoms of the parts together.
    together: Computed,
    /// The atoms of that calculation, in its order.
    atoms: Vec<usize>,
    parts: Vec<PartState>,
}

impl PartsReading {
    /// Where an atom of the world is in the calculation of the parts together.
    fn position_of(&self, atom: usize) -> usize {
        self.atoms
            .iter()
            .position(|&index| index == atom)
            .expect("the atom is in one of the parts")
    }
}

/// The charge and the unpaired electrons of each of some parts of the world, with the
/// calculation of the whole world they were read from.
///
/// The electrons belong to the whole world, so the whole world is what tells how many of them
/// sit on a part: its Mulliken charges, summed over the part and rounded. If the parts are
/// all of the world, the last takes what is left, so that the charges add up to the charge
/// of the world.
pub fn states_of_parts(
    world: &World,
    side: &mut dyn Calculator,
    parts: &[&[usize]],
) -> Result<(Vec<PartState>, Computed)> {
    let everyone = world.present_indices();
    let whole_world =
        compute_on_the_side(world, side, &everyone, world.charge, Some(world.unpaired))?;
    let charge_in_the_world = |part: &[usize]| -> i64 {
        let sum: f64 = everyone
            .iter()
            .zip(&whole_world.charges)
            .filter(|(atom, _)| part.contains(atom))
            .map(|(_, charge)| charge)
            .sum();
        round_half_up(sum)
    };
    let mut charges: Vec<i64> = parts.iter().map(|part| charge_in_the_world(part)).collect();

    let atom_count: usize = parts.iter().map(|part| part.len()).sum();
    let are_the_whole_world = atom_count == everyone.len();
    if are_the_whole_world {
        if let Some((last, others)) = charges.split_last_mut() {
            *last = world.charge - others.iter().sum::<i64>();
        }
    }

    let mut states = Vec::new();
    for (part, charge) in parts.iter().zip(charges) {
        let elements: Vec<_> = part.iter().map(|&atom| world.atoms[atom].element).collect();
        states.push(PartState {
            charge,
            unpaired: electron_count(&elements, charge).rem_euclid(2),
        });
    }
    Ok((states, whole_world))
}

/// Reads the parts of some atoms, and computes those atoms together.
///
/// If the parts are only some of the world, they are computed together with the charge that
/// the whole world gives them: ammonium and a water beside a chloride are a cation, not a
/// neutral radical.
fn read_parts(
    world: &World,
    side: &mut dyn Calculator,
    parts: &[&[usize]],
) -> Result<PartsReading> {
    let mut atoms: Vec<usize> = parts.iter().flat_map(|part| part.iter().copied()).collect();
    atoms.sort_unstable();

    let (states, whole_world) = states_of_parts(world, side, parts)?;
    let are_the_whole_world = atoms.len() == world.present_count();
    let together = if are_the_whole_world {
        whole_world
    } else {
        // The parts on their own, without the rest of the world, with the charge they have
        // in it and the fewest unpaired electrons that charge allows.
        let charge_together: i64 = states.iter().map(|state| state.charge).sum();
        compute_on_the_side(world, side, &atoms, charge_together, None)?
    };
    Ok(PartsReading {
        together,
        atoms,
        parts: states,
    })
}

/// Rounds to the nearest whole number, a half going up.
fn round_half_up(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

/// How two sets of atoms act on each other.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Interaction {
    /// E(A + B) − E(A) − E(B): negative when they hold together.
    pub energy: Energy,
    /// The force between them along the line of their centres. Positive: it pushes them apart.
    pub force: Force,
    /// What the force does, in words: `pushes apart`, `pulls together`, `about zero`.
    pub force_in_words: &'static str,
    /// The charges the two sets were computed with on their own.
    pub charges: [i64; 2],
    pub unpaired: [i64; 2],
}

pub fn interaction(
    world: &World,
    side: &mut dyn Calculator,
    first: &[usize],
    second: &[usize],
) -> Result<Interaction> {
    require_two_separate_sets(first, second)?;

    let reading = read_parts(world, side, &[first, second])?;
    let (first_state, second_state) = (reading.parts[0], reading.parts[1]);
    let first_alone = compute_on_the_side(
        world,
        side,
        first,
        first_state.charge,
        Some(first_state.unpaired),
    )?;
    let second_alone = compute_on_the_side(
        world,
        side,
        second,
        second_state.charge,
        Some(second_state.unpaired),
    )?;

    let total_force_on = |atoms: &[usize]| -> Vec3 {
        atoms.iter().fold(ZERO, |sum, &atom| {
            add(sum, reading.together.forces[reading.position_of(atom)])
        })
    };
    let from_first_to_second = unit(subtract(
        centroid(&world.positions, second),
        centroid(&world.positions, first),
    ));
    let apart = (dot(total_force_on(second), from_first_to_second)
        - dot(total_force_on(first), from_first_to_second))
        / 2.0;

    const NOTICEABLE_FORCE: f64 = 0.0002;
    let in_a_word = if apart > NOTICEABLE_FORCE {
        "pushes apart"
    } else if apart < -NOTICEABLE_FORCE {
        "pulls together"
    } else {
        "about zero"
    };
    let energy = reading.together.energy - first_alone.energy - second_alone.energy;
    Ok(Interaction {
        energy: Energy::hartree_as_kcal_per_mol(energy),
        force: Force::atomic_as_kcal_per_mol_per_angstrom(apart),
        force_in_words: in_a_word,
        charges: [first_state.charge, second_state.charge],
        unpaired: [first_state.unpaired, second_state.unpaired],
    })
}

/// A set of atoms as one body: its mass, and where its centre of mass is and how it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CentreOfMass {
    pub mass: f64,
    pub position: Vec3,
    pub velocity: Vec3,
}

pub fn centre_of_mass(world: &World, atoms: &[usize], masses: &[f64]) -> CentreOfMass {
    let mut mass = 0.0;
    let mut position = ZERO;
    let mut velocity = ZERO;
    for &atom in atoms {
        mass += masses[atom];
        for axis in 0..3 {
            position[axis] += masses[atom] * world.positions[atom][axis];
            velocity[axis] += masses[atom] * world.velocities[atom][axis];
        }
    }
    CentreOfMass {
        mass,
        position: scale(position, 1.0 / mass),
        velocity: scale(velocity, 1.0 / mass),
    }
}

/// How two sets of atoms move relative to each other.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Collision {
    /// How far apart the centres of mass are.
    pub distance: Length,
    /// Positive: they approach.
    pub closing_speed: Velocity,
    /// The kinetic energy of the relative motion of the centres of mass.
    pub kinetic: Energy,
    /// The part of it along the line of the centres. Negative: they recede.
    pub kinetic_along_line: Energy,
    /// How far from the other's centre the motion aims. `None`: there is no relative motion.
    pub impact: Option<Length>,
    /// 3/2 kT at the thermostat's temperature, for scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thermal: Option<Energy>,
}

pub fn collision(world: &World, first: &[usize], second: &[usize]) -> Collision {
    let masses = world.masses();
    let a = centre_of_mass(world, first, &masses);
    let b = centre_of_mass(world, second, &masses);
    let separation = subtract(b.position, a.position);
    let relative_velocity = subtract(b.velocity, a.velocity);
    let reduced_mass = a.mass * b.mass / (a.mass + b.mass);

    // Positive when the two move apart.
    let speed_apart = dot(relative_velocity, unit(separation));
    let speed = length(relative_velocity);
    let direction_sign = if speed_apart > 0.0 {
        -1.0
    } else if speed_apart < 0.0 {
        1.0
    } else {
        0.0
    };
    let impact = (speed > 1e-12).then(|| length(cross(separation, relative_velocity)) / speed);
    let thermal = world.model.dynamics.thermostat.as_ref().map(|thermostat| {
        Energy::hartree_as_kcal_per_mol(1.5 * BOLTZMANN * thermostat.temperature_kelvin())
    });
    let kinetic = 0.5 * reduced_mass * speed * speed;
    let kinetic_along_line = 0.5 * reduced_mass * speed_apart * speed_apart * direction_sign;

    Collision {
        distance: Length::bohr_as_angstrom(length(separation)),
        closing_speed: Velocity::atomic(-speed_apart)
            .converted_to(VelocityUnit::AngstromPerPicosecond),
        kinetic: Energy::hartree_as_kcal_per_mol(kinetic),
        kinetic_along_line: Energy::hartree_as_kcal_per_mol(kinetic_along_line),
        impact: impact.map(Length::bohr_as_angstrom),
        thermal,
    }
}

fn answer_part(
    world: &World,
    reading: &Reading,
    side: &mut dyn Calculator,
    selector: &Selector,
) -> Result<Answer> {
    let part = resolve(world, reading, selector)?;
    let rest = world.indices_other_than(&part);
    if rest.is_empty() {
        let whole = PartState {
            charge: world.charge,
            unpaired: world.unpaired,
        };
        return Ok(Answer::with_rule(to_json(&whole), "the whole world"));
    }

    let parts = read_parts(world, side, &[&part, &rest])?;
    let still_bonded = reading
        .bonds
        .pairs()
        .any(|(first, second)| part.contains(&first) != part.contains(&second));
    Ok(Answer {
        warning: still_bonded
            .then(|| "the part is still bonded to the rest: the hint means little".to_string()),
        ..Answer::with_rule(to_json(&parts.parts[0]), PARTS_RULE)
    })
}

fn answer_energy(
    world: &World,
    calculation: Option<&Calculation>,
    side: &mut dyn Calculator,
) -> Result<Answer> {
    let mut potential = calculation.map(|calculation| calculation.potential_energy);
    let present = world.present_indices();
    if potential.is_none() && !present.is_empty() {
        // The world was changed since its energy was computed: compute it on the side.
        let computed =
            compute_on_the_side(world, side, &present, world.charge, Some(world.unpaired))?;
        let mut unused_forces = vec![ZERO; world.atom_count()];
        let wall_energy = add_wall(&world.model, &world.positions, &mut unused_forces, &present);
        potential = Some(computed.energy + wall_energy);
    }
    let kinetic = kinetic_energy(&world.velocities, &world.masses(), &present);
    let answer = json!({
        "potential": potential.map(Energy::hartree),
        "kinetic": Energy::hartree(kinetic),
        "total": potential.map(|energy| Energy::hartree(energy + kinetic)),
    });
    Ok(Answer::with_rule(
        answer,
        "potential: the calculator plus the wall",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calculator::Computed;
    use crate::integrate::tests::Springs;
    use crate::select::tests::ammonia_and_borane;

    fn calculators() -> Calculators {
        Calculators::from_factory(&|| Box::new(Springs::new()))
    }

    fn answer(world: &mut World, query: Value) -> Answer {
        let query = Query::from_json(&query).unwrap();
        ask(world, None, &mut calculators(), &query).unwrap()
    }

    /// The amount of an answer that is one quantity, which must be in this unit.
    fn amount(world: &mut World, query: Value, unit: &str) -> f64 {
        let found = answer(world, query).answer;
        assert_eq!(found["unit"], json!(unit), "{found}");
        found["amount"].as_f64().unwrap()
    }

    #[test]
    fn distances_and_angles_are_measured() {
        let mut world = ammonia_and_borane();
        let apart = amount(&mut world, json!(["distance", "N1", "B1"]), "A");
        assert!((apart - 3.2).abs() < 1e-12);
        let half = amount(&mut world, json!(["distance", "mid N1 B1", "B1"]), "A");
        assert!((half - 1.6).abs() < 1e-12);
        let angle = amount(&mut world, json!(["angle", "H4", "B1", "N1"]), "deg");
        assert!((angle - 90.0).abs() < 1e-9, "H4-B1-N1 is {angle}");
        // The test geometry is only roughly symmetric, so the lone pair is a little off.
        let lone_pair = amount(&mut world, json!(["axis_angle", "nh3.lp", "B1"]), "deg");
        assert!(
            lone_pair < 0.5,
            "the lone pair is {lone_pair} deg off the boron"
        );
    }

    #[test]
    fn positions_are_given_in_angstrom_by_atom() {
        let mut world = ammonia_and_borane();
        let found = answer(&mut world, json!(["position", "bh3"])).answer;
        assert_eq!(found["unit"], json!("A"), "one unit for all of them");
        let boron = &found["amount"]["B1"];
        assert!((boron[0].as_f64().unwrap() - 3.2).abs() < 1e-12, "{boron}");
        assert_eq!(found["amount"].as_object().unwrap().len(), 4);

        // What is read can be written back: a position is a point.
        let one = answer(&mut world, json!(["position", "H4"])).answer;
        let as_a_point = json!({ "unit": one["unit"], "amount": one["amount"]["H4"] });
        let back = amount(&mut world, json!(["distance", "H4", as_a_point]), "A");
        assert!(back < 1e-12);
    }

    #[test]
    fn bonds_and_pieces_are_read() {
        let mut world = ammonia_and_borane();
        assert_eq!(
            answer(&mut world, json!(["bonds", "N1"])).answer,
            json!([["N1", "H1"], ["N1", "H2"], ["N1", "H3"]])
        );
        assert_eq!(
            answer(&mut world, json!(["composition"])).answer,
            json!("H3N + BH3")
        );
        let bond = answer(&mut world, json!(["bond", "N1", "B1"]));
        assert_eq!(bond.answer, json!(false));
        assert!((bond.distance.unwrap().in_angstrom() - 3.2).abs() < 1e-12);
        let pieces = answer(&mut world, json!(["pieces"])).answer;
        assert_eq!(
            pieces[1],
            json!({ "formula": "BH3", "atoms": ["B1", "H4", "H5", "H6"] })
        );
    }

    #[test]
    fn near_lists_the_atoms_around_a_point_and_not_the_point_itself() {
        let mut world = ammonia_and_borane();
        let radius = json!({ "unit": "A", "amount": 1.5 });
        let near = answer(&mut world, json!(["near", "B1", radius])).answer;
        assert_eq!(near[0]["distance"]["unit"], json!("A"));
        let ids: Vec<&str> = near
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.len(), 3);
        assert!(ids.iter().all(|id| ["H4", "H5", "H6"].contains(id)));

        let bare = Query::from_json(&json!(["near", "B1", 1.5])).unwrap_err();
        assert!(
            bare.message
                .contains("near: the radius: a length is written with its unit"),
            "{}",
            bare.message
        );
    }

    #[test]
    fn contacts_come_most_overlapping_first() {
        let mut world = ammonia_and_borane();
        let contacts = answer(&mut world, json!(["contacts", "nh3", "bh3"])).answer;
        let list = contacts.as_array().unwrap();
        assert_eq!(list.len(), 5);
        assert_eq!(list[0]["atoms"], json!(["N1", "B1"]));
        let overlaps: Vec<f64> = list
            .iter()
            .map(|item| item["overlap"]["amount"].as_f64().unwrap())
            .collect();
        assert!(overlaps.windows(2).all(|pair| pair[0] >= pair[1]));
    }

    #[test]
    fn a_query_is_refused_in_words() {
        let unknown = Query::from_json(&json!(["weight", "N1"])).unwrap_err();
        assert!(
            unknown.message.contains("unknown query \"weight\""),
            "{}",
            unknown.message
        );
        let short = Query::from_json(&json!(["distance", "N1"])).unwrap_err();
        assert!(
            short.message.contains("needs a point as argument 2"),
            "{}",
            short.message
        );
        let long = Query::from_json(&json!(["composition", "N1"])).unwrap_err();
        assert!(
            long.message.contains("takes 0 arguments"),
            "{}",
            long.message
        );
        assert!(Query::from_json(&json!("distance")).is_err());
    }

    #[test]
    fn a_collision_tells_how_two_sets_move() {
        let mut world = ammonia_and_borane();
        // The borane moves towards the ammonia along -x.
        for atom in 4..8 {
            world.velocities[atom] = [-1e-4, 0.0, 0.0];
        }
        let found = answer(&mut world, json!(["collision", "nh3", "bh3"])).answer;
        assert_eq!(found["closing_speed"]["unit"], json!("A_ps"));
        assert!(found["closing_speed"]["amount"].as_f64().unwrap() > 0.0);
        assert_eq!(found["kinetic_along_line"]["unit"], json!("kcal_mol"));
        assert!(found["kinetic_along_line"]["amount"].as_f64().unwrap() > 0.0);
        assert!(found["impact"]["amount"].as_f64().unwrap() < 1.0);
        assert!(found["thermal"]["amount"].as_f64().unwrap() > 0.0);
    }

    #[test]
    fn two_sets_must_each_have_atoms_and_share_none() {
        let mut world = ammonia_and_borane();
        let mut refusal = |query: Value| {
            let query = Query::from_json(&query).unwrap();
            let refused = ask(&mut world, None, &mut calculators(), &query);
            refused.unwrap_err().message
        };
        // The whole world against the rest of it: there is no rest.
        let nothing_left = refusal(json!(["collision", "all"]));
        assert!(
            nothing_left.contains("the second set has no atoms"),
            "{nothing_left}"
        );
        let shared = refusal(json!(["collision", "nh3", "N1"]));
        assert_eq!(shared, "the two sets share atoms");
        let empty = refusal(json!(["collision", "H bonded to H1", "bh3"]));
        assert_eq!(empty, "the first set has no atoms");
        assert_eq!(refusal(json!(["interaction", "all"])), nothing_left);
    }

    /// Springs for the forces, with a charge of +0.9 on every nitrogen, and a record of the
    /// charge each calculation was asked to have.
    struct ChargedNitrogen {
        springs: Springs,
        asked_charges: std::sync::Arc<std::sync::Mutex<Vec<(usize, i64)>>>,
    }

    impl Calculator for ChargedNitrogen {
        fn compute(
            &mut self,
            request: &crate::calculator::Request,
        ) -> std::result::Result<Computed, crate::calculator::Failure> {
            let mut computed = self.springs.compute(request)?;
            for (charge, &atomic_number) in computed.charges.iter_mut().zip(&request.atomic_numbers)
            {
                if atomic_number == 7 {
                    *charge = 0.9;
                }
            }
            let atom_count = request.atomic_numbers.len();
            self.asked_charges
                .lock()
                .unwrap()
                .push((atom_count, request.charge));
            Ok(computed)
        }
    }

    #[test]
    fn parts_of_a_charged_world_keep_the_charge_the_world_gives_them() {
        let mut world = ammonia_and_borane();
        world.charge = 1;
        let asked_charges = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let record = asked_charges.clone();
        let mut calculators = Calculators::from_factory(&move || {
            Box::new(ChargedNitrogen {
                springs: Springs::new(),
                asked_charges: record.clone(),
            })
        });

        // Two atoms of the eight: the nitrogen, which holds the charge, and one hydrogen.
        let query = Query::from_json(&json!(["interaction", "N1", "H1"])).unwrap();
        let found = ask(&mut world, None, &mut calculators, &query).unwrap();
        assert_eq!(found.answer["charges"], json!([1, 0]));

        // The whole world is asked first, with its charge; then the two together, with the
        // charge they have in it, and each alone.
        let asked = asked_charges.lock().unwrap().clone();
        assert_eq!(asked, [(8, 1), (2, 1), (1, 1), (1, 0)]);
    }

    #[test]
    fn the_world_and_the_model_can_be_asked_for() {
        let mut world = ammonia_and_borane();
        let found = answer(&mut world, json!(["world"])).answer;
        assert_eq!(found["charge"], json!(0));
        assert_eq!(found["unpaired"], json!(0));
        assert_eq!(found["atoms"][0], json!({ "id": "N1", "element": "N" }));
        assert_eq!(found["atoms"].as_array().unwrap().len(), 8);
        assert_eq!(
            found["fragments"][1],
            json!({ "name": "bh3", "atoms": ["B1", "H4", "H5", "H6"] })
        );
        assert_eq!(found["gone"], json!([]));

        let model = answer(&mut world, json!(["model"])).answer;
        assert_eq!(
            model["dynamics"]["thermostat"]["temperature"],
            json!({ "unit": "K", "amount": 300.0 })
        );
    }

    #[test]
    fn contacts_of_one_set_that_is_everything_are_refused() {
        let mut world = ammonia_and_borane();
        let between = answer(&mut world, json!(["contacts", "nh3", "bh3"])).answer;
        assert_eq!(between.as_array().unwrap().len(), 5);

        // One list is one set, and here it is the whole world.
        let query = Query::from_json(&json!(["contacts", ["nh3", "bh3"]])).unwrap();
        let refused = ask(&mut world, None, &mut calculators(), &query).unwrap_err();
        assert!(
            refused.message.contains("give two arguments"),
            "{}",
            refused.message
        );
    }

    #[test]
    fn what_is_said_of_an_answer_beforehand_is_what_the_answer_is() {
        let mut world = ammonia_and_borane();
        // The borane moves, so that the collision has every one of its fields.
        for atom in 4..8 {
            world.velocities[atom] = [-1e-4, 1e-5, 0.0];
        }
        let fits = |value: &Value, part: Part| match part {
            Part::Quantity(measures) => {
                let found = crate::quantity::in_engine_units(value);
                found.map(|(kind, _)| kind) == Some(measures)
            }
            Part::Number => value.is_number(),
            Part::Other => crate::quantity::in_engine_units(value).is_none(),
        };

        let queries = [
            json!(["distance", "N1", "B1"]),
            json!(["angle", "H1", "N1", "B1"]),
            json!(["dihedral", "H1", "N1", "B1", "H4"]),
            json!(["axis_angle", "nh3.lp", "B1"]),
            json!(["temperature"]),
            json!(["bond", "N1", "B1"]),
            json!(["composition"]),
            json!(["interaction", "nh3", "bh3"]),
            json!(["collision", "nh3", "bh3"]),
            json!(["charges", "nh3"]),
            json!(["part", "nh3"]),
            json!(["energy"]),
            json!(["world"]),
        ];
        for written in queries {
            let query = Query::from_json(&written).unwrap();
            let found = ask(&world, None, &mut calculators(), &query)
                .unwrap()
                .answer;
            match query.shape() {
                Shape::One(part) => assert!(fits(&found, part), "{written}: {found}"),
                Shape::Fields(fields) => {
                    let said: Vec<&str> = fields.iter().map(|(name, _)| *name).collect();
                    let there: Vec<&str> = found
                        .as_object()
                        .unwrap()
                        .keys()
                        .map(String::as_str)
                        .collect();
                    assert_eq!(there, said, "{written}");
                    for (name, part) in fields {
                        assert!(fits(&found[*name], *part), "{written}.{name}: {found}");
                    }
                }
                Shape::ByAtom(part) => {
                    for (id, value) in found.as_object().unwrap() {
                        assert!(fits(value, part), "{written}.{id}: {found}");
                    }
                }
                Shape::Unknown => {}
            }
        }
    }

    #[test]
    fn at_rest_there_is_no_impact_parameter() {
        let mut world = ammonia_and_borane();
        let found = answer(&mut world, json!(["collision", "nh3", "bh3"])).answer;
        assert_eq!(found["impact"], Value::Null);
        assert_eq!(
            found["kinetic"],
            json!({ "unit": "kcal_mol", "amount": 0.0 })
        );
    }

    #[test]
    fn the_energy_of_a_changed_world_is_computed_on_the_side() {
        let mut world = ammonia_and_borane();
        let energy = answer(&mut world, json!(["energy"])).answer;
        assert!(energy["potential"]["amount"].as_f64().unwrap() > 0.0);
        assert_eq!(energy["kinetic"], json!({ "unit": "Eh", "amount": 0.0 }));
    }

    #[test]
    fn the_energy_that_was_computed_is_not_computed_again() {
        let mut world = ammonia_and_borane();
        let computed = Calculation {
            forces: vec![ZERO; 8],
            potential_energy: -7.5,
        };
        let query = Query::from_json(&json!(["energy"])).unwrap();
        let found = ask(&mut world, Some(&computed), &mut calculators(), &query).unwrap();
        assert_eq!(
            found.answer["potential"],
            json!({ "unit": "Eh", "amount": -7.5 })
        );
    }

    #[test]
    fn rounding_takes_a_half_up() {
        assert_eq!(round_half_up(0.5), 1);
        assert_eq!(round_half_up(-0.5), 0);
        assert_eq!(round_half_up(-0.51), -1);
        assert_eq!(round_half_up(0.49), 0);
    }
}
