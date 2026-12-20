//! Queries: what the engine answers about the world as it is now.
//!
//! A query is written as an object: which question it is, and its arguments by name,
//! `{ "query": "distance", "from": "N1", "to": "B1" }`. The arguments that name places are
//! selectors, points and axes (see [`crate::select`]). Every kind of query is in one list,
//! [`QUERIES`], with what it asks, the fields it takes and what it answers: a query is read
//! by that list, and an agent is shown it. The answer says, where the engine had to
//! interpret the world, by what rule it did so. Every amount in an answer is a
//! quantity with its unit (see [`crate::quantity`]).
//!
//! Queries that need a calculation (the interaction of two parts, charges, the energy of a
//! world that was just changed) take it from the side calculator, which starts each from
//! scratch. The run's calculator keeps its own history, and no answer depends on what was
//! asked before. A calculation made for one question is kept for the next that needs it,
//! while the atoms it was made for are where they were (see [`crate::calculations`]).

use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;

use crate::bonds::{composition, formula, BOND_RULE};
use crate::calculations::SideCalculations;
use crate::calculator::{Calculators, Computed};
use crate::electron_queries::{
    self, BondOrderOfPair, DipoleFound, LevelsFound, OrbitalFound, WhichLevel,
};
use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::integrate::{add_wall, kinetic_energy, temperature, Calculation};
use crate::quantity::{
    Angle, Energy, Force, Length, LengthUnit, Quantity, Temperature, Velocity, VelocityUnit,
};
use crate::select::{
    atoms_of_point, axis, point, resolve, resolve_one, resolve_some, Axis, AxisSpec, PointSpec,
    Reading, Selector, AXIS, POINT, SELECTOR,
};
use crate::shape::{AmountShape, Definition, Described, Field, Kind};
use crate::units::{bohr_to_angstrom, electron_count, BOLTZMANN};
use crate::vector::{
    add, angle_between, centroid, cross, distance, dot, length, scale, subtract, unit, Vec3, ZERO,
};
use crate::world::{Moment, World};

const CONTACT_RULE: &str = "van der Waals radii: Bondi, Alvarez for the rest, 2.0 A where neither \
     has one; bonded pairs left out";
const PARTS_RULE: &str = "charges of the parts: the Mulliken charges of the whole world, summed \
     over each part and rounded; unpaired electrons: the spin the whole world has on the atoms \
     of the part, to the nearest number its electron count allows (0 or 1 by the parity of the \
     count where the world has no unpaired electrons or the calculator cannot tell the spins)";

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
    /// Where an axis starts and which way it points.
    AxisDirection(AxisSpec),
    /// Whether two atoms are bonded.
    Bond(Selector, Selector),
    /// The bonded pairs: all of them, or those that touch a selector.
    Bonds(Option<Selector>),
    /// The formulas of the fragments.
    Composition,
    /// Each fragment with its formula and atoms.
    Fragments,
    /// The atoms within a radius of a point.
    Near(PointSpec, Length),
    /// The closest non-bonded pairs: between two sets, or between the fragments.
    Contacts(Option<(Selector, Option<Selector>)>),
    /// The interaction energy of two sets (the second defaults to the rest).
    Interaction(Selector, Option<Selector>),
    /// The relative motion of two sets (the second defaults to the rest).
    Collision(Selector, Option<Selector>),
    /// The Mulliken charges of the chosen atoms.
    Charges(Selector),
    /// The charge and unpaired electrons a part would have if it were taken away.
    Part(Selector),
    /// The levels of the electrons: of the world, or of some of its atoms on their own.
    Levels(Option<Selector>),
    /// What one level is made of: a level of the world, or of some of its atoms on their
    /// own.
    Orbital(WhichLevel, Option<Selector>),
    /// The bond order of two atoms.
    BondOrder(Selector, Selector),
    /// The bond orders: of every pair that shares electrons, or of those that touch a
    /// selector.
    BondOrders(Option<Selector>),
    /// The spin on the chosen atoms.
    Spins(Selector),
    /// The dipole moment of the world.
    Dipole,
    Energy,
    Temperature,
    /// What the world has: its charge, its unpaired electrons and its atoms.
    World,
    /// The model the world is computed with, as it stands now.
    Model,
    /// The run: its state, when it started, the events that happened and those waited for.
    /// A session answers it; a condition of an event cannot ask it.
    Status,
    /// The calculator of the world: which it is, its settings as they stand, and what each
    /// setting means. A session answers it.
    Calculator,
    /// The names of the molecules an `add` may name. A session answers it.
    Molecules,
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
            Query::AxisDirection(_) => "axis_direction",
            Query::Bond(..) => "bond",
            Query::Bonds(_) => "bonds",
            Query::Composition => "composition",
            Query::Fragments => "fragments",
            Query::Near(..) => "near",
            Query::Contacts(_) => "contacts",
            Query::Interaction(..) => "interaction",
            Query::Collision(..) => "collision",
            Query::Charges(_) => "charges",
            Query::Part(_) => "part",
            Query::Levels(_) => "levels",
            Query::Orbital(..) => "orbital",
            Query::BondOrder(..) => "bond_order",
            Query::BondOrders(_) => "bond_orders",
            Query::Spins(_) => "spins",
            Query::Dipole => "dipole",
            Query::Energy => "energy",
            Query::World => "world",
            Query::Model => "model",
            Query::Status => "status",
            Query::Calculator => "calculator",
            Query::Molecules => "molecules",
            Query::Temperature => "temperature",
        }
    }

    /// The ids of atoms the query names.
    pub fn names(&self) -> Vec<&str> {
        let mut names = Vec::new();
        match self {
            Query::Position(selector)
            | Query::Charges(selector)
            | Query::Part(selector)
            | Query::Spins(selector) => {
                selector.collect_names(&mut names);
            }
            Query::Distance(first, second) => {
                first.collect_names(&mut names);
                second.collect_names(&mut names);
            }
            Query::Angle(first, vertex, second) => {
                for point in [first, vertex, second] {
                    point.collect_names(&mut names);
                }
            }
            Query::Dihedral(a, b, c, d) => {
                for point in [a, b, c, d] {
                    point.collect_names(&mut names);
                }
            }
            Query::AxisAngle(axis, toward) => {
                axis.collect_names(&mut names);
                toward.collect_names(&mut names);
            }
            Query::AxisDirection(axis) => axis.collect_names(&mut names),
            Query::Bond(first, second) | Query::BondOrder(first, second) => {
                first.collect_names(&mut names);
                second.collect_names(&mut names);
            }
            Query::Bonds(selector)
            | Query::BondOrders(selector)
            | Query::Levels(selector)
            | Query::Orbital(_, selector) => {
                if let Some(selector) = selector {
                    selector.collect_names(&mut names);
                }
            }
            Query::Near(centre, _) => centre.collect_names(&mut names),
            Query::Contacts(sets) => {
                if let Some((first, second)) = sets {
                    first.collect_names(&mut names);
                    if let Some(second) = second {
                        second.collect_names(&mut names);
                    }
                }
            }
            Query::Interaction(first, second) | Query::Collision(first, second) => {
                first.collect_names(&mut names);
                if let Some(second) = second {
                    second.collect_names(&mut names);
                }
            }
            Query::Composition
            | Query::Fragments
            | Query::Dipole
            | Query::Energy
            | Query::Temperature
            | Query::World
            | Query::Model
            | Query::Status
            | Query::Calculator
            | Query::Molecules => {}
        }
        names
    }

    /// What the answer is, as far as a condition of an event is concerned. It is told
    /// before asking, so an event is checked against it when it is read. It comes from the
    /// table the answer is described by ([`QueryKind::answer_kind`]), which is also the
    /// schema an agent is shown and what a condition reads its value by ([`fact_of`]).
    pub fn shape(&self) -> Shape {
        let is_about_the_session = matches!(
            self,
            Query::Model | Query::Status | Query::Calculator | Query::Molecules
        );
        if is_about_the_session {
            return Shape::NotForConditions;
        }
        match self.described().answer_kind {
            Kind::Object(fields) => Shape::Fields(
                fields
                    .iter()
                    .map(|field| (field.name, part_of(&field.kind)))
                    .collect(),
            ),
            Kind::Map(of_each) => Shape::ByAtom(part_of(of_each)),
            one => Shape::One(part_of(&one)),
        }
    }

    /// What the list of queries says of this kind of query.
    pub fn described(&self) -> &'static QueryKind {
        let name = self.kind();
        let found = QUERIES.iter().find(|kind| kind.name == name);
        found.expect("every query that is read is in the list")
    }
}

/// What an answer, or a field of one, is to a condition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// An amount of something: what it measures, as a unit says it (`"a length"`).
    Quantity(&'static str),
    /// A plain number: a charge, a count.
    Number,
    /// Yes or no.
    YesNo,
    /// A text: a composition.
    Text,
    /// A list, or a whole object: nothing a condition can compare.
    Other,
}

