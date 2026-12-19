//! Calculations on the side: what the engine computes to answer a question, kept while it
//! holds.
//!
//! A question about the electrons (the charges of the atoms, the charge of a part, how two
//! parts act on each other) is answered from a calculation of some atoms of the world, with
//! a charge and a number of unpaired electrons of their own. The side calculator makes it,
//! always from scratch, so that it leaves the run alone and depends on nothing but what was
//! asked: which atoms, where they are, the charge, the unpaired electrons, and whether the
//! orbitals are wanted.
//!
//! That is why it can be kept. What was computed stays here with what it was computed for,
//! and a question that needs the same calculation again takes it from here. It holds as long
//! as the atoms it was computed for are in the world, where they were. A step moves every
//! atom and so ends all of them. An action that moves one molecule ends those that had its
//! atoms and leaves the rest. New settings of the calculator end them all: the calculators
//! are made anew, and what was kept goes with the old ones.
//!
//! **Keeping is not seen.** An answer is the same, to the last digit, whether its calculation
//! was kept or made for it. Only the time it takes differs.

use std::sync::Arc;

use crate::calculator::{Calculator, Computed, Failure, Request};
use crate::integrate::{request_for, RequestOptions};
use crate::world::World;

/// A calculation that was made, with what it was made for.
struct Kept {
    /// The atoms of the world it was computed for, in the order the calculator saw them.
    atoms: Vec<usize>,
    /// What the calculator was asked. That is all it read.
    request: Request,
    /// What it found. Everyone who needs it reads the same one: with the orbitals it is
    /// large, and is not copied for each.
    computed: Arc<Computed>,
}

impl Kept {
    /// Whether the atoms it was computed for are still in the world, where they were.
    fn still_holds(&self, world: &World) -> bool {
        let positions_now = world.positions();
        let atoms_with_their_positions = self.atoms.iter().zip(&self.request.positions);
        for (&atom, position_then) in atoms_with_their_positions {
            if !world.is_present(atom) {
                return false;
            }
            if positions_now[atom] != *position_then {
                return false;
            }
        }
        true
    }
}

/// The side calculator of a session, with the calculations it has made that still hold.
pub struct SideCalculations {
    calculator: Box<dyn Calculator>,
    kept: Vec<Kept>,
}

impl SideCalculations {
    /// Nothing is kept yet.
    pub fn with(calculator: Box<dyn Calculator>) -> SideCalculations {
        SideCalculations {
            calculator,
            kept: Vec::new(),
        }
    }

    /// The side calculator itself, for a calculation that is not of the world as it stands:
    /// a molecule shaken on its own. Nothing of that is kept.
    pub fn calculator(&mut self) -> &mut dyn Calculator {
        self.calculator.as_mut()
    }

    /// The calculation from scratch of some atoms of the world, with a charge and unpaired
    /// electrons of their own. It is made if it is not kept, and kept if it was made.
    ///
    /// A calculation that failed is not kept: asked again, it is tried again.
    pub fn of_atoms(
        &mut self,
        world: &World,
        atoms: &[usize],
        charge: i64,
        unpaired: Option<i64>,
        want_orbitals: bool,
    ) -> Result<Arc<Computed>, Failure> {
        self.kept.retain(|kept| kept.still_holds(world));

        let request = request_for(
            world,
            RequestOptions {
                atoms: Some(atoms),
                charge,
                unpaired,
                fresh: true,
                orbitals: want_orbitals,
            },
        );
        let asked_before = self.kept.iter().find(|kept| kept.request == request);
        if let Some(kept) = asked_before {
            return Ok(Arc::clone(&kept.computed));
        }

        let computed = Arc::new(self.calculator.compute(&request)?);
        self.kept.push(Kept {
            atoms: atoms.to_vec(),
            request,
            computed: Arc::clone(&computed),
        });
        Ok(computed)
    }

    /// How many calculations are kept.
    #[cfg(test)]
    pub(crate) fn kept_count(&self) -> usize {
        self.kept.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calculator::Calculators;
    use crate::integrate::tests::Springs;
    use crate::query::{ask, Query};
    use crate::select::tests::ammonia_and_borane;
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Springs that count the calculations they are asked for.
    struct CountedSprings {
        springs: Springs,
        asked: Arc<AtomicUsize>,
    }

    impl Calculator for CountedSprings {
        fn compute(&mut self, request: &Request) -> Result<Computed, Failure> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            self.springs.compute(request)
        }
    }

    /// The calculators of a session on such springs, and the count of what they were asked.
    /// `fail`: every calculation fails.
    fn counted_calculators(fail: bool) -> (Calculators, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        let for_the_calculators = Arc::clone(&asked);
        let calculators = Calculators::from_factory(move || {
            let mut springs = Springs::new();
            if fail {
                springs.fail_from_call = Some(0);
            }
            Box::new(CountedSprings {
                springs,
                asked: Arc::clone(&for_the_calculators),
            })
        });
        (calculators, asked)
    }

    fn answer(world: &World, calculators: &mut Calculators, query: &Value) -> Value {
        let query = Query::from_json(query).unwrap();
        ask(world, None, calculators, &query).unwrap().written()
    }

    /// What new calculators, which keep nothing yet, answer.
    fn answer_with_nothing_kept(world: &World, query: &Value) -> Value {
        let (mut calculators, _) = counted_calculators(false);
        answer(world, &mut calculators, query)
    }

