//! One time step of the nuclei on the calculator's forces, and what goes with it: the wall,
//! kinetic energy and temperature, thermal velocities.
//!
//! The scheme is BAOAB. Without a thermostat it is velocity Verlet: half a kick from the
//! forces, a full drift, new forces, the other half kick. With the Langevin thermostat the
//! drift is split in two, and between the halves the velocities are damped and kicked at
//! random. The random numbers come from a stream that begins from the seed of the
//! model's thermostat. How far it has gone is kept in the world, so a saved world goes on
//! with the same kicks.

use crate::calculator::{Calculator, Failure, Request};
use crate::model::Model;
use crate::random::RandomStream;
use crate::units::{ATOMIC_TIME_PER_FEMTOSECOND, BOLTZMANN};
use crate::vector::{length, subtract, Vec3, ZERO};
use crate::world::World;

/// What to ask a calculator about the world, or about some of its atoms.
pub struct RequestOptions<'a> {
    /// The atoms to compute. `None`: all of them.
    pub atoms: Option<&'a [usize]>,
    pub charge: i64,
    pub unpaired: Option<i64>,
    pub fresh: bool,
    /// Ask for the orbitals too. Never for a step of a run (see [`Request::orbitals`]).
    pub orbitals: bool,
}

/// The request for the whole world as it is.
pub fn request_for_world(world: &World, fresh: bool) -> Request {
    request_for(
        world,
        RequestOptions {
            atoms: None,
            charge: world.charge,
            unpaired: Some(world.unpaired),
            fresh,
            orbitals: false,
        },
    )
}

pub fn request_for(world: &World, options: RequestOptions) -> Request {
    let chosen: Vec<usize> = match options.atoms {
        Some(indices) => indices.to_vec(),
        None => world.present_indices(),
    };
    Request {
        atomic_numbers: chosen
            .iter()
            .map(|&index| world.atoms[index].element.atomic_number())
            .collect(),
        positions: chosen.iter().map(|&index| world.positions[index]).collect(),
        charge: options.charge,
        unpaired: options.unpaired,
        fresh: options.fresh,
        orbitals: options.orbitals,
    }
}

/// Adds the forces of the soft wall on the chosen atoms onto `forces` and returns its energy.
///
/// Beyond the radius a nucleus feels a spring that pulls it back towards the centre.
pub fn add_wall(model: &Model, positions: &[Vec3], forces: &mut [Vec3], atoms: &[usize]) -> f64 {
    let Some(wall) = &model.wall else {
        return 0.0;
    };
    let center = wall.center_bohr();
    let radius = wall.radius_bohr();
    let stiffness = wall.stiffness_atomic();
    let mut energy = 0.0;
    for &index in atoms {
        let from_centre = subtract(positions[index], center);
        let distance = length(from_centre);
        if distance > radius {
            let beyond = distance - radius;
            energy += 0.5 * stiffness * beyond * beyond;
            for axis in 0..3 {
                forces[index][axis] -= stiffness * beyond * from_centre[axis] / distance;
            }
        }
    }
    energy
}

/// What was computed for a world as it stands: the forces on its atoms and its energy.
///
/// It is not part of the world. It holds for the world it was computed for, and whoever
/// keeps one beside a world lets go of it when the world changes in a way that changes the
/// energy (see [`crate::action::ResolvedAction::changes_the_energy`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Calculation {
    /// The force on every atom the world has had, hartree per bohr: the calculator's plus
    /// the wall's. An atom that is gone has none.
    pub forces: Vec<Vec3>,
    /// The energy in hartree: the calculator's plus the wall's.
    pub potential_energy: f64,
}

/// Computes the forces at the world's positions and its energy.
pub fn evaluate(
    world: &World,
    calculator: &mut dyn Calculator,
    fresh: bool,
) -> Result<Calculation, Failure> {
    let present = world.present_indices();
    if present.is_empty() {
        // A world without atoms has nothing to compute.
        return Ok(Calculation {
            forces: vec![ZERO; world.atom_count()],
            potential_energy: 0.0,
        });
    }
    let computed = calculator.compute(&request_for_world(world, fresh))?;
    // The calculator saw only the atoms that are in the world. The forces are kept for every
    // atom the world has had, so that they go by the same numbers as the positions.
    let mut forces = vec![ZERO; world.atom_count()];
    for (&index, force) in present.iter().zip(computed.forces) {
        forces[index] = force;
    }
    let wall_energy = add_wall(&world.model, &world.positions, &mut forces, &present);
    Ok(Calculation {
        forces,
        potential_energy: computed.energy + wall_energy,
    })
}