/// What the answer of a query looks like.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// The answer is one thing.
    One(Part),
    /// The answer is an object with these fields.
    Fields(Vec<(&'static str, Part)>),
    /// The answer is an object with a field for each atom it was asked about, by its id.
    ByAtom(Part),
    /// The answer is about the session, and a condition of an event cannot ask for it.
    NotForConditions,
}

/// What a condition reads out of an answer: the answer itself, or one field of it.
#[derive(Clone, Debug, PartialEq)]
pub enum Fact {
    /// An amount, in the engine's own unit of its kind.
    Quantity {
        measures: &'static str,
        amount: f64,
    },
    Number(f64),
    YesNo(bool),
    Text(String),
    /// There is no such value now: two bodies at rest have no impact parameter, a world
    /// without a thermostat has no thermal energy. Nothing is wrong; no comparison holds.
    Absent,
    /// A list or a whole object.
    Other,
}

/// What a written value is to a condition: a quantity in the engine's own unit of its
/// kind, a number, a yes or no, a text. What is not there is absent.
fn fact_in(written: Option<&Value>) -> Fact {
    match written {
        None | Some(Value::Null) => Fact::Absent,
        Some(Value::Bool(yes)) => Fact::YesNo(*yes),
        Some(Value::String(text)) => Fact::Text(text.clone()),
        Some(Value::Number(number)) => match number.as_f64() {
            Some(number) => Fact::Number(number),
            None => Fact::Other,
        },
        Some(written) => match crate::quantity::in_engine_units(written) {
            Some((measures, amount)) => Fact::Quantity { measures, amount },
            None => Fact::Other,
        },
    }
}

/// What a condition gets from an answer as it is written: the answer itself, or the field
/// of it that the condition names. `kind` is what the answer is, by the list of queries.
/// A field the answer does not have is refused; that is a mistake of whoever named it.
pub fn fact_of(
    answer: &Value,
    kind: &Kind,
    field: Option<&str>,
) -> std::result::Result<Fact, String> {
    match (kind, field) {
        // The whole of an object: nothing can be compared with it.
        (Kind::Object(_) | Kind::Map(_), None) => Ok(Fact::Other),
        (Kind::Object(fields), Some(name)) => {
            let is_a_field = fields.iter().any(|field| field.name == name);
            if !is_a_field {
                let names: Vec<&str> = fields.iter().map(|field| field.name).collect();
                return Err(format!(
                    "the answer has no field \"{name}\"; it has: {}",
                    names.join(", ")
                ));
            }
            Ok(fact_in(answer.get(name)))
        }
        // By atom: an atom that is not among those asked about now has nothing to give.
        // That the name is an atom at all is checked when the run starts.
        (Kind::Map(_), Some(id)) => Ok(fact_in(answer.get(id))),
        (_, None) => Ok(fact_in(Some(answer))),
        (_, Some(field)) => Err(format!("the answer has no fields, and no \"{field}\"")),
    }
}

/// What a kind of value is to a condition.
fn part_of(kind: &Kind) -> Part {
    match kind {
        Kind::Quantity {
            measures,
            amount: AmountShape::Number,
            ..
        } => Part::Quantity(measures),
        Kind::Number | Kind::Integer | Kind::Count => Part::Number,
        Kind::YesNo => Part::YesNo,
        Kind::Text | Kind::OneOf(_) => Part::Text,
        Kind::OrNull(inner) => part_of(inner),
        _ => Part::Other,
    }
}

/// One kind of query: what it is called, what it asks, the fields it takes, what it answers.
pub struct QueryKind {
    pub name: &'static str,
    /// What the query asks, in words for whoever chooses one.
    pub about: &'static str,
    /// What the answer is, in words.
    pub answer: &'static str,
    /// What the answer is written as.
    pub answer_kind: Kind,
    /// The fields of the query as it is written: `query`, which names it, then its arguments.
    pub fields: &'static [Field],
    /// Arguments that make sense in a world of ammonia (`nh3`) and borane (`bh3`), as JSON.
    pub example: &'static str,
}

impl QueryKind {
    /// The arguments of the query: its fields without the one that names it.
    pub fn arguments(&self) -> &'static [Field] {
        &self.fields[1..]
    }
}

/// The field that says which query an object is: `"query": "distance"`.
const fn named(name: &'static [&'static str]) -> Field {
    Field::required("query", Kind::OneOf(name), "which question this is")
}

const SECOND_SET: &str = "the other set; not written: every atom that is not in `of`";

/// The field of `levels` and `orbital` that asks for some atoms without the rest.
const ON_THEIR_OWN: Field = Field::optional(
    "of",
    Kind::Defined(&SELECTOR),
    "the atoms whose levels these are, computed on their own without the rest of the world: \
     a molecule, a part of one, an atom; not written: the whole world",
);

const CONTACT: &[Field] = &[
    Field::required(
        "atoms",
        Kind::ListOf(&Kind::Text, 2),
        "the ids of the two atoms",
    ),
    Field::required("distance", <Length>::KIND, "how far apart they are"),
    Field::required(
        "vdw_sum",
        <Length>::KIND,
        "the sum of their van der Waals radii",
    ),
    Field::required(
        "overlap",
        <Length>::KIND,
        "how far the two spheres overlap: above zero is a clash, below zero a gap",
    ),
];

/// How a contact is written.
pub const CONTACTS: Kind = Kind::List(&Kind::Object(CONTACT));

/// How the answer of `interaction` is written.
pub const INTERACTION: &[Field] = &[
    Field::required(
        "energy",
        <Energy>::KIND,
        "the energy of the two together less that of each alone: negative when they hold \
         together",
    ),
    Field::required(
        "force",
        <Force>::KIND,
        "the force between them along the line of their centres: positive pushes them apart",
    ),
    Field::required(
        "force_in_words",
        Kind::OneOf(&["pushes apart", "pulls together", "about zero"]),
        "what the force does",
    ),
    Field::required(
        "charges",
        Kind::ListOf(&Kind::Integer, 2),
        "the charge each of the two sets was computed with on its own",
    ),
    Field::required(
        "unpaired",
        Kind::ListOf(&Kind::Integer, 2),
        "the unpaired electrons each was computed with on its own",
    ),
];

/// How the answer of `collision` is written.
pub const COLLISION: &[Field] = &[
    Field::required(
        "distance",
        <Length>::KIND,
        "how far apart the centres of mass are",
    ),
    Field::required(
        "closing_speed",
        <Velocity>::KIND,
        "how quickly they approach; negative: they recede",
    ),
    Field::required(
        "kinetic",
        <Energy>::KIND,
        "the kinetic energy of the relative motion of the centres of mass",
    ),
    Field::required(
        "kinetic_along_line",
        <Energy>::KIND,
        "the part of it along the line of the centres; negative: they recede",
    ),
    Field::required(
        "impact",
        Kind::OrNull(&<Length>::KIND),
        "how far from the other's centre the motion aims; null: they do not move relative to \
         each other",
    ),
    Field::optional(
        "thermal",
        <Energy>::KIND,
        "3/2 kT at the thermostat's temperature, for scale; not there without a thermostat",
    ),
];

const AXIS_FOUND: &[Field] = &[
    Field::required(
        "from",
        <Length<Vec3>>::KIND,
        "the point the axis starts from",
    ),
    Field::required(
        "direction",
        Kind::ListOf(&Kind::Number, 3),
        "which way it points: a vector of length one",
    ),
    Field::required(
        "two_sided",
        Kind::YesNo,
        "true: the axis has no preferred end (the normal of a plane), and the opposite \
         direction is as good",
    ),
];

const PART: &[Field] = &[
    Field::required(
        "charge",
        Kind::Integer,
        "the charge the part would leave with",
    ),
    Field::required(
        "unpaired",
        Kind::Integer,
        "the unpaired electrons it would leave with: the spin the world has on its atoms, to \
         the nearest number its electron count allows",
    ),
];

const ENERGIES: &[Field] = &[
    Field::required(
        "potential",
        <Energy>::KIND,
        "the calculator's energy plus the wall's",
    ),
    Field::required(
        "kinetic",
        <Energy>::KIND,
        "the energy of the motion of the atoms",
    ),
    Field::required("total", <Energy>::KIND, "the two together"),
];

const WORLD_ATOM: &[Field] = &[
    Field::required("id", Kind::Text, "the id of the atom"),
    Field::required("element", Kind::Element, "its element"),
];

/// How the answer of `world` is written.
pub const WORLD: &[Field] = &[
    Field::required("charge", Kind::Integer, "the charge of the whole world"),
    Field::required("unpaired", Kind::Integer, "its unpaired electrons"),
    Field::required(
        "atoms",
        Kind::List(&Kind::Object(WORLD_ATOM)),
        "the atoms that are in the world",
    ),
    Field::required(
        "gone",
        Kind::List(&Kind::Text),
        "the ids of the atoms that have left",
    ),
];

const FRAGMENT: &[Field] = &[
    Field::required("formula", Kind::Text, "the formula of the fragment"),
    Field::required("atoms", Kind::List(&Kind::Text), "the ids of its atoms"),
];

const NEAR_ATOM: &[Field] = &[
    Field::required("id", Kind::Text, "the id of the atom"),
    Field::required("distance", <Length>::KIND, "how far it is from the point"),
];

/// How the answer of `status` is written: the state of the run, and its events.
pub const STATUS: &[Field] = &[
    crate::run::STATE[0],
    crate::run::STATE[1],
    crate::run::STATE[2],
    Field::required("started", Moment::KIND, "the boundary the run started at"),
    Field::required(
        "happened",
        Kind::Map(&Moment::KIND),
        "the events that have happened, by name, each with its moment",
    ),
    Field::required(
        "waiting_for",
        Kind::List(&Kind::Text),
        "the names of the events still looked for",
    ),
];

const CALCULATOR: &[Field] = &[
    Field::required("name", Kind::Text, "which calculator it is"),
    Field::required("about", Kind::Text, "what it is"),
    Field::required("settings", Kind::Anything, "its settings as they stand"),
    Field::required(
        "may_be_set",
        Kind::Anything,
        "the settings there are, as a JSON Schema: what each takes and means",
    ),
    Field::required(
        "engine_has",
        Kind::List(&Kind::Text),
        "the names of the calculators the engine has, one of which a scenario names",
    ),
];