    fn charges_of(atom: &str) -> Value {
        json!({ "query": "charges", "of": atom })
    }

    fn interaction_of_the_two() -> Value {
        json!({
            "query": "interaction",
            "of": { "fragment_of": "N1" }, "with": { "fragment_of": "B1" }
        })
    }

    #[test]
    fn a_calculation_that_is_needed_again_is_not_made_again() {
        let world = ammonia_and_borane();
        let (mut calculators, asked) = counted_calculators(false);
        let asked_so_far = || asked.load(Ordering::SeqCst);

        // The charges of any atom are read from one calculation of the whole world.
        answer(&world, &mut calculators, &charges_of("N1"));
        assert_eq!(asked_so_far(), 1);
        answer(&world, &mut calculators, &charges_of("B1"));
        assert_eq!(asked_so_far(), 1, "the whole world is computed already");

        // What a part would leave with is read from the same calculation.
        let part = json!({ "query": "part", "of": { "fragment_of": "B1" } });
        answer(&world, &mut calculators, &part);
        assert_eq!(asked_so_far(), 1);

        // Their interaction needs each of the two alone as well.
        answer(&world, &mut calculators, &interaction_of_the_two());
        assert_eq!(asked_so_far(), 3, "ammonia alone, borane alone");
        answer(&world, &mut calculators, &interaction_of_the_two());
        assert_eq!(asked_so_far(), 3);

        // The energy of a world that has no calculation of a step is the same calculation.
        answer(&world, &mut calculators, &json!({ "query": "energy" }));
        assert_eq!(asked_so_far(), 3);
    }

    #[test]
    fn an_answer_from_what_is_kept_is_the_answer_that_would_be_computed() {
        let world = ammonia_and_borane();
        let (mut calculators, _) = counted_calculators(false);
        let questions = [
            charges_of("N1"),
            interaction_of_the_two(),
            json!({ "query": "part", "of": { "fragment_of": "N1" } }),
            json!({ "query": "energy" }),
            charges_of("N1"),
            interaction_of_the_two(),
        ];
        for question in &questions {
            let answered = answer(&world, &mut calculators, question);
            assert_eq!(
                answered,
                answer_with_nothing_kept(&world, question),
                "{question}"
            );
        }
    }

    #[test]
    fn what_was_computed_for_atoms_that_moved_is_let_go_and_the_rest_stays() {
        let mut world = ammonia_and_borane();
        let (mut calculators, asked) = counted_calculators(false);
        let asked_so_far = || asked.load(Ordering::SeqCst);
        answer(&world, &mut calculators, &interaction_of_the_two());
        assert_eq!(asked_so_far(), 3, "the world, ammonia alone, borane alone");
        assert_eq!(calculators.side.kept_count(), 3);

        // A hydrogen of ammonia moves. The world and ammonia are no longer what was computed;
        // borane is.
        let hydrogen_of_ammonia = world.index_of("H1").unwrap();
        world.positions[hydrogen_of_ammonia][0] -= 0.1;
        let moved = answer(&world, &mut calculators, &interaction_of_the_two());
        assert_eq!(asked_so_far(), 5, "the world and ammonia alone, again");
        assert_eq!(calculators.side.kept_count(), 3, "the two that ended are gone");
        assert_eq!(
            moved,
            answer_with_nothing_kept(&world, &interaction_of_the_two())
        );

        // An atom that left the world ends what was computed with it, too.
        world.atoms[hydrogen_of_ammonia].gone = true;
        answer(&world, &mut calculators, &charges_of("B1"));
        assert_eq!(asked_so_far(), 6, "the world without the atom");
        assert_eq!(calculators.side.kept_count(), 2, "borane alone, and the world");
    }

    #[test]
    fn another_charge_or_spin_is_another_calculation_and_so_is_one_with_the_orbitals() {
        let world = ammonia_and_borane();
        let (mut calculators, asked) = counted_calculators(false);
        let asked_so_far = || asked.load(Ordering::SeqCst);
        let everyone = world.present_indices();
        let side = &mut calculators.side;

        side.of_atoms(&world, &everyone, 0, Some(0), false).unwrap();
        side.of_atoms(&world, &everyone, 1, Some(1), false).unwrap();
        side.of_atoms(&world, &everyone, 0, None, false).unwrap();
        // With the orbitals a calculator may take another road: it is not the same
        // calculation.
        side.of_atoms(&world, &everyone, 0, Some(0), true).unwrap();
        assert_eq!(asked_so_far(), 4);

        side.of_atoms(&world, &everyone, 0, Some(0), false).unwrap();
        side.of_atoms(&world, &everyone, 1, Some(1), false).unwrap();
        side.of_atoms(&world, &everyone, 0, None, false).unwrap();
        side.of_atoms(&world, &everyone, 0, Some(0), true).unwrap();
        assert_eq!(asked_so_far(), 4, "each of the four is kept");
    }

    #[test]
    fn a_calculation_that_failed_is_tried_again() {
        let world = ammonia_and_borane();
        let (mut calculators, asked) = counted_calculators(true);
        let everyone = world.present_indices();
        let side = &mut calculators.side;

        assert!(side.of_atoms(&world, &everyone, 0, Some(0), false).is_err());
        assert!(side.of_atoms(&world, &everyone, 0, Some(0), false).is_err());
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        assert_eq!(side.kept_count(), 0);
    }
}