/// Takes the motion of the chosen atoms as a whole out of their velocities.
pub fn remove_drift(velocities: &mut [Vec3], masses: &[f64], atoms: &[usize]) {
    let mut total_mass = 0.0;
    let mut momentum = ZERO;
    for &index in atoms {
        total_mass += masses[index];
        for axis in 0..3 {
            momentum[axis] += masses[index] * velocities[index][axis];
        }
    }
    for &index in atoms {
        for axis in 0..3 {
            velocities[index][axis] -= momentum[axis] / total_mass;
        }
    }
}

/// The kinetic energy of the chosen atoms in hartree.
pub fn kinetic_energy(velocities: &[Vec3], masses: &[f64], atoms: &[usize]) -> f64 {
    let mut energy = 0.0;
    for &index in atoms {
        let [vx, vy, vz] = velocities[index];
        energy += 0.5 * masses[index] * (vx * vx + vy * vy + vz * vz);
    }
    energy
}

/// The degrees of freedom of `atom_count` atoms whose motion as a whole does not count.
fn degrees_of_freedom(atom_count: usize) -> f64 {
    let free = 3 * atom_count as i64 - 3;
    free.max(1) as f64
}

/// The temperature of the chosen atoms in kelvin.
pub fn temperature(velocities: &[Vec3], masses: &[f64], atoms: &[usize]) -> f64 {
    let energy = kinetic_energy(velocities, masses, atoms);
    2.0 * energy / (BOLTZMANN * degrees_of_freedom(atoms.len()))
}

/// Gives the chosen atoms thermal (Maxwell–Boltzmann) velocities at exactly `kelvin`, without
/// drift. The random numbers come from `stream`.
pub fn thermal_velocities(
    velocities: &mut [Vec3],
    masses: &[f64],
    atoms: &[usize],
    kelvin: f64,
    stream: &mut RandomStream,
) {
    for &index in atoms {
        let spread = (BOLTZMANN * kelvin.max(0.0) / masses[index]).sqrt();
        for axis in 0..3 {
            velocities[index][axis] = spread * stream.gaussian();
        }
    }
    remove_drift(velocities, masses, atoms);

    // The velocities drawn are only near the temperature: scale them onto it.
    let drawn = temperature(velocities, masses, atoms);
    if drawn > 0.0 {
        let factor = (kelvin / drawn).sqrt();
        for &index in atoms {
            for axis in 0..3 {
                velocities[index][axis] *= factor;
            }
        }
    }
}

/// What a step changes in the world, kept so that a failed step can be undone.
struct BeforeStep {
    positions: Vec<Vec3>,
    velocities: Vec<Vec3>,
    /// The state of the thermostat's stream, if there is a thermostat.
    thermostat_stream: Option<u32>,
}

impl BeforeStep {
    fn of(world: &World) -> BeforeStep {
        BeforeStep {
            positions: world.positions.clone(),
            velocities: world.velocities.clone(),
            thermostat_stream: world.thermostat_stream,
        }
    }

    fn put_back(self, world: &mut World) {
        world.positions = self.positions;
        world.velocities = self.velocities;
        world.thermostat_stream = self.thermostat_stream;
    }
}

/// A calculator that starts each step from the electrons of the step before can go over to
/// another solution for them: one that is self-consistent too, and not the one the run was
/// on. GFN2-xTB has such solutions, some unphysical and lower in energy (a chlorine with
/// four electrons too many). Nothing fails when it happens; the forces are simply those of
/// another surface from then on.
///
/// It shows in one place. Over a step the energy changes by the work the forces do, to
/// within the curvature of the surface. A change the forces do not account for means the
/// energy at the end of the step is not on the surface the step began on.
struct EnergyOverAStep {
    /// How much the energy changed.
    change: f64,
    /// How much the forces say it should have changed: minus the work of the mean of the
    /// forces at the two ends over the way the atoms went.
    expected: f64,
    /// How much work there was to speak of: the same sum without its signs. The scale the
    /// difference of the two above is judged against.
    work: f64,
}