/// Every kind of query there is.
pub const QUERIES: &[QueryKind] = &[
    QueryKind {
        name: "world",
        about: "What the world has: read this first, to learn the names before using them.",
        answer: "what the world has",
        answer_kind: Kind::Object(WORLD),
        fields: &[named(&["world"])],
        example: "{}",
    },
    QueryKind {
        name: "position",
        about: "Where atoms are.",
        answer: "where each atom is, by its id, in A",
        answer_kind: <Length<ByAtom<Vec3>>>::KIND,
        fields: &[
            named(&["position"]),
            Field::required("of", Kind::Defined(&SELECTOR), "the atoms"),
        ],
        example: "{ \"of\": { \"fragment_of\": \"N1\" } }",
    },
    QueryKind {
        name: "distance",
        about: "The distance between two points.",
        answer: "the distance, in A",
        answer_kind: <Length>::KIND,
        fields: &[
            named(&["distance"]),
            Field::required("from", Kind::Defined(&POINT), "one point"),
            Field::required("to", Kind::Defined(&POINT), "the other point"),
        ],
        example: "{ \"from\": \"N1\", \"to\": \"B1\" }",
    },
    QueryKind {
        name: "angle",
        about: "The angle at a point between the directions to two others.",
        answer: "the angle, in deg",
        answer_kind: <Angle>::KIND,
        fields: &[
            named(&["angle"]),
            Field::required("from", Kind::Defined(&POINT), "the point one side goes to"),
            Field::required("at", Kind::Defined(&POINT), "the point the angle is at"),
            Field::required(
                "to",
                Kind::Defined(&POINT),
                "the point the other side goes to",
            ),
        ],
        example: "{ \"from\": \"H1\", \"at\": \"N1\", \"to\": \"H2\" }",
    },
    QueryKind {
        name: "dihedral",
        about: "The dihedral angle of four points: the turn about the line from the second to \
                the third.",
        answer: "the angle, in deg",
        answer_kind: <Angle>::KIND,
        fields: &[
            named(&["dihedral"]),
            Field::required(
                "points",
                Kind::ListOf(&Kind::Defined(&POINT), 4),
                "the four points, in order",
            ),
        ],
        example: "{ \"points\": [\"H1\", \"N1\", \"B1\", \"H4\"] }",
    },
    QueryKind {
        name: "axis_angle",
        about: "The angle between an axis and the direction from where it starts to a point: \
                zero when the axis points at it.",
        answer: "the angle, in deg",
        answer_kind: <Angle>::KIND,
        fields: &[
            named(&["axis_angle"]),
            Field::required("axis", Kind::Defined(&AXIS), "the axis"),
            Field::required("to", Kind::Defined(&POINT), "the point"),
        ],
        example: "{ \"axis\": { \"lone_pair_of\": \"N1\" }, \"to\": \"B1\" }",
    },
    QueryKind {
        name: "axis_direction",
        about: "Where an axis starts and which way it points: the axis itself, as `orient` \
                and `axis_angle` take it.",
        answer: "the point it starts from (in A), its direction and whether its two ends \
                 are equal",
        answer_kind: Kind::Object(AXIS_FOUND),
        fields: &[
            named(&["axis_direction"]),
            Field::required("axis", Kind::Defined(&AXIS), "the axis"),
        ],
        example: "{ \"axis\": { \"lone_pair_of\": \"N1\" } }",
    },
    QueryKind {
        name: "bond",
        about: "Whether two atoms are bonded, by the engine's rule of distances.",
        answer: "whether they are bonded",
        answer_kind: Kind::YesNo,
        fields: &[
            named(&["bond"]),
            Field::required(
                "between",
                Kind::ListOf(&Kind::Defined(&SELECTOR), 2),
                "the two atoms: each of the two selectors must name exactly one atom",
            ),
        ],
        example: "{ \"between\": [\"N1\", \"B1\"] }",
    },
    QueryKind {
        name: "bonds",
        about: "The bonded pairs of atoms.",
        answer: "the bonded pairs, each as the ids of its two atoms",
        answer_kind: Kind::List(&Kind::ListOf(&Kind::Text, 2)),
        fields: &[
            named(&["bonds"]),
            Field::optional(
                "of",
                Kind::Defined(&SELECTOR),
                "only the bonds that touch these atoms; not written: all bonds",
            ),
        ],
        example: "{ \"of\": \"N1\" }",
    },
    QueryKind {
        name: "composition",
        about: "The formulas of the fragments the world is in now.",
        answer: "the formulas, like \"H3N + BH3\"",
        answer_kind: Kind::Text,
        fields: &[named(&["composition"])],
        example: "{}",
    },
    QueryKind {
        name: "fragments",
        about: "The fragments the world is in now, each with its formula and its atoms. A \
                fragment is the atoms that bonds join together: a molecule, an ion, a radical, \
                or an atom on its own. It is read from the bonds each time and has no name: \
                name it by one of its atoms, { fragment_of: \"N1\" }.",
        answer: "the fragments",
        answer_kind: Kind::List(&Kind::Object(FRAGMENT)),
        fields: &[named(&["fragments"])],
        example: "{}",
    },
    QueryKind {
        name: "near",
        about: "The atoms within a radius of a point.",
        answer: "the atoms, the nearest first",
        answer_kind: Kind::List(&Kind::Object(NEAR_ATOM)),
        fields: &[
            named(&["near"]),
            Field::required("point", Kind::Defined(&POINT), "the centre"),
            Field::required("within", <Length>::KIND, "the radius"),
        ],
        example: "{ \"point\": \"B1\", \"within\": { \"unit\": \"A\", \"amount\": 2.5 } }",
    },
    QueryKind {
        name: "contacts",
        about: "The closest pairs of atoms that are not bonded, with how far they overlap: \
                between the molecules of the world, or between two sets.",
        answer: "the pairs, the most overlapping first",
        answer_kind: CONTACTS,
        fields: &[
            named(&["contacts"]),
            Field::optional(
                "of",
                Kind::Defined(&SELECTOR),
                "one set of atoms; not written: between the molecules of the world",
            ),
            Field::optional("with", Kind::Defined(&SELECTOR), SECOND_SET),
        ],
        example: "{ \"of\": { \"fragment_of\": \"N1\" }, \"with\": { \"fragment_of\": \"B1\" } }",
    },
    QueryKind {
        name: "interaction",
        about: "How two sets of atoms interact: the energy of the two together less that of \
                each alone, and the force between them. It costs up to four calculations: \
                one made already for atoms that have not moved since is not made again.",
        answer: "how the two interact",
        answer_kind: Kind::Object(INTERACTION),
        fields: &[
            named(&["interaction"]),
            Field::required("of", Kind::Defined(&SELECTOR), "one set of atoms"),
            Field::optional("with", Kind::Defined(&SELECTOR), SECOND_SET),
        ],
        example: "{ \"of\": { \"fragment_of\": \"N1\" }, \"with\": { \"fragment_of\": \"B1\" } }",
    },
    QueryKind {
        name: "collision",
        about: "How two sets of atoms move relative to each other.",
        answer: "how the two move",
        answer_kind: Kind::Object(COLLISION),
        fields: &[
            named(&["collision"]),
            Field::required("of", Kind::Defined(&SELECTOR), "one set of atoms"),
            Field::optional("with", Kind::Defined(&SELECTOR), SECOND_SET),
        ],
        example: "{ \"of\": { \"fragment_of\": \"N1\" }, \"with\": { \"fragment_of\": \"B1\" } }",
    },
    QueryKind {
        name: "charges",
        about: "The charges of atoms (Mulliken), from a calculation of the whole world.",
        answer: "the charge of each atom, by its id",
        answer_kind: Kind::Map(&Kind::Number),
        fields: &[
            named(&["charges"]),
            Field::optional(
                "of",
                Kind::Defined(&SELECTOR),
                "the atoms; not written: all of them",
            ),
        ],
        example: "{ \"of\": { \"fragment_of\": \"N1\" } }",
    },
    QueryKind {
        name: "part",
        about: "The charge and the unpaired electrons a part of the world would leave with: \
                what `remove` should be told.",
        answer: "what the part would leave with",
        answer_kind: Kind::Object(PART),
        fields: &[
            named(&["part"]),
            Field::required("of", Kind::Defined(&SELECTOR), "the atoms of the part"),
        ],
        example: "{ \"of\": { \"fragment_of\": \"B1\" } }",
    },
    QueryKind {
        name: "levels",
        about: "The energy levels of the electrons of the world, and the two between which \
                it gives and takes electrons. It costs one calculation with the orbitals, \
                which `orbital`, `bond_order`, `bond_orders`, `spins` and `dipole` share.",
        answer: "the levels, the lowest first, with their energies in eV",
        answer_kind: Kind::Object(electron_queries::LEVELS),
        fields: &[named(&["levels"]), ON_THEIR_OWN],
        example: "{ \"of\": { \"fragment_of\": \"N1\" } }",
    },
    QueryKind {
        name: "orbital",
        about: "What one level is made of: its share on each atom and shell, the atoms it \
                holds together or pushes apart, and whether that makes it bonding.",
        answer: "what the level is made of",
        answer_kind: Kind::Object(electron_queries::ORBITAL),
        fields: &[
            named(&["orbital"]),
            Field::required(
                "level",
                Kind::Either(&[Kind::Count, Kind::OneOf(&["homo", "lumo"])]),
                "which level: its number as `levels` gives it (1 is the lowest), or `homo` or \
                 `lumo`",
            ),
            ON_THEIR_OWN,
        ],
        example: "{ \"level\": \"homo\" }",
    },
    QueryKind {
        name: "bond_order",
        about: "The bond order of two atoms, from the electrons: about 1 for a single bond, \
                near 0 for none. `bond` goes by the distance instead.",
        answer: "the bond order",
        answer_kind: Kind::Number,
        fields: &[
            named(&["bond_order"]),
            Field::required(
                "between",
                Kind::ListOf(&Kind::Defined(&SELECTOR), 2),
                "the two atoms: each of the two selectors must name exactly one atom",
            ),
        ],
        example: "{ \"between\": [\"N1\", \"B1\"] }",
    },
    QueryKind {
        name: "bond_orders",
        about: "The bond orders of the pairs of atoms that share electrons.",
        answer: "the pairs, each with the ids of its two atoms and their bond order",
        answer_kind: electron_queries::BOND_ORDERS,
        fields: &[
            named(&["bond_orders"]),
            Field::optional(
                "of",
                Kind::Defined(&SELECTOR),
                "only the pairs that have one of these atoms; not written: all pairs",
            ),
        ],
        example: "{ \"of\": \"N1\" }",
    },
    QueryKind {
        name: "spins",
        about: "The spin on atoms: where the unpaired electrons of the world sit.",
        answer: "the spin on each atom, by its id",
        answer_kind: Kind::Map(&Kind::Number),
        fields: &[
            named(&["spins"]),
            Field::optional(
                "of",
                Kind::Defined(&SELECTOR),
                "the atoms; not written: all of them",
            ),
        ],
        example: "{ \"of\": { \"fragment_of\": \"N1\" } }",
    },
    QueryKind {
        name: "dipole",
        about: "The dipole moment of the whole world.",
        answer: "the dipole moment and its size, in D",
        answer_kind: Kind::Object(electron_queries::DIPOLE),
        fields: &[named(&["dipole"])],
        example: "{}",
    },
    QueryKind {
        name: "energy",
        about: "The energy of the world.",
        answer: "the energies, in Eh",
        answer_kind: Kind::Object(ENERGIES),
        fields: &[named(&["energy"])],
        example: "{}",
    },
    QueryKind {
        name: "temperature",
        about: "The temperature of the world, from the motion of its atoms.",
        answer: "the temperature, in K",
        answer_kind: <Temperature>::KIND,
        fields: &[named(&["temperature"])],
        example: "{}",
    },
    QueryKind {
        name: "model",
        about: "How the world is computed, as it stands now: the calculator and its settings, \
                the time step, the thermostat, the wall.",
        answer: "the model, as a scenario writes it",
        answer_kind: Kind::Object(crate::model::Model::FIELDS),
        fields: &[named(&["model"])],
        example: "{}",
    },
    QueryKind {
        name: "calculator",
        about: "The calculator of this world: which it is, its settings as they stand, and \
                what each setting takes and means. Read this before changing a setting with \
                `set`.",
        answer: "the calculator and what can be set",
        answer_kind: Kind::Object(CALCULATOR),
        fields: &[named(&["calculator"])],
        example: "{}",
    },
    QueryKind {
        name: "status",
        about: "The state of the run: whether it goes on, when it started, which events have \
                happened and which are still waited for.",
        answer: "the state of the run and its events",
        answer_kind: Kind::Object(STATUS),
        fields: &[named(&["status"])],
        example: "{}",
    },
    QueryKind {
        name: "molecules",
        about: "The molecules of the scenario, which `add` may name.",
        answer: "the names",
        answer_kind: Kind::List(&Kind::Text),
        fields: &[named(&["molecules"])],
        example: "{}",
    },
];

