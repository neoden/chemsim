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
        electronic_temperature_kelvin: world.model.engine.electronic_temperature.in_kelvin(),
        accuracy: world.model.engine.scf_accuracy,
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

/// One step. It starts from the calculation for the world as it stands and leaves the one for
/// the world as it becomes.
///
/// If the calculator fails, the world is put back exactly as it was, the thermostat's stream
/// included, the calculation stays the one for that world, and the failure is returned.
pub fn step(
    world: &mut World,
    calculation: &mut Calculation,
    calculator: &mut dyn Calculator,
) -> Result<(), Failure> {
    let masses = world.masses();
    // Only the atoms that are in the world move.
    let moving = world.present_indices();
    let time_step = world.model.dynamics.dt_fs() * ATOMIC_TIME_PER_FEMTOSECOND;
    let before = BeforeStep::of(world);

    if moving.is_empty() {
        // A world without atoms has nothing to compute: only its clock goes on.
        world.time_fs += world.model.dynamics.dt_fs();
        world.step += 1;
        return Ok(());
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
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::calculator::{Computed, Orbitals, Shell};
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
    }

    impl Springs {
        pub(crate) fn new() -> Springs {
            Springs {
                rest_length: 1.8,
                stiffness: 0.5,
                fail_from_call: None,
                calls: 0,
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

            let count = request.positions.len();
            let mut energy = 0.0;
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
            let orbitals = request.orbitals.then(|| orbitals_of_springs(count));
            Ok(Computed {
                energy,
                forces,
                charges: vec![0.0; count],
                orbitals,
            })
        }
    }

    /// Springs have no electrons. Asked for orbitals, they give one s function on each atom
    /// and one empty orbital on each function: enough to see where orbitals go.
    fn orbitals_of_springs(atom_count: usize) -> Orbitals {
        let mut coefficients = vec![vec![0.0; atom_count]; atom_count];
        let mut shells = Vec::new();
        for atom in 0..atom_count {
            coefficients[atom][atom] = 1.0;
            shells.push(Shell {
                atom,
                angular_momentum: 0,
                exponents: vec![1.0],
                contractions: vec![1.0],
            });
        }
        Orbitals {
            energies: vec![0.0; atom_count],
            occupations: vec![0.0; atom_count],
            occupations_up: vec![0.0; atom_count],
            coefficients,
            shells,
        }
    }

    fn total_energy(world: &World, calculation: &Calculation) -> f64 {
        let kinetic = kinetic_energy(&world.velocities, &world.masses(), &world.present_indices());
        calculation.potential_energy + kinetic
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