/// The change of the energy over a step may differ from what the forces say by this many
/// times the work that was done. Measured on GFN2-xTB, CH3F + Cl-: 0.03 at 3000 K with a
/// step of 0.5 fs, 0.17 at 8000 K with 1 fs, 0.83 at 3000 K with 2 fs, where the integration
/// itself is falling apart. A change of solution gave 40 and more.
const UNEXPLAINED_SHARE_OF_THE_WORK: f64 = 2.0;

/// A difference smaller than this, in hartree, is never taken for a change of solution:
/// atoms at rest do no work to judge against. The largest honest difference measured at
/// 300 K was 2e-5.
const UNEXPLAINED_AT_REST: f64 = 1e-4;

impl EnergyOverAStep {
    fn of(
        positions_before: &[Vec3],
        world: &World,
        before: &Calculation,
        after: &Calculation,
    ) -> EnergyOverAStep {
        let mut expected = 0.0;
        let mut work = 0.0;
        for index in world.present_indices() {
            let moved = subtract(world.positions[index], positions_before[index]);
            let mut along = 0.0;
            for axis in 0..3 {
                let mean_force = 0.5 * (before.forces[index][axis] + after.forces[index][axis]);
                along += mean_force * moved[axis];
            }
            expected -= along;
            let mean_size = 0.5 * (length(before.forces[index]) + length(after.forces[index]));
            work += mean_size * length(moved);
        }
        EnergyOverAStep {
            change: after.potential_energy - before.potential_energy,
            expected,
            work,
        }
    }

    /// How far the change of the energy is from what the forces say, in hartree.
    fn unexplained(&self) -> f64 {
        self.change - self.expected
    }

    fn is_explained_by_the_forces(&self) -> bool {
        let allowed = f64::max(
            UNEXPLAINED_AT_REST,
            UNEXPLAINED_SHARE_OF_THE_WORK * self.work,
        );
        self.unexplained().abs() <= allowed
    }
}

/// A step on which the electrons were computed again from scratch, because the energy had
/// changed by more than the forces explain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElectronsRestarted {
    /// How far the change of the energy was from what the forces say, in hartree, before
    /// the electrons were started again.
    pub jump: f64,
    /// Whether the energy computed from scratch agrees with the forces. `false`: it does not
    /// either. Then it was the solution before this step that was the odd one, or the energy
    /// itself jumps here.
    pub agrees_now: bool,
}