/// How a query is written: one of the kinds, by the field `query`.
pub const QUERY: Definition = Definition {
    name: "query",
    about: "A question to the engine about the world: `query` says which, the other fields \
            are its arguments.",
    kind: one_of_the_queries,
};

fn one_of_the_queries() -> Kind {
    Kind::OneObjectOf(tables_of_queries)
}

fn tables_of_queries() -> Vec<&'static [Field]> {
    QUERIES.iter().map(|kind| kind.fields).collect()
}

impl Described for Query {
    const KIND: Kind = Kind::Defined(&QUERY);
}

/// The names of the kinds of query, for a refusal.
fn names_of_queries() -> String {
    let names: Vec<&str> = QUERIES.iter().map(|kind| kind.name).collect();
    names.join(", ")
}

impl Query {
    /// Reads a query as it is written: `{ "query": kind, ...arguments }`.
    pub fn from_json(value: &Value) -> Result<Query> {
        let not_a_query = || {
            Error::selector(format!(
                "a query is an object, {{ \"query\": kind, ...arguments }}, not {value}; the \
                 kinds are: {}",
                names_of_queries()
            ))
        };
        let written = value.as_object().ok_or_else(not_a_query)?;
        let name = written
            .get("query")
            .and_then(Value::as_str)
            .ok_or_else(not_a_query)?;
        let kind = QUERIES
            .iter()
            .find(|kind| kind.name == name)
            .ok_or_else(|| {
                Error::selector(format!(
                    "unknown query \"{name}\"; known: {}",
                    names_of_queries()
                ))
            })?;
        Query::from_fields(kind, written)
            .map_err(|error| Error::selector(format!("{name}: {}", error.message)))
    }

    /// Reads the arguments of a query of a kind, by the table of that kind.
    fn from_fields(kind: &QueryKind, written: &serde_json::Map<String, Value>) -> Result<Query> {
        let fields = Fields::of_map(written, "", kind.fields)?;
        let pair_of_atoms = |written: &Value, path: &str| -> Result<[Selector; 2]> {
            let atoms: Vec<Selector> = serde_json::from_value(written.clone())
                .map_err(|error| Error::selector(format!("{path}: {error}")))?;
            <[Selector; 2]>::try_from(atoms)
                .map_err(|_| Error::selector(format!("{path} takes two atoms: [a, b]")))
        };
        let which_level = |written: &Value, path: &str| -> Result<WhichLevel> {
            if let Some(number) = written.as_u64() {
                return Ok(WhichLevel::Number(number as usize));
            }
            match written.as_str() {
                Some("homo") => Ok(WhichLevel::Homo),
                Some("lumo") => Ok(WhichLevel::Lumo),
                _ => Err(Error::selector(format!(
                    "{path} takes the number of a level, or \"homo\" or \"lumo\", not {written}"
                ))),
            }
        };
        let four_points = |written: &Value, path: &str| -> Result<[PointSpec; 4]> {
            let points: Vec<PointSpec> = serde_json::from_value(written.clone())
                .map_err(|error| Error::selector(format!("{path}: {error}")))?;
            <[PointSpec; 4]>::try_from(points)
                .map_err(|_| Error::selector(format!("{path} takes four points: [a, b, c, d]")))
        };

        Ok(match kind.name {
            "world" => Query::World,
            "position" => Query::Position(fields.required("of")?),
            "distance" => Query::Distance(fields.required("from")?, fields.required("to")?),
            "angle" => Query::Angle(
                fields.required("from")?,
                fields.required("at")?,
                fields.required("to")?,
            ),
            "dihedral" => {
                let [first, second, third, fourth] = fields.required_with("points", four_points)?;
                Query::Dihedral(first, second, third, fourth)
            }
            "axis_angle" => Query::AxisAngle(fields.required("axis")?, fields.required("to")?),
            "axis_direction" => Query::AxisDirection(fields.required("axis")?),
            "bond" => {
                let [first, second] = fields.required_with("between", pair_of_atoms)?;
                Query::Bond(first, second)
            }
            "bonds" => Query::Bonds(fields.optional("of")?),
            "composition" => Query::Composition,
            "fragments" => Query::Fragments,
            "near" => Query::Near(fields.required("point")?, fields.required("within")?),
            "contacts" => {
                let first: Option<Selector> = fields.optional("of")?;
                let second: Option<Selector> = fields.optional("with")?;
                match (first, second) {
                    (Some(first), second) => Query::Contacts(Some((first, second))),
                    (None, None) => Query::Contacts(None),
                    (None, Some(_)) => {
                        return Err(Error::selector(
                            "`with` is the second of two sets, and needs `of`: the first",
                        ))
                    }
                }
            }
            "interaction" => Query::Interaction(fields.required("of")?, fields.optional("with")?),
            "collision" => Query::Collision(fields.required("of")?, fields.optional("with")?),
            "charges" => {
                let chosen: Option<Selector> = fields.optional("of")?;
                Query::Charges(chosen.unwrap_or(Selector::All))
            }
            "part" => Query::Part(fields.required("of")?),
            "levels" => Query::Levels(fields.optional("of")?),
            "orbital" => {
                let which = fields.required_with("level", which_level)?;
                Query::Orbital(which, fields.optional("of")?)
            }
            "bond_order" => {
                let [first, second] = fields.required_with("between", pair_of_atoms)?;
                Query::BondOrder(first, second)
            }
            "bond_orders" => Query::BondOrders(fields.optional("of")?),
            "spins" => {
                let chosen: Option<Selector> = fields.optional("of")?;
                Query::Spins(chosen.unwrap_or(Selector::All))
            }
            "dipole" => Query::Dipole,
            "energy" => Query::Energy,
            "temperature" => Query::Temperature,
            "model" => Query::Model,
            "calculator" => Query::Calculator,
            "status" => Query::Status,
            "molecules" => Query::Molecules,
            other => unreachable!("the query \"{other}\" is in the list and is not read"),
        })
    }
}