/// One step. It starts from the calculation for the world as it stands and leaves the one for
/// the world as it becomes.
///
/// If the calculator fails, the world is put back exactly as it was, the thermostat's stream
/// included, the calculation stays the one for that world, and the failure is returned.
///
/// If the energy changed by more than the forces explain, the new positions are computed
/// again from scratch and the run goes on with that; the step says so.
pub fn step(
    world: &mut World,
    calculation: &mut Calculation,
    calculator: &mut dyn Calculator,
) -> Result<Option<ElectronsRestarted>, Failure> {
    let masses = world.masses();
    // Only the atoms that are in the world move.
    let moving = world.present_indices();
    let time_step = world.model.dynamics.dt_fs() * ATOMIC_TIME_PER_FEMTOSECOND;
    let before = BeforeStep::of(world);

    if moving.is_empty() {
        // A world without atoms has nothing to compute: only its clock goes on.
        world.time_fs += world.model.dynamics.dt_fs();
        world.step += 1;
        return Ok(None);
    }
    let forces = &calculation.forces;

    // Half a kick from the forces, then half a drift.
    for &index in &moving {
        let kick = 0.5 * time_step / masses[index];
        for axis in 0..3 {
            world.velocities[index][axis] += kick * forces[index][axis];
            world.positions[index][axis] += 0.5 * time_step * world.velocities[index][axis];
        }
    }

    // The thermostat: every velocity is damped and gets a random kick.
    let dt_fs = world.model.dynamics.dt_fs();
    if let Some(thermostat) = &world.model.dynamics.thermostat {
        let kept = (-dt_fs / thermostat.tau_fs()).exp();
        let random_share = (1.0 - kept * kept).sqrt();
        // The stream goes on from where the last step left it, or begins from the seed.
        let stream_state = world.thermostat_stream.unwrap_or(thermostat.seed);
        let mut stream = RandomStream::from_seed(stream_state);
        for &index in &moving {
            let spread =
                random_share * (BOLTZMANN * thermostat.temperature_kelvin() / masses[index]).sqrt();
            for axis in 0..3 {
                world.velocities[index][axis] =
                    kept * world.velocities[index][axis] + spread * stream.gaussian();
            }
        }
        world.thermostat_stream = Some(stream.state);
        if thermostat.remove_drift {
            // The random kicks do not conserve momentum.
            remove_drift(&mut world.velocities, &masses, &moving);
        }
    }

    // The other half of the drift, then the forces at the new positions.
    for &index in &moving {
        for axis in 0..3 {
            world.positions[index][axis] += 0.5 * time_step * world.velocities[index][axis];
        }
    }
    let at_new_positions = match evaluate(world, calculator, false) {
        Ok(at_new_positions) => at_new_positions,
        Err(failure) => {
            before.put_back(world);
            return Err(failure);
        }
    };
    // The energy must have changed by what the forces did. If it did not, the calculator has
    // gone over to another solution for the electrons: the step is computed again from
    // scratch, and that is what the run goes on with.
    let carried = EnergyOverAStep::of(&before.positions, world, calculation, &at_new_positions);
    let mut restarted = None;
    let mut at_new_positions = at_new_positions;
    if !carried.is_explained_by_the_forces() {
        let from_scratch = match evaluate(world, calculator, true) {
            Ok(from_scratch) => from_scratch,
            Err(failure) => {
                before.put_back(world);
                return Err(failure);
            }
        };
        let again = EnergyOverAStep::of(&before.positions, world, calculation, &from_scratch);
        restarted = Some(ElectronsRestarted {
            jump: carried.unexplained(),
            agrees_now: again.is_explained_by_the_forces(),
        });
        at_new_positions = from_scratch;
    }
    *calculation = at_new_positions;

    // The other half of the kick, from the new forces.
    let forces = &calculation.forces;
    for &index in &moving {
        let kick = 0.5 * time_step / masses[index];
        for axis in 0..3 {
            world.velocities[index][axis] += kick * forces[index][axis];
        }
    }

    world.time_fs += dt_fs;
    world.step += 1;
    Ok(restarted)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::calculator::Computed;
    use crate::quantity::{Duration, Length, Quantity, StiffnessUnit};
    use crate::vector::{distance, scale, unit};
    use crate::world::tests::water;

    /// A calculator for tests: every pair of atoms is joined by a spring of the same rest
    /// length. It has an exact energy and exact forces, and needs no quantum chemistry.
    pub(crate) struct Springs {
        pub rest_length: f64,
        pub stiffness: f64,
        /// Fail on every call from this one on (counting from 0).
        pub fail_from_call: Option<usize>,
        pub calls: usize,
        /// Go over to another solution on this call (counting from 0): from then on the
        /// energy is off by `astray_by`, with the same forces, as a calculator is that has
        /// found other electrons for the same atoms.
        pub goes_astray_at_call: Option<usize>,
        /// How far off the energy of the other solution is, in hartree.
        pub astray_by: f64,
        /// Whether a calculation from scratch finds the way back.
        pub comes_back_from_scratch: bool,
        /// Whether it is on the other solution now.
        pub astray: bool,
        /// How many calculations were asked for from scratch.
        pub calls_from_scratch: usize,
    }

    impl Springs {
        pub(crate) fn new() -> Springs {
            Springs {
                rest_length: 1.8,
                stiffness: 0.5,
                fail_from_call: None,
                calls: 0,
                goes_astray_at_call: None,
                astray_by: 0.0,
                comes_back_from_scratch: true,
                astray: false,
                calls_from_scratch: 0,
            }
        }
    }

    impl Calculator for Springs {
        fn compute(&mut self, request: &Request) -> Result<Computed, Failure> {
            let call = self.calls;
            self.calls += 1;
            if self.fail_from_call.is_some_and(|first| call >= first) {
                return Err(Failure {
                    message: "the springs gave way".into(),
                    converged: false,
                });
            }

            if self.goes_astray_at_call == Some(call) {
                self.astray = true;
            }
            if request.fresh {
                self.calls_from_scratch += 1;
                if self.comes_back_from_scratch {
                    self.astray = false;
                }
            }

            let count = request.positions.len();
            let mut energy = if self.astray { self.astray_by } else { 0.0 };
            let mut forces = vec![ZERO; count];
            for first in 0..count {
                for second in (first + 1)..count {
                    let separation = distance(request.positions[first], request.positions[second]);
                    let stretch = separation - self.rest_length;
                    energy += 0.5 * self.stiffness * stretch * stretch;
                    let towards_second = unit(subtract(
                        request.positions[second],
                        request.positions[first],
                    ));
                    let pull = scale(towards_second, self.stiffness * stretch);
                    for axis in 0..3 {
                        forces[first][axis] += pull[axis];
                        forces[second][axis] -= pull[axis];
                    }
                }
            }
            Ok(Computed {
                energy,
                forces,
                charges: vec![0.0; count],
                electrons: None,
            })
        }
    }

    fn total_energy(world: &World, calculation: &Calculation) -> f64 {
        let kinetic = kinetic_energy(&world.velocities, &world.masses(), &world.present_indices());
        calculation.potential_energy + kinetic
    }

    /// Water on springs, hot, with or without a thermostat and a wall.
    fn hot_water(thermostat: bool, wall: bool) -> World {
        let mut world = water();
        if !thermostat {
            world.model.dynamics.thermostat = None;
        }
        if !wall {
            world.model.wall = None;
        }
        let masses = world.masses();
        let everyone = world.present_indices();
        let mut stream = RandomStream::from_seed(11);
        thermal_velocities(
            &mut world.velocities,
            &masses,
            &everyone,
            3000.0,
            &mut stream,
        );
        world
    }

    #[test]
    fn the_energy_of_a_step_is_judged_against_the_work_of_the_forces() {
        let judged = |change: f64, expected: f64, work: f64| {
            let over_a_step = EnergyOverAStep {
                change,
                expected,
                work,
            };
            over_a_step.is_explained_by_the_forces()
        };
        // (change of the energy, what the forces say, the work there was, explained?)
        let cases = [
            // The forces account for it.
            (-0.010, -0.010, 0.010, true),
            // Off by the curvature of the surface: a few hundredths of the work.
            (-0.0103, -0.010, 0.010, true),
            // Off by as much as the work itself, as a hot run with a long step is.
            (-0.020, -0.010, 0.010, true),
            // Off by more than twice the work: another solution.
            (-0.035, -0.010, 0.010, false),
            (0.015, -0.010, 0.010, false),
            // What happened in the page: 1.7 hartree lower, with a little work done.
            (-1.733, -0.002, 0.004, false),
            // At rest there is no work to judge against: noise is let through, a jump is not.
            (2e-5, 0.0, 0.0, true),
            (-2e-5, 0.0, 0.0, true),
            (3e-4, 0.0, 0.0, false),
            (-1.7, 0.0, 0.0, false),
        ];
        for (change, expected, work, explained) in cases {
            assert_eq!(
                judged(change, expected, work),
                explained,
                "a change of {change} where the forces say {expected}, over {work} of work"
            );
        }
    }

    #[test]
    fn an_honest_run_never_has_its_electrons_started_again() {
        // Every way a step can go: with and without the thermostat's kicks, with and without
        // a wall the atoms run into, cold and hot, and standing still.
        for thermostat in [false, true] {
            for wall in [false, true] {
                let mut world = hot_water(thermostat, wall);
                let mut springs = Springs::new();
                let mut calculation = evaluate(&world, &mut springs, false).unwrap();
                for step_number in 0..400 {
                    let restarted = step(&mut world, &mut calculation, &mut springs).unwrap();
                    assert_eq!(
                        restarted, None,
                        "step {step_number}, thermostat {thermostat}, wall {wall}"
                    );
                }
                assert_eq!(springs.calls_from_scratch, 0);
            }
        }
        // At rest at the bottom of the springs: nothing moves, and nothing is suspected.
        let mut at_rest = water();
        at_rest.model.dynamics.thermostat = None;
        let mut springs = Springs::new();
        let mut calculation = evaluate(&at_rest, &mut springs, false).unwrap();
        for _ in 0..50 {
            assert_eq!(
                step(&mut at_rest, &mut calculation, &mut springs).unwrap(),
                None
            );
        }
    }

    #[test]
    fn a_calculator_that_goes_astray_is_started_again_and_the_run_is_as_if_it_had_not() {
        for thermostat in [false, true] {
            for wall in [false, true] {
                let mut disturbed = hot_water(thermostat, wall);
                let mut undisturbed = hot_water(thermostat, wall);
                let mut astray = Springs::new();
                // The first call is for the forces at the start; the sixth step is call 6.
                astray.goes_astray_at_call = Some(6);
                astray.astray_by = -1.7;
                let mut honest = Springs::new();
                let mut calculation = evaluate(&disturbed, &mut astray, false).unwrap();
                let mut honest_calculation = evaluate(&undisturbed, &mut honest, false).unwrap();

                let mut restarts = Vec::new();
                for step_number in 1..=20 {
                    let restarted = step(&mut disturbed, &mut calculation, &mut astray).unwrap();
                    step(&mut undisturbed, &mut honest_calculation, &mut honest).unwrap();
                    if let Some(restarted) = restarted {
                        restarts.push((step_number, restarted));
                    }
                }
                // It was noticed on the step it happened on, once, and put right.
                assert_eq!(restarts.len(), 1, "thermostat {thermostat}, wall {wall}");
                let (step_number, restarted) = restarts[0];
                assert_eq!(step_number, 6);
                assert!((restarted.jump + 1.7).abs() < 0.05, "{}", restarted.jump);
                assert!(restarted.agrees_now);
                assert_eq!(astray.calls_from_scratch, 1);
                // The run went the way it would have gone, to the bit.
                assert_eq!(disturbed.positions, undisturbed.positions);
                assert_eq!(disturbed.velocities, undisturbed.velocities);
                assert_eq!(calculation, honest_calculation);
            }
        }
    }

    #[test]
    fn a_solution_that_stays_even_from_scratch_is_reported_once_and_the_run_goes_on() {
        let mut world = hot_water(false, false);
        let mut springs = Springs::new();
        springs.goes_astray_at_call = Some(3);
        springs.astray_by = 0.9;
        springs.comes_back_from_scratch = false;
        let mut calculation = evaluate(&world, &mut springs, false).unwrap();

        let mut restarts = Vec::new();
        for step_number in 1..=20 {
            if let Some(restarted) = step(&mut world, &mut calculation, &mut springs).unwrap() {
                restarts.push((step_number, restarted));
            }
        }
        // From scratch the energy is off all the same: the step says so and goes on with it,
        // and the steps after it, which agree with one another, are not suspected.
        assert_eq!(restarts.len(), 1);
        assert_eq!(restarts[0].0, 3);
        assert!(!restarts[0].1.agrees_now);
        assert_eq!(world.step, 20);
    }

    #[test]
    fn a_calculator_that_fails_when_started_again_leaves_the_world_as_it_was() {
        let mut world = hot_water(true, true);
        let mut springs = Springs::new();
        // Call 4 goes astray; the calculation from scratch that follows is call 5, and fails.
        springs.goes_astray_at_call = Some(4);
        springs.astray_by = -1.7;
        springs.fail_from_call = Some(5);
        let mut calculation = evaluate(&world, &mut springs, false).unwrap();
        for _ in 0..3 {
            step(&mut world, &mut calculation, &mut springs).unwrap();
        }
        let before = world.clone();
        let calculation_before = calculation.clone();
        let failure = step(&mut world, &mut calculation, &mut springs).unwrap_err();
        assert_eq!(failure.message, "the springs gave way");
        assert_eq!(world.positions, before.positions);
        assert_eq!(world.velocities, before.velocities);
        assert_eq!(world.thermostat_stream, before.thermostat_stream);
        assert_eq!(world.step, before.step);
        assert_eq!(calculation, calculation_before);
    }

    /// Runs water on springs without a thermostat for 100 fs and returns how far the total
    /// energy strayed from its value at the start.
    fn largest_energy_error(dt_fs: f64) -> f64 {
        let mut world = water();
        world.model.dynamics.thermostat = None;
        world.model.dynamics.dt = Duration::femtoseconds(dt_fs);
        let mut springs = Springs::new();
        let mut calculation = evaluate(&world, &mut springs, false).unwrap();
        let energy_at_start = total_energy(&world, &calculation);

        let steps = (100.0 / dt_fs).round() as usize;
        let mut largest: f64 = 0.0;
        for _ in 0..steps {
            step(&mut world, &mut calculation, &mut springs).unwrap();
            let energy = total_energy(&world, &calculation);
            largest = largest.max((energy - energy_at_start).abs());
        }
        largest
    }

    #[test]
    fn without_a_thermostat_the_energy_is_conserved_to_second_order() {
        // The scheme is of second order: half the time step, a quarter of the error.
        let coarse = largest_energy_error(0.2);
        let fine = largest_energy_error(0.1);
        assert!(fine < 1e-3, "the total energy strayed by {fine} hartree");
        let ratio = coarse / fine;
        assert!(
            (3.0..5.0).contains(&ratio),
            "the error fell {ratio} times, not 4"
        );
    }

    #[test]
    fn a_world_without_atoms_only_lets_time_pass() {
        let mut world = World::empty(water().model);
        let mut springs = Springs::new();
        let mut calculation = evaluate(&world, &mut springs, false).unwrap();
        for _ in 0..4 {
            step(&mut world, &mut calculation, &mut springs).unwrap();
        }
        assert_eq!(world.step, 4);
        assert!((world.time_fs - 2.0).abs() < 1e-12);
        assert_eq!(springs.calls, 0, "there is nothing to compute");
    }

    #[test]
    fn a_step_advances_the_clock() {
        let mut world = water();
        let mut springs = Springs::new();
        let mut calculation = evaluate(&world, &mut springs, false).unwrap();
        for _ in 0..10 {
            step(&mut world, &mut calculation, &mut springs).unwrap();
        }
        assert_eq!(world.step, 10);
        assert!((world.time_fs - 5.0).abs() < 1e-12);
    }

    #[test]
    fn the_thermostat_holds_the_temperature() {
        let mut world = water();
        let mut springs = Springs::new();
        let mut calculation = evaluate(&world, &mut springs, false).unwrap();

        let masses = world.masses();
        let atoms = world.present_indices();
        let mut sum = 0.0;
        let mut samples = 0;
        for step_number in 0..40_000 {
            step(&mut world, &mut calculation, &mut springs).unwrap();
            if step_number >= 5_000 {
                sum += temperature(&world.velocities, &masses, &atoms);
                samples += 1;
            }
        }
        let mean = sum / samples as f64;
        assert!((mean - 300.0).abs() < 30.0, "mean temperature {mean} K");
    }

    #[test]
    fn a_failed_step_leaves_the_world_as_it_was() {
        let mut world = water();
        let mut springs = Springs::new();
        let mut calculation = evaluate(&world, &mut springs, false).unwrap();
        step(&mut world, &mut calculation, &mut springs).unwrap();

        let before = world.clone();
        let computed_before = calculation.clone();
        springs.fail_from_call = Some(0);
        let failure = step(&mut world, &mut calculation, &mut springs).unwrap_err();
        assert!(!failure.converged);
        assert_eq!(world.positions, before.positions);
        assert_eq!(world.velocities, before.velocities);
        assert_eq!(world.step, before.step);
        assert!(before.thermostat_stream.is_some());
        assert_eq!(
            world.thermostat_stream, before.thermostat_stream,
            "the thermostat's stream went back too"
        );
        assert_eq!(
            calculation, computed_before,
            "and the forces are those of that world"
        );
    }

    #[test]
    fn thermal_velocities_are_exactly_at_the_temperature_and_without_drift() {
        let world = water();
        let masses = world.masses();
        let atoms = world.present_indices();
        let mut velocities = world.velocities.clone();
        let mut stream = RandomStream::from_seed(7);
        thermal_velocities(&mut velocities, &masses, &atoms, 300.0, &mut stream);

        assert!((temperature(&velocities, &masses, &atoms) - 300.0).abs() < 1e-9);
        for axis in 0..3 {
            let momentum: f64 = atoms.iter().map(|&i| masses[i] * velocities[i][axis]).sum();
            assert!(momentum.abs() < 1e-12);
        }
    }

    #[test]
    fn the_wall_pushes_back_only_beyond_its_radius() {
        let mut world = water();
        // The oxygen is at the centre; the hydrogens, 0.96 Å away, are beyond the wall.
        world.model.wall = Some(crate::model::Wall {
            center: Length::angstrom(ZERO),
            radius: Length::angstrom(0.5),
            k: Quantity::new(200.0, StiffnessUnit::KcalPerMolPerAngstrom2),
        });
        let mut forces = vec![ZERO; 3];
        let energy = add_wall(&world.model, &world.positions, &mut forces, &[0, 1, 2]);

        assert_eq!(forces[0], ZERO, "the oxygen is at the centre");
        assert!(energy > 0.0);
        let outward = unit(world.positions[1]);
        let along =
            forces[1][0] * outward[0] + forces[1][1] * outward[1] + forces[1][2] * outward[2];
        assert!(
            along < 0.0,
            "the force on a hydrogen beyond the wall points inwards"
        );
    }
}