/// What the engine answers.
///
/// Every amount in an answer is a quantity, `{ "unit": "A", "amount": 2.8 }`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Answer {
    pub answer: Found,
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
    pub fn plain(answer: Found) -> Answer {
        Answer {
            answer,
            rule: None,
            distance: None,
            warning: None,
        }
    }

    fn in_degrees(radians: f64) -> Answer {
        Answer::plain(Found::Angle(Angle::radians_as_degrees(radians)))
    }

    fn with_rule(answer: Found, rule: &str) -> Answer {
        Answer {
            rule: Some(rule.to_string()),
            ..Answer::plain(answer)
        }
    }

    /// The answer as it is written in JSON.
    pub fn written(&self) -> Value {
        to_json(&self.answer)
    }
}

/// What was found: each kind of query has an answer of its own type.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Found {
    /// Where atoms are: one unit for all of them, and the positions by atom id.
    Positions(Quantity<LengthUnit, ByAtom<Vec3>>),
    Length(Length),
    Angle(Angle),
    Temperature(Temperature),
    YesNo(bool),
    /// The bonded pairs.
    Bonds(Vec<[String; 2]>),
    Composition(String),
    Fragments(Vec<Fragment>),
    Near(Vec<NearAtom>),
    Contacts(Vec<Contact>),
    Interaction(Interaction),
    Collision(Collision),
    Charges(ByAtom<f64>),
    Part(PartState),
    Levels(LevelsFound),
    Orbital(OrbitalFound),
    /// A plain number: a bond order.
    Number(f64),
    BondOrders(Vec<BondOrderOfPair>),
    Spins(ByAtom<f64>),
    Dipole(DipoleFound),
    Axis(AxisFound),
    Energies(Energies),
    World(WorldDescription),
    Model(Box<crate::model::Model>),
    Run(RunDescription),
    Calculator(CalculatorDescription),
    /// Names: of the molecules an `add` may name.
    Names(Vec<String>),
}

/// Values by atom id, in the order of the atoms in the world. Written as an object.
#[derive(Clone, Debug, PartialEq)]
pub struct ByAtom<T>(pub Vec<(String, T)>);

impl<T> ByAtom<T> {
    pub fn of(&self, id: &str) -> Option<&T> {
        let found = self.0.iter().find(|(known, _)| known == id);
        found.map(|(_, value)| value)
    }
}

impl crate::quantity::ShapedAmount for ByAtom<Vec3> {
    const SHAPE: AmountShape = AmountShape::VectorByAtom;
}

impl<T: Serialize> Serialize for ByAtom<T> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(id, value)| (id, value)))
    }
}

/// An axis of the world, as the query `axis` answers it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AxisFound {
    /// The point the axis starts from.
    pub from: Length<Vec3>,
    /// Which way it points: a vector of length one.
    pub direction: Vec3,
    /// The axis has no preferred end: the opposite direction is as good.
    pub two_sided: bool,
}

/// One fragment of the world: atoms joined by bonds.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Fragment {
    pub formula: String,
    pub atoms: Vec<String>,
}

/// An atom near a point.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NearAtom {
    pub id: String,
    pub distance: Length,
}

/// The energy of the world.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Energies {
    /// The calculator's energy plus the wall's.
    pub potential: Energy,
    pub kinetic: Energy,
    pub total: Energy,
}

/// What the world has, for somebody who is about to name things in it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorldDescription {
    pub charge: i64,
    pub unpaired: i64,
    /// The atoms that are in the world.
    pub atoms: Vec<WorldAtom>,
    /// The ids of the atoms that have left.
    pub gone: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorldAtom {
    pub id: String,
    pub element: crate::units::Element,
}

/// The run: its state, when it started, the named events that have happened, each with its
/// moment, and the names of those still waited for.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RunDescription {
    #[serde(flatten)]
    pub state: crate::run::RunState,
    pub started: crate::world::Moment,
    pub happened: std::collections::BTreeMap<String, crate::world::Moment>,
    pub waiting_for: Vec<String>,
}

/// The calculator of a world: which it is, how it is set, and what can be set.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CalculatorDescription {
    pub name: String,
    pub about: String,
    /// The settings as they stand.
    pub settings: crate::calculator::Settings,
    /// The settings there are, as a JSON Schema: what each takes and means.
    pub may_be_set: Value,
    /// The names of the calculators the engine has, one of which a scenario names.
    pub engine_has: Vec<String>,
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
    let side = &mut calculators.side;

    match query {
        Query::Position(selector) => {
            // One unit for all of them: the amount is the positions by atom id.
            let mut positions = Vec::new();
            for index in resolve(world, &reading, selector)? {
                let angstrom = world.positions[index].map(bohr_to_angstrom);
                positions.push((world.atoms[index].id.clone(), angstrom));
            }
            let positions = Quantity {
                unit: LengthUnit::Angstrom,
                amount: ByAtom(positions),
            };
            Ok(Answer::plain(Found::Positions(positions)))
        }
        Query::Distance(first, second) => {
            let separation = distance(
                point(world, &reading, first)?,
                point(world, &reading, second)?,
            );
            let separation = Length::bohr_as_angstrom(separation);
            Ok(Answer::plain(Found::Length(separation)))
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
        Query::AxisAngle(axis_spec, toward) => {
            answer_axis_angle(world, &reading, axis_spec, toward)
        }
        Query::AxisDirection(axis_spec) => answer_axis(world, &reading, axis_spec),
        Query::Bond(first, second) => {
            let first = resolve_one(world, &reading, first)?;
            let second = resolve_one(world, &reading, second)?;
            let separation = distance(world.positions[first], world.positions[second]);
            Ok(Answer {
                distance: Some(Length::bohr_as_angstrom(separation)),
                ..Answer::with_rule(Found::YesNo(reading.bonds.has(first, second)), BOND_RULE)
            })
        }
        Query::Bonds(selector) => {
            let touching = match selector {
                Some(selector) => Some(resolve(world, &reading, selector)?),
                None => None,
            };
            let pairs: Vec<[String; 2]> = reading
                .bonds
                .pairs()
                .filter(|(first, second)| match &touching {
                    Some(atoms) => atoms.contains(first) || atoms.contains(second),
                    None => true,
                })
                .map(|(first, second)| {
                    [
                        world.atoms[first].id.clone(),
                        world.atoms[second].id.clone(),
                    ]
                })
                .collect();
            Ok(Answer::with_rule(Found::Bonds(pairs), BOND_RULE))
        }
        Query::Composition => Ok(Answer::with_rule(
            Found::Composition(composition(&world.atoms, &reading.fragments)),
            BOND_RULE,
        )),
        Query::Fragments => {
            let fragments: Vec<Fragment> = reading
                .fragments
                .list
                .iter()
                .map(|fragment| Fragment {
                    formula: formula(&world.atoms, fragment),
                    atoms: world.ids_of(fragment),
                })
                .collect();
            Ok(Answer::with_rule(Found::Fragments(fragments), BOND_RULE))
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
            Ok(Answer::with_rule(Found::Interaction(found), &rule))
        }
        Query::Collision(first, second) => {
            let (first, second) = two_sets(world, &reading, first, second.as_ref())?;
            require_two_separate_sets(&first, &second)?;
            let found = collision(world, &first, &second);
            Ok(Answer::plain(Found::Collision(found)))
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
                false,
            )?;
            // The calculation has the atoms that are in the world, in their order.
            let mut charges = Vec::new();
            for (charge, &index) in computed.charges.iter().zip(&computed_atoms) {
                if chosen.contains(&index) {
                    charges.push((world.atoms[index].id.clone(), *charge));
                }
            }
            Ok(Answer::with_rule(
                Found::Charges(ByAtom(charges)),
                "Mulliken charges of the whole world",
            ))
        }
        Query::Part(selector) => answer_part(world, &reading, side, selector),
        Query::Levels(selector) => {
            let chosen = match selector {
                Some(selector) => Some(resolve_some(world, &reading, selector)?),
                None => None,
            };
            let (found, rule) = electron_queries::levels(world, side, chosen.as_deref())?;
            Ok(Answer::with_rule(Found::Levels(found), &rule))
        }
        Query::Orbital(which, selector) => {
            let chosen = match selector {
                Some(selector) => Some(resolve_some(world, &reading, selector)?),
                None => None,
            };
            let (found, rule) =
                electron_queries::orbital(world, side, *which, chosen.as_deref())?;
            Ok(Answer::with_rule(Found::Orbital(found), &rule))
        }
        Query::BondOrder(first, second) => {
            let first = resolve_one(world, &reading, first)?;
            let second = resolve_one(world, &reading, second)?;
            let order = electron_queries::bond_order(world, side, first, second)?;
            Ok(Answer::with_rule(
                Found::Number(order),
                electron_queries::BOND_ORDER_RULE,
            ))
        }
        Query::BondOrders(selector) => {
            let touching = match selector {
                Some(selector) => Some(resolve(world, &reading, selector)?),
                None => None,
            };
            let found = electron_queries::bond_orders(world, side, touching.as_deref())?;
            Ok(Answer::with_rule(
                Found::BondOrders(found),
                electron_queries::BOND_ORDERS_RULE,
            ))
        }
        Query::Spins(selector) => {
            let chosen = resolve(world, &reading, selector)?;
            let found = electron_queries::spins(world, side, &chosen)?;
            Ok(Answer::with_rule(
                Found::Spins(found),
                electron_queries::SPINS_RULE,
            ))
        }
        Query::Dipole => {
            let found = electron_queries::dipole(world, side)?;
            Ok(Answer::with_rule(
                Found::Dipole(found),
                electron_queries::DIPOLE_RULE,
            ))
        }
        Query::Energy => answer_energy(world, calculation, side),
        Query::World => Ok(Answer::plain(Found::World(describe_world(world)))),
        Query::Model => Ok(Answer::plain(Found::Model(Box::new(world.model.clone())))),
        Query::Status | Query::Calculator | Query::Molecules => Err(Error::selector(format!(
            "\"{}\" is asked of a session; here there is only a world",
            query.kind()
        ))),
        Query::Temperature => {
            let kelvin = if world.present_count() > 1 {
                temperature(&world.velocities, &world.masses(), &world.present_indices())
            } else {
                0.0
            };
            Ok(Answer {
                rule: Some("kinetic energy over 3N - 3 degrees of freedom".into()),
                ..Answer::plain(Found::Temperature(Temperature::kelvin(kelvin)))
            })
        }
    }
}

fn describe_world(world: &World) -> WorldDescription {
    let mut atoms = Vec::new();
    let mut gone = Vec::new();
    for (index, atom) in world.atoms.iter().enumerate() {
        if world.is_present(index) {
            atoms.push(WorldAtom {
                id: atom.id.clone(),
                element: atom.element,
            });
        } else {
            gone.push(atom.id.clone());
        }
    }
    WorldDescription {
        charge: world.charge,
        unpaired: world.unpaired,
        atoms,
        gone,
    }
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

/// How an axis was found, for the axes the engine works out from atoms.
fn rule_of_axis(found: &Axis) -> Option<String> {
    if let Some(centre) = &found.centre {
        return Some(format!(
            "lone pair: from {centre}, away from the bonds it has now"
        ));
    }
    if found.two_sided {
        return Some("normal of the best plane through the atoms".to_string());
    }
    None
}

fn answer_axis_angle(
    world: &World,
    reading: &Reading,
    axis_spec: &AxisSpec,
    toward: &PointSpec,
) -> Result<Answer> {
    let found = axis(world, reading, axis_spec)?;
    let to_target = subtract(point(world, reading, toward)?, found.origin);
    let angle = angle_between(found.direction, to_target);

    // An axis without a preferred end is measured from whichever end is nearer.
    let (answer, rule) = if found.two_sided {
        let nearer = angle.min(std::f64::consts::PI - angle);
        let rule = rule_of_axis(&found).map(|rule| format!("{rule}, the nearer end"));
        (nearer, rule)
    } else {
        (angle, rule_of_axis(&found))
    };
    Ok(Answer {
        rule,
        ..Answer::in_degrees(answer)
    })
}

fn answer_axis(world: &World, reading: &Reading, axis_spec: &AxisSpec) -> Result<Answer> {
    let found = axis(world, reading, axis_spec)?;
    let rule = rule_of_axis(&found);
    let answer = Found::Axis(AxisFound {
        from: Length::bohr_as_angstrom(found.origin),
        direction: found.direction,
        two_sided: found.two_sided,
    });
    Ok(Answer {
        rule,
        ..Answer::plain(answer)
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
    let listed: Vec<NearAtom> = found
        .into_iter()
        .map(|(id, separation)| NearAtom {
            id,
            distance: Length::bohr_as_angstrom(separation),
        })
        .collect();
    Ok(Answer::plain(Found::Near(listed)))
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
            // Between every two fragments.
            let fragments = &reading.fragments.list;
            let mut between_fragments = Vec::new();
            for (number, fragment) in fragments.iter().enumerate() {
                for other in &fragments[number + 1..] {
                    between_fragments.extend(contacts(world, reading, fragment, other, LISTED));
                }
            }
            sort_by_overlap(&mut between_fragments);
            between_fragments.truncate(LISTED);
            between_fragments
        }
    };
    Ok(Answer::with_rule(Found::Contacts(found), CONTACT_RULE))
}

/// A calculation on some atoms of the world, with a charge and spin of their own, that leaves
/// the run alone.
pub(crate) fn compute_on_the_side(
    world: &World,
    side: &mut SideCalculations,
    atoms: &[usize],
    charge: i64,
    unpaired: Option<i64>,
    want_orbitals: bool,
) -> Result<Arc<Computed>> {
    side.of_atoms(world, atoms, charge, unpaired, want_orbitals)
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
    together: Arc<Computed>,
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
    side: &mut SideCalculations,
    parts: &[&[usize]],
) -> Result<(Vec<PartState>, Arc<Computed>)> {
    let everyone = world.present_indices();
    // Where the unpaired electrons of the world sit is asked only if it has any: telling
    // the orbitals, which the spins are read from, costs the calculator more.
    let want_orbitals = world.unpaired > 0;
    let whole_world = compute_on_the_side(
        world,
        side,
        &everyone,
        world.charge,
        Some(world.unpaired),
        want_orbitals,
    )?;
    let electrons = whole_world.electrons.as_ref();
    let spins_in_the_world = electrons.map(|electrons| electrons.spins_of_atoms());
    let spin_in_the_world = |part: &[usize]| -> Option<f64> {
        let spins = spins_in_the_world.as_ref()?;
        let on_the_part = everyone.iter().zip(spins);
        let on_the_part = on_the_part.filter(|(atom, _)| part.contains(atom));
        Some(on_the_part.map(|(_, spin)| spin).sum())
    };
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
        let electrons = electron_count(&elements, charge);
        states.push(PartState {
            charge,
            unpaired: unpaired_of_a_part(electrons, spin_in_the_world(part)),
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
    side: &mut SideCalculations,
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
        compute_on_the_side(world, side, &atoms, charge_together, None, false)?
    };
    Ok(PartsReading {
        together,
        atoms,
        parts: states,
    })
}

/// Rounds to the nearest whole number, a half going up.
/// The unpaired electrons a part of the world has, from the spin the whole world has on its
/// atoms: the number nearest to that spin among those its electron count allows (of the same
/// parity as the count, and not more than the count). Which way the spin points does not
/// matter. `spin` is `None` where it is not known: then the fewest the count allows.
fn unpaired_of_a_part(electrons: i64, spin: Option<f64>) -> i64 {
    let fewest = electrons.rem_euclid(2);
    let Some(spin) = spin else {
        return fewest;
    };
    let spin = spin.abs();
    let mut unpaired = fewest;
    while unpaired + 2 <= electrons
        && (unpaired as f64 + 2.0 - spin).abs() < (unpaired as f64 - spin).abs()
    {
        unpaired += 2;
    }
    unpaired
}

fn round_half_up(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

/// How two sets of atoms act on each other.
///
/// It needs four calculations where the two are not the whole world (the whole world, for
/// their charges, then the two together and each alone), and three where they are. Those
/// that are kept are not made again.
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
    side: &mut SideCalculations,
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
        false,
    )?;
    let second_alone = compute_on_the_side(
        world,
        side,
        second,
        second_state.charge,
        Some(second_state.unpaired),
        false,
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
    side: &mut SideCalculations,
    selector: &Selector,
) -> Result<Answer> {
    let part = resolve(world, reading, selector)?;
    let rest = world.indices_other_than(&part);
    if rest.is_empty() {
        let whole = PartState {
            charge: world.charge,
            unpaired: world.unpaired,
        };
        return Ok(Answer::with_rule(Found::Part(whole), "the whole world"));
    }

    let parts = read_parts(world, side, &[&part, &rest])?;
    let still_bonded = reading
        .bonds
        .pairs()
        .any(|(first, second)| part.contains(&first) != part.contains(&second));
    Ok(Answer {
        warning: still_bonded
            .then(|| "the part is still bonded to the rest: the hint means little".to_string()),
        ..Answer::with_rule(Found::Part(parts.parts[0]), PARTS_RULE)
    })
}

fn answer_energy(
    world: &World,
    calculation: Option<&Calculation>,
    side: &mut SideCalculations,
) -> Result<Answer> {
    let mut potential = calculation.map(|calculation| calculation.potential_energy);
    let present = world.present_indices();
    if potential.is_none() && !present.is_empty() {
        // The world was changed since its energy was computed: compute it on the side.
        let computed = compute_on_the_side(
            world,
            side,
            &present,
            world.charge,
            Some(world.unpaired),
            false,
        )?;
        let mut unused_forces = vec![ZERO; world.atom_count()];
        let wall_energy = add_wall(&world.model, &world.positions, &mut unused_forces, &present);
        potential = Some(computed.energy + wall_energy);
    }
    // Only a world without atoms is still without an energy here, and its energy is zero.
    let potential = potential.unwrap_or(0.0);
    let kinetic = kinetic_energy(&world.velocities, &world.masses(), &present);
    let energies = Energies {
        potential: Energy::hartree(potential),
        kinetic: Energy::hartree(kinetic),
        total: Energy::hartree(potential + kinetic),
    };
    Ok(Answer::with_rule(
        Found::Energies(energies),
        "potential: the calculator plus the wall",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calculator::{Calculator, Computed};
    use crate::integrate::tests::Springs;
    use crate::select::tests::ammonia_and_borane;
    use serde_json::json;

    fn calculators() -> Calculators {
        Calculators::from_factory(|| Box::new(Springs::new()))
    }

    fn answer(world: &mut World, query: Value) -> Answer {
        let query = Query::from_json(&query).unwrap();
        ask(world, None, &mut calculators(), &query).unwrap()
    }

    /// The amount of an answer that is one quantity, which must be in this unit.
    fn amount(world: &mut World, query: Value, unit: &str) -> f64 {
        let found = answer(world, query).written();
        assert_eq!(found["unit"], json!(unit), "{found}");
        found["amount"].as_f64().unwrap()
    }

    #[test]
    fn distances_and_angles_are_measured() {
        let mut world = ammonia_and_borane();
        let apart = amount(
            &mut world,
            json!({ "query": "distance", "from": "N1", "to": "B1" }),
            "A",
        );
        assert!((apart - 3.2).abs() < 1e-12);
        let half = amount(
            &mut world,
            json!({ "query": "distance", "from": { "middle_of": ["N1", "B1"] }, "to": "B1" }),
            "A",
        );
        assert!((half - 1.6).abs() < 1e-12);
        let angle = amount(
            &mut world,
            json!({ "query": "angle", "from": "H4", "at": "B1", "to": "N1" }),
            "deg",
        );
        assert!((angle - 90.0).abs() < 1e-9, "H4-B1-N1 is {angle}");
        // The test geometry is only roughly symmetric, so the lone pair is a little off.
        let lone_pair = amount(
            &mut world,
            json!({ "query": "axis_angle", "axis": { "lone_pair_of": "N1" }, "to": "B1" }),
            "deg",
        );
        assert!(
            lone_pair < 0.5,
            "the lone pair is {lone_pair} deg off the boron"
        );
    }

    #[test]
    fn positions_are_given_in_angstrom_by_atom() {
        let mut world = ammonia_and_borane();
        let found = answer(
            &mut world,
            json!({ "query": "position", "of": { "fragment_of": "B1" } }),
        )
        .written();
        assert_eq!(found["unit"], json!("A"), "one unit for all of them");
        let boron = &found["amount"]["B1"];
        assert!((boron[0].as_f64().unwrap() - 3.2).abs() < 1e-12, "{boron}");
        assert_eq!(found["amount"].as_object().unwrap().len(), 4);

        // What is read can be written back: a position is a point.
        let one = answer(&mut world, json!({ "query": "position", "of": "H4" })).written();
        let as_a_point = json!({ "unit": one["unit"], "amount": one["amount"]["H4"] });
        let back = amount(
            &mut world,
            json!({ "query": "distance", "from": "H4", "to": as_a_point }),
            "A",
        );
        assert!(back < 1e-12);
    }

    #[test]
    fn bonds_and_fragments_are_read() {
        let mut world = ammonia_and_borane();
        assert_eq!(
            answer(&mut world, json!({ "query": "bonds", "of": "N1" })).written(),
            json!([["N1", "H1"], ["N1", "H2"], ["N1", "H3"]])
        );
        assert_eq!(
            answer(&mut world, json!({ "query": "composition" })).written(),
            json!("H3N + BH3")
        );
        let bond = answer(
            &mut world,
            json!({ "query": "bond", "between": ["N1", "B1"] }),
        );
        assert_eq!(bond.written(), json!(false));
        assert!((bond.distance.unwrap().in_angstrom() - 3.2).abs() < 1e-12);
        let fragments = answer(&mut world, json!({ "query": "fragments" })).written();
        assert_eq!(
            fragments[1],
            json!({ "formula": "BH3", "atoms": ["B1", "H4", "H5", "H6"] })
        );
    }

    #[test]
    fn near_lists_the_atoms_around_a_point_and_not_the_point_itself() {
        let mut world = ammonia_and_borane();
        let radius = json!({ "unit": "A", "amount": 1.5 });
        let near = answer(
            &mut world,
            json!({ "query": "near", "point": "B1", "within": radius }),
        )
        .written();
        assert_eq!(near[0]["distance"]["unit"], json!("A"));
        let ids: Vec<&str> = near
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.len(), 3);
        assert!(ids.iter().all(|id| ["H4", "H5", "H6"].contains(id)));

        let bare = Query::from_json(&json!({ "query": "near", "point": "B1", "within": 1.5 }))
            .unwrap_err();
        assert!(
            bare.message
                .contains("near: within: a length is written with its unit"),
            "{}",
            bare.message
        );
    }

    #[test]
    fn an_axis_is_answered_with_where_it_starts_and_which_way_it_points() {
        // Ammonia and borane lie along x, 3.2 Å apart; borane is planar, in the yz plane.
        let mut world = ammonia_and_borane();
        let length_of = |direction: &Value| -> f64 {
            let squares = direction.as_array().unwrap().iter();
            let squares = squares.map(|part| part.as_f64().unwrap().powi(2));
            squares.sum::<f64>().sqrt()
        };

        let between = answer(
            &mut world,
            json!({ "query": "axis_direction", "axis": { "from": "N1", "to": "B1" } }),
        );
        let written = between.written();
        assert_eq!(written["from"]["unit"], json!("A"));
        let direction = &written["direction"];
        assert!(
            (direction[0].as_f64().unwrap() - 1.0).abs() < 1e-12,
            "{direction}"
        );
        assert_eq!(written["two_sided"], json!(false));
        assert!(between.rule.is_none());

        // The lone pair starts at the nitrogen and points at the boron, nearly.
        let nitrogen = answer(&mut world, json!({ "query": "position", "of": "N1" })).written();
        let lone_pair = answer(
            &mut world,
            json!({ "query": "axis_direction", "axis": { "lone_pair_of": "N1" } }),
        );
        let written = lone_pair.written();
        assert_eq!(written["from"]["amount"], nitrogen["amount"]["N1"]);
        assert!(written["direction"][0].as_f64().unwrap() > 0.999);
        assert!((length_of(&written["direction"]) - 1.0).abs() < 1e-12);
        assert_eq!(written["two_sided"], json!(false));
        assert!(lone_pair.rule.unwrap().contains("lone pair"));

        // The normal of borane is along x, and either end is as good.
        let normal = answer(
            &mut world,
            json!({ "query": "axis_direction", "axis": { "normal_of": { "fragment_of": "B1" } } }),
        );
        let written = normal.written();
        assert!(written["direction"][0].as_f64().unwrap().abs() > 0.999);
        assert_eq!(written["two_sided"], json!(true));
        assert_eq!(
            normal.rule.unwrap(),
            "normal of the best plane through the atoms"
        );
        // The angle to it still says which end it measured from.
        let angle = answer(
            &mut world,
            json!({ "query": "axis_angle", "axis": { "normal_of": { "fragment_of": "B1" } }, "to": "N1" }),
        );
        assert!(angle.rule.unwrap().ends_with("the nearer end"));

        // An axis the world does not have as it is is refused, not answered with a guess.
        let of_one_atom =
            json!({ "query": "axis_direction", "axis": { "from": "N1", "to": "N1" } });
        let of_one_atom = Query::from_json(&of_one_atom).unwrap();
        let refused = ask(&mut world, None, &mut calculators(), &of_one_atom).unwrap_err();
        assert!(
            refused.message.contains("from and to are the same point"),
            "{}",
            refused.message
        );
    }

    #[test]
    fn the_unpaired_electrons_of_a_part_are_the_nearest_its_electrons_allow() {
        // (electrons of the part, spin the world has on it, unpaired electrons it has)
        let cases = [
            // The spin is not known: the fewest the count allows.
            (8, None, 0),
            (7, None, 1),
            // No spin on it.
            (8, Some(0.0), 0),
            (8, Some(0.04), 0),
            // An oxygen molecule in a world with other things: two, whichever way they point.
            (12, Some(1.97), 2),
            (12, Some(-1.97), 2),
            // A radical: one, also when the spin is smeared over a neighbour.
            (7, Some(0.93), 1),
            (7, Some(0.4), 1),
            (7, Some(0.0), 1),
            // An odd count never gives an even number, nor an even count an odd one.
            (7, Some(2.1), 3),
            (8, Some(0.9), 0),
            (8, Some(1.1), 2),
            // Not more than there are electrons.
            (1, Some(2.9), 1),
            (2, Some(3.9), 2),
            (0, Some(0.5), 0),
        ];
        for (electrons, spin, expected) in cases {
            assert_eq!(
                unpaired_of_a_part(electrons, spin),
                expected,
                "{electrons} electrons with spin {spin:?}"
            );
        }
    }

    #[test]
    fn contacts_come_most_overlapping_first() {
        let mut world = ammonia_and_borane();
        let contacts = answer(
            &mut world,
            json!({ "query": "contacts", "of": { "fragment_of": "N1" }, "with": { "fragment_of": "B1" } }),
        )
        .written();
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
    fn every_kind_of_query_in_the_list_is_read_and_fits_what_the_list_says() {
        let examples = [
            json!({ "query": "world" }),
            json!({ "query": "position", "of": { "fragment_of": "N1" } }),
            json!({ "query": "distance", "from": "N1", "to": { "middle_of": ["H4", "H5"] } }),
            json!({ "query": "angle", "from": "H1", "at": "N1", "to": "H2" }),
            json!({ "query": "dihedral", "points": ["H1", "N1", "B1", "H4"] }),
            json!({ "query": "axis_angle", "axis": { "lone_pair_of": "N1" }, "to": "B1" }),
            json!({ "query": "axis_direction", "axis": { "lone_pair_of": "N1" } }),
            json!({ "query": "bond", "between": ["N1", "H1"] }),
            json!({ "query": "bonds" }),
            json!({ "query": "bonds", "of": "N1" }),
            json!({ "query": "composition" }),
            json!({ "query": "fragments" }),
            json!({ "query": "near", "point": "B1", "within": { "unit": "A", "amount": 1.5 } }),
            json!({ "query": "contacts" }),
            json!({ "query": "contacts", "of": { "fragment_of": "N1" }, "with": { "fragment_of": "B1" } }),
            json!({ "query": "interaction", "of": { "fragment_of": "N1" } }),
            json!({ "query": "collision", "of": { "fragment_of": "N1" }, "with": { "fragment_of": "B1" } }),
            json!({ "query": "charges" }),
            json!({ "query": "part", "of": { "fragment_of": "B1" } }),
            json!({ "query": "levels" }),
            json!({ "query": "orbital", "level": 3 }),
            json!({ "query": "orbital", "level": "lumo" }),
            json!({ "query": "bond_order", "between": ["N1", "B1"] }),
            json!({ "query": "bond_orders" }),
            json!({ "query": "bond_orders", "of": "N1" }),
            json!({ "query": "spins" }),
            json!({ "query": "dipole" }),
            json!({ "query": "energy" }),
            json!({ "query": "temperature" }),
            json!({ "query": "model" }),
            json!({ "query": "calculator" }),
            json!({ "query": "status" }),
            json!({ "query": "molecules" }),
        ];
        let mut kinds_read = Vec::new();
        for written in &examples {
            let query = Query::from_json(written).unwrap_or_else(|error| {
                panic!("{written}: {}", error.message);
            });
            assert_eq!(json!(query.kind()), written["query"]);
            assert_eq!(
                crate::shape::fits(written, &Query::KIND, "query"),
                Ok(()),
                "{written}"
            );
            kinds_read.push(query.kind());
        }
        for kind in QUERIES {
            assert!(
                kinds_read.contains(&kind.name),
                "no example of {}",
                kind.name
            );
            assert!(!kind.about.is_empty() && !kind.answer.is_empty());
        }
    }

    #[test]
    fn a_query_is_refused_in_words() {
        let unknown = Query::from_json(&json!({ "query": "weight", "of": "N1" })).unwrap_err();
        assert!(
            unknown.message.contains("unknown query \"weight\""),
            "{}",
            unknown.message
        );
        let short = Query::from_json(&json!({ "query": "distance", "from": "N1" })).unwrap_err();
        assert_eq!(short.message, "distance: missing field `to`");
        let long = Query::from_json(&json!({ "query": "composition", "of": "N1" })).unwrap_err();
        assert_eq!(
            long.message,
            "composition: unknown field `of`; it may have: query"
        );
        let misspelled =
            Query::from_json(&json!({ "query": "distance", "from": "N1", "too": "B1" }));
        assert_eq!(
            misspelled.unwrap_err().message,
            "distance: unknown field `too`; it may have: query, from, to"
        );
        let half_a_pair =
            Query::from_json(&json!({ "query": "contacts", "with": { "fragment_of": "B1" } }));
        assert!(half_a_pair.unwrap_err().message.contains("needs `of`"));
        // The list of the old notation is told how a query is written.
        let a_list = Query::from_json(&json!(["distance", "N1", "B1"])).unwrap_err();
        assert!(
            a_list.message.starts_with("a query is an object"),
            "{}",
            a_list.message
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
        let found = answer(
            &mut world,
            json!({ "query": "collision", "of": { "fragment_of": "N1" }, "with": { "fragment_of": "B1" } }),
        )
        .written();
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
        let nothing_left = refusal(json!({ "query": "collision", "of": { "all": true } }));
        assert!(
            nothing_left.contains("the second set has no atoms"),
            "{nothing_left}"
        );
        let shared =
            refusal(json!({ "query": "collision", "of": { "fragment_of": "N1" }, "with": "N1" }));
        assert_eq!(shared, "the two sets share atoms");
        let empty = refusal(
            json!({ "query": "collision", "of": { "bonded_to": "H1", "element": "H" }, "with": { "fragment_of": "B1" } }),
        );
        assert_eq!(empty, "the first set has no atoms");
        assert_eq!(
            refusal(json!({ "query": "interaction", "of": { "all": true } })),
            nothing_left
        );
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
        let mut calculators = Calculators::from_factory(move || {
            Box::new(ChargedNitrogen {
                springs: Springs::new(),
                asked_charges: record.clone(),
            })
        });

        // Two atoms of the eight: the nitrogen, which holds the charge, and one hydrogen.
        let query =
            Query::from_json(&json!({ "query": "interaction", "of": "N1", "with": "H1" })).unwrap();
        let found = ask(&mut world, None, &mut calculators, &query).unwrap();
        assert_eq!(found.written()["charges"], json!([1, 0]));

        // The whole world is asked first, with its charge; then the two together, with the
        // charge they have in it, and each alone.
        let asked = asked_charges.lock().unwrap().clone();
        assert_eq!(asked, [(8, 1), (2, 1), (1, 1), (1, 0)]);
    }

    #[test]
    fn the_world_and_the_model_can_be_asked_for() {
        let mut world = ammonia_and_borane();
        let found = answer(&mut world, json!({ "query": "world" })).written();
        assert_eq!(found["charge"], json!(0));
        assert_eq!(found["unpaired"], json!(0));
        assert_eq!(found["atoms"][0], json!({ "id": "N1", "element": "N" }));
        assert_eq!(found["atoms"].as_array().unwrap().len(), 8);
        assert!(
            found.get("fragments").is_none(),
            "the world keeps no groups of atoms"
        );
        assert_eq!(found["gone"], json!([]));

        let model = answer(&mut world, json!({ "query": "model" })).written();
        assert_eq!(
            model["dynamics"]["thermostat"]["temperature"],
            json!({ "unit": "K", "amount": 300.0 })
        );
    }

    #[test]
    fn contacts_of_one_set_that_is_everything_are_refused() {
        let mut world = ammonia_and_borane();
        let between = answer(
            &mut world,
            json!({ "query": "contacts", "of": { "fragment_of": "N1" }, "with": { "fragment_of": "B1" } }),
        )
        .written();
        assert_eq!(between.as_array().unwrap().len(), 5);

        // One list is one set, and here it is the whole world.
        let query =
            Query::from_json(&json!({ "query": "contacts", "of": [{ "fragment_of": "N1" }, { "fragment_of": "B1" }] })).unwrap();
        let refused = ask(&mut world, None, &mut calculators(), &query).unwrap_err();
        assert!(
            refused.message.contains("give two arguments"),
            "{}",
            refused.message
        );
    }

    #[test]
    fn the_fields_a_condition_may_name_are_the_fields_an_answer_is_written_with() {
        let mut world = ammonia_and_borane();
        // The borane moves, so that the collision has every one of its fields.
        for atom in 4..8 {
            world.velocities[atom] = [-1e-4, 1e-5, 0.0];
        }
        let queries = [
            json!({ "query": "interaction", "of": { "fragment_of": "N1" }, "with": { "fragment_of": "B1" } }),
            json!({ "query": "collision", "of": { "fragment_of": "N1" }, "with": { "fragment_of": "B1" } }),
            json!({ "query": "part", "of": { "fragment_of": "N1" } }),
            json!({ "query": "energy" }),
            json!({ "query": "world" }),
        ];
        for written in queries {
            let query = Query::from_json(&written).unwrap();
            let found = ask(&world, None, &mut calculators(), &query).unwrap();
            let Shape::Fields(fields) = query.shape() else {
                panic!("{written} has fields");
            };
            // The names a condition goes by are the names the answer is written with.
            let said: Vec<&str> = fields.iter().map(|(name, _)| *name).collect();
            let as_written = found.written();
            let there: Vec<&str> = as_written
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(there, said, "{written}");

            // And each field reads as what it was said to be.
            for (name, part) in fields {
                let kind = query.described().answer_kind;
                let fact = fact_of(&found.written(), &kind, Some(name)).unwrap();
                let fits = match (part, &fact) {
                    (Part::Quantity(said), Fact::Quantity { measures, .. }) => said == *measures,
                    (Part::Number, Fact::Number(_)) => true,
                    (Part::YesNo, Fact::YesNo(_)) => true,
                    (Part::Text, Fact::Text(_)) => true,
                    (Part::Other, Fact::Other) => true,
                    _ => false,
                };
                assert!(fits, "{written}.{name} is {fact:?}, said to be {part:?}");
            }
        }
    }

    #[test]
    fn a_value_that_is_not_there_now_is_absent_and_not_a_mistake() {
        // At rest two bodies aim nowhere, and without a thermostat there is no scale.
        let mut world = ammonia_and_borane();
        world.model.dynamics.thermostat = None;
        let query =
            Query::from_json(&json!({ "query": "collision", "of": { "fragment_of": "N1" }, "with": { "fragment_of": "B1" } })).unwrap();
        let found = ask(&world, None, &mut calculators(), &query).unwrap();
        assert_eq!(
            fact_of(&found.written(), &Kind::Object(COLLISION), Some("impact")),
            Ok(Fact::Absent)
        );
        assert_eq!(
            fact_of(&found.written(), &Kind::Object(COLLISION), Some("thermal")),
            Ok(Fact::Absent)
        );
        assert!(matches!(
            fact_of(&found.written(), &Kind::Object(COLLISION), Some("distance")),
            Ok(Fact::Quantity { .. })
        ));
        // A field the answer never has is another matter.
        let no_such =
            fact_of(&found.written(), &Kind::Object(COLLISION), Some("speed")).unwrap_err();
        assert!(
            no_such.contains("it has: distance, closing_speed"),
            "{no_such}"
        );
    }

    #[test]
    fn at_rest_there_is_no_impact_parameter() {
        let mut world = ammonia_and_borane();
        let found = answer(
            &mut world,
            json!({ "query": "collision", "of": { "fragment_of": "N1" }, "with": { "fragment_of": "B1" } }),
        )
        .written();
        assert_eq!(found["impact"], Value::Null);
        assert_eq!(
            found["kinetic"],
            json!({ "unit": "kcal_mol", "amount": 0.0 })
        );
    }

    #[test]
    fn the_energy_of_a_changed_world_is_computed_on_the_side() {
        let mut world = ammonia_and_borane();
        let energy = answer(&mut world, json!({ "query": "energy" })).written();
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
        let query = Query::from_json(&json!({ "query": "energy" })).unwrap();
        let found = ask(&mut world, Some(&computed), &mut calculators(), &query).unwrap();
        assert_eq!(
            found.written()["potential"],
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
