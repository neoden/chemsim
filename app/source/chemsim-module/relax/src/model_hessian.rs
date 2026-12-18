//! A guess at the Hessian of a molecule from its geometry alone.
//!
//! The model Hessian of Lindh, Bernhardsson, Karlström and Malmqvist (Chem. Phys. Lett. 241
//! (1995) 423): every pair of atoms is a spring along the line between them, every three a
//! spring on the angle, every four a spring on the torsion. The stiffness of each falls off
//! with distance as `exp(alpha (r0² − r²))`, so that only neighbours count and no list of
//! bonds is needed. `alpha` and `r0` go by the periods of the two atoms (the first, the
//! second, the third and beyond).

type Vec3 = [f64; 3];

/// `ALPHA[period of one atom][period of the other]`, in bohr⁻².
const ALPHA: [[f64; 3]; 3] = [
    [1.0, 0.3949, 0.3949],
    [0.3949, 0.28, 0.28],
    [0.3949, 0.28, 0.28],
];

/// `R0[period of one atom][period of the other]`, in bohr.
const R0: [[f64; 3]; 3] = [[1.35, 2.10, 2.53], [2.10, 2.87, 3.40], [2.53, 3.40, 3.40]];

/// The stiffness of a stretch, in hartree per bohr².
const STRETCH: f64 = 0.45;
/// The stiffness of a bend, in hartree per radian².
const BEND: f64 = 0.15;
/// The stiffness of a torsion, in hartree per radian².
const TORSION: f64 = 0.005;

/// Pairs, triples and fours whose closeness is below this are left out.
const WEAKEST: f64 = 1e-3;

/// An angle whose sine is below this is nearly straight: it has no direction to open in.
const SINE_OF_A_STRAIGHT_ANGLE: f64 = 0.15;

/// The same for the two ends of a torsion, as the square of the sine.
const SINE_SQUARED_OF_A_STRAIGHT_END: f64 = 0.0225;

/// What is added to the stiffness of every direction before the model is inverted. The model
/// gives none to the molecule moving or turning as a whole, and next to none to what is held
/// by weak contacts alone. In hartree per bohr².
pub const FLOOR: f64 = 0.01;

/// 0 for the first period, 1 for the second, 2 for the third and beyond.
fn period(atomic_number: usize) -> usize {
    if atomic_number <= 2 {
        0
    } else if atomic_number <= 10 {
        1
    } else {
        2
    }
}

fn subtract(first: Vec3, second: Vec3) -> Vec3 {
    [
        first[0] - second[0],
        first[1] - second[1],
        first[2] - second[2],
    ]
}

fn dot(first: Vec3, second: Vec3) -> f64 {
    first[0] * second[0] + first[1] * second[1] + first[2] * second[2]
}

fn cross(first: Vec3, second: Vec3) -> Vec3 {
    [
        first[1] * second[2] - first[2] * second[1],
        first[2] * second[0] - first[0] * second[2],
        first[0] * second[1] - first[1] * second[0],
    ]
}

fn scaled(vector: Vec3, factor: f64) -> Vec3 {
    [vector[0] * factor, vector[1] * factor, vector[2] * factor]
}

/// The model while it is put together: the matrix and what it needs to know of the atoms.
struct Model<'a> {
    /// The positions of the atoms, three numbers for each.
    coordinates: &'a [f64],
    atom_count: usize,
    /// `3·atoms × 3·atoms`, row by row.
    hessian: Vec<f64>,
    /// How close each pair of atoms is: `closeness[first · atoms + second]`, 0 for pairs
    /// that are left out.
    closeness: Vec<f64>,
    /// For each atom, the atoms close to it.
    neighbours: Vec<Vec<usize>>,
}

impl Model<'_> {
    fn position(&self, atom: usize) -> Vec3 {
        [
            self.coordinates[3 * atom],
            self.coordinates[3 * atom + 1],
            self.coordinates[3 * atom + 2],
        ]
    }

    /// The vector to `atom` from `origin`.
    fn vector(&self, atom: usize, origin: usize) -> Vec3 {
        subtract(self.position(atom), self.position(origin))
    }

    fn closeness_of(&self, first: usize, second: usize) -> f64 {
        self.closeness[first * self.atom_count + second]
    }

    /// Adds a spring of this stiffness on one internal coordinate (a distance, an angle, a
    /// torsion). `gradients[i]` is how the coordinate changes when `atoms[i]` moves. The
    /// spring adds `stiffness · gradient · gradientᵀ` to the matrix.
    fn add_spring(&mut self, stiffness: f64, atoms: &[usize], gradients: &[Vec3]) {
        let size = 3 * self.atom_count;
        for (first, &first_atom) in atoms.iter().enumerate() {
            for (second, &second_atom) in atoms.iter().enumerate() {
                for axis in 0..3 {
                    let row = (3 * first_atom + axis) * size + 3 * second_atom;
                    let weight = stiffness * gradients[first][axis];
                    self.hessian[row] += weight * gradients[second][0];
                    self.hessian[row + 1] += weight * gradients[second][1];
                    self.hessian[row + 2] += weight * gradients[second][2];
                }
            }
        }
    }

    fn find_the_close_pairs(&mut self, atomic_numbers: &[usize]) {
        for first in 0..self.atom_count {
            for second in 0..first {
                let between = self.vector(first, second);
                let first_period = period(atomic_numbers[first]);
                let second_period = period(atomic_numbers[second]);
                let alpha = ALPHA[first_period][second_period];
                let r0 = R0[first_period][second_period];
                let closeness = f64::exp(alpha * (r0 * r0 - dot(between, between)));
                if closeness < WEAKEST {
                    continue;
                }
                self.closeness[first * self.atom_count + second] = closeness;
                self.closeness[second * self.atom_count + first] = closeness;
                self.neighbours[first].push(second);
                self.neighbours[second].push(first);
            }
        }
    }

    /// The spring on the distance between two close atoms.
    fn add_stretch(&mut self, first: usize, second: usize) {
        let between = self.vector(first, second);
        let length = dot(between, between).sqrt();
        let along = scaled(between, 1.0 / length);
        let stiffness = STRETCH * self.closeness_of(first, second);
        self.add_spring(stiffness, &[first, second], &[along, scaled(along, -1.0)]);
    }

    /// The spring on the angle `first – vertex – second`.
    fn add_bend(&mut self, first: usize, vertex: usize, second: usize) {
        let closeness = self.closeness_of(first, vertex) * self.closeness_of(vertex, second);
        if closeness < WEAKEST {
            return;
        }
        let to_first = self.vector(first, vertex);
        let to_second = self.vector(second, vertex);
        let first_length = dot(to_first, to_first).sqrt();
        let second_length = dot(to_second, to_second).sqrt();
        let first_unit = scaled(to_first, 1.0 / first_length);
        let second_unit = scaled(to_second, 1.0 / second_length);
        let cosine = dot(first_unit, second_unit);
        let sine = f64::max(0.0, 1.0 - cosine * cosine).sqrt();
        if sine < SINE_OF_A_STRAIGHT_ANGLE {
            return;
        }

        let mut of_first = [0.0; 3];
        let mut of_second = [0.0; 3];
        let mut of_vertex = [0.0; 3];
        for axis in 0..3 {
            of_first[axis] =
                (cosine * first_unit[axis] - second_unit[axis]) / (first_length * sine);
            of_second[axis] =
                (cosine * second_unit[axis] - first_unit[axis]) / (second_length * sine);
            of_vertex[axis] = -of_first[axis] - of_second[axis];
        }
        self.add_spring(
            BEND * closeness,
            &[first, vertex, second],
            &[of_first, of_vertex, of_second],
        );
    }

    /// The spring on the torsion `start – near – far – end` about the line `near – far`.
    fn add_torsion(&mut self, start: usize, near: usize, far: usize, end: usize) {
        let closeness = self.closeness_of(start, near)
            * self.closeness_of(near, far)
            * self.closeness_of(far, end);
        if closeness < WEAKEST {
            return;
        }
        let first_bond = self.vector(near, start);
        let middle_bond = self.vector(far, near);
        let last_bond = self.vector(end, far);
        let first_normal = cross(first_bond, middle_bond);
        let second_normal = cross(middle_bond, last_bond);
        let middle_squared = dot(middle_bond, middle_bond);
        let first_normal_squared = dot(first_normal, first_normal);
        let second_normal_squared = dot(second_normal, second_normal);

        // Either end nearly in line with the axis: no torsion to speak of.
        let start_is_in_line = first_normal_squared
            < SINE_SQUARED_OF_A_STRAIGHT_END * dot(first_bond, first_bond) * middle_squared;
        let end_is_in_line = second_normal_squared
            < SINE_SQUARED_OF_A_STRAIGHT_END * dot(last_bond, last_bond) * middle_squared;
        if start_is_in_line || end_is_in_line {
            return;
        }

        let middle_length = middle_squared.sqrt();
        let of_start = scaled(first_normal, -middle_length / first_normal_squared);
        let of_end = scaled(second_normal, middle_length / second_normal_squared);
        let first_along_middle = dot(first_bond, middle_bond) / middle_squared;
        let last_along_middle = dot(last_bond, middle_bond) / middle_squared;
        let mut of_near = [0.0; 3];
        let mut of_far = [0.0; 3];
        for axis in 0..3 {
            of_near[axis] =
                last_along_middle * of_end[axis] - (1.0 + first_along_middle) * of_start[axis];
            of_far[axis] =
                first_along_middle * of_start[axis] - (1.0 + last_along_middle) * of_end[axis];
        }
        self.add_spring(
            TORSION * closeness,
            &[start, near, far, end],
            &[of_start, of_near, of_far, of_end],
        );
    }
}

/// The model Hessian of a molecule.
///
/// `atomic_numbers`: one for each atom. `coordinates`: their positions in bohr, three numbers
/// for each atom. Returns the matrix of `3·atoms × 3·atoms` numbers row by row, in hartree
/// per bohr².
pub fn model_hessian(atomic_numbers: &[usize], coordinates: &[f64]) -> Vec<f64> {
    let atom_count = atomic_numbers.len();
    let size = 3 * atom_count;
    let mut model = Model {
        coordinates,
        atom_count,
        hessian: vec![0.0; size * size],
        closeness: vec![0.0; atom_count * atom_count],
        neighbours: vec![Vec::new(); atom_count],
    };
    model.find_the_close_pairs(atomic_numbers);

    for near in 0..atom_count {
        let neighbours_of_near = model.neighbours[near].clone();
        for &far in &neighbours_of_near {
            // Each pair is met twice, from either end: the stretch is added once.
            if far < near {
                model.add_stretch(near, far);
            }
            // The angles at `near`, each once.
            for &other in &neighbours_of_near {
                if other < far {
                    model.add_bend(other, near, far);
                }
            }
            // The torsions about `near – far`, from the end with the larger number.
            if far > near {
                continue;
            }
            let neighbours_of_far = model.neighbours[far].clone();
            for &start in &neighbours_of_near {
                if start == far {
                    continue;
                }
                let start_is_close_enough =
                    model.closeness_of(start, near) * model.closeness_of(near, far) >= WEAKEST;
                if !start_is_close_enough {
                    continue;
                }
                for &end in &neighbours_of_far {
                    if end == near || end == start {
                        continue;
                    }
                    model.add_torsion(start, near, far, end);
                }
            }
        }
    }
    model.hessian
}

/// The inverse of the model Hessian, with [`FLOOR`] added to every direction: what a walk
/// downhill starts from. `n × n` numbers row by row, for `n` coordinates.
pub fn inverse_of_the_model(atomic_numbers: &[usize], coordinates: &[f64]) -> Vec<f64> {
    let size = coordinates.len();
    let mut matrix = model_hessian(atomic_numbers, coordinates);
    for coordinate in 0..size {
        matrix[coordinate * size + coordinate] += FLOOR;
    }
    inverse_of_positive_definite(matrix, size)
}

/// The inverse of a symmetric positive definite matrix, by its Cholesky factors.
fn inverse_of_positive_definite(mut matrix: Vec<f64>, size: usize) -> Vec<f64> {
    // matrix = L Lᵀ, with L left in the lower triangle.
    for column in 0..size {
        let mut diagonal = matrix[column * size + column];
        for earlier in 0..column {
            diagonal -= matrix[column * size + earlier] * matrix[column * size + earlier];
        }
        let diagonal = diagonal.sqrt();
        matrix[column * size + column] = diagonal;
        for row in (column + 1)..size {
            let mut value = matrix[row * size + column];
            for earlier in 0..column {
                value -= matrix[row * size + earlier] * matrix[column * size + earlier];
            }
            matrix[row * size + column] = value / diagonal;
        }
    }
    let lower = matrix;

    // The inverse column by column: L Lᵀ z = (the column of the unit matrix).
    let mut inverse = vec![0.0; size * size];
    let mut solution = vec![0.0; size];
    for column in 0..size {
        solution[..column].fill(0.0);
        for row in column..size {
            let mut value = if row == column { 1.0 } else { 0.0 };
            for earlier in column..row {
                value -= lower[row * size + earlier] * solution[earlier];
            }
            solution[row] = value / lower[row * size + row];
        }
        for row in (0..size).rev() {
            let mut value = solution[row];
            for later in (row + 1)..size {
                value -= lower[later * size + row] * solution[later];
            }
            solution[row] = value / lower[row * size + row];
        }
        for row in 0..size {
            inverse[row * size + column] = solution[row];
        }
    }
    inverse
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Water, in bohr.
    const WATER: [f64; 9] = [0.0, 0.0, 0.22, 0.0, 1.43, -0.88, 0.0, -1.43, -0.88];
    const WATER_NUMBERS: [usize; 3] = [8, 1, 1];

    fn times(matrix: &[f64], vector: &[f64]) -> Vec<f64> {
        let size = vector.len();
        let mut product = vec![0.0; size];
        for row in 0..size {
            for column in 0..size {
                product[row] += matrix[row * size + column] * vector[column];
            }
        }
        product
    }

    #[test]
    fn the_model_is_symmetric() {
        let hessian = model_hessian(&WATER_NUMBERS, &WATER);
        for row in 0..9 {
            for column in 0..row {
                let difference = hessian[row * 9 + column] - hessian[column * 9 + row];
                assert!(difference.abs() < 1e-14, "{row}, {column}: {difference}");
            }
        }
    }

    #[test]
    fn moving_the_whole_molecule_costs_nothing() {
        // The springs are on distances, angles and torsions, which do not change when every
        // atom moves the same way.
        let hessian = model_hessian(&WATER_NUMBERS, &WATER);
        for axis in 0..3 {
            let mut shift = vec![0.0; 9];
            for atom in 0..3 {
                shift[3 * atom + axis] = 1.0;
            }
            let force = times(&hessian, &shift);
            assert!(force.iter().all(|part| part.abs() < 1e-12), "{force:?}");
        }
    }

    #[test]
    fn turning_the_whole_molecule_costs_nothing() {
        let hessian = model_hessian(&WATER_NUMBERS, &WATER);
        // A small turn about an axis moves every atom across its distance from that axis.
        for axis in 0..3 {
            let next = (axis + 1) % 3;
            let last = (axis + 2) % 3;
            let mut turn = vec![0.0; 9];
            for atom in 0..3 {
                turn[3 * atom + next] = -WATER[3 * atom + last];
                turn[3 * atom + last] = WATER[3 * atom + next];
            }
            let force = times(&hessian, &turn);
            assert!(force.iter().all(|part| part.abs() < 1e-12), "{force:?}");
        }
    }

    #[test]
    fn pulling_an_atom_along_its_bond_meets_the_stiffness_of_a_bond() {
        let hessian = model_hessian(&WATER_NUMBERS, &WATER);
        // The first hydrogen, moved along the line from the oxygen to it.
        let bond = [
            WATER[3] - WATER[0],
            WATER[4] - WATER[1],
            WATER[5] - WATER[2],
        ];
        let length = (bond[0] * bond[0] + bond[1] * bond[1] + bond[2] * bond[2]).sqrt();
        let mut pull = vec![0.0; 9];
        for axis in 0..3 {
            pull[3 + axis] = bond[axis] / length;
        }
        let force = times(&hessian, &pull);
        let stiffness: f64 = force.iter().zip(&pull).map(|(a, b)| a * b).sum();
        assert!((0.3..2.0).contains(&stiffness), "{stiffness} Eh/bohr²");
    }

    #[test]
    fn a_straight_molecule_has_no_springs_on_its_straight_angles() {
        // Acetylene along z: H C C H. Its angles are straight and have no direction to open
        // in, so nothing resists an atom moved across the axis except the floor.
        let acetylene = [
            0.0, 0.0, 3.14, 0.0, 0.0, 1.13, 0.0, 0.0, -1.13, 0.0, 0.0, -3.14,
        ];
        let hessian = model_hessian(&[1, 6, 6, 1], &acetylene);
        assert!(hessian.iter().all(|element| element.is_finite()));
        let hydrogen_across = hessian[0];
        assert!(hydrogen_across.abs() < 1e-12, "{hydrogen_across}");
        let hydrogen_along = hessian[2 * 12 + 2];
        assert!(hydrogen_along > 0.1, "{hydrogen_along}");
        // The inverse exists all the same.
        let inverse = inverse_of_the_model(&[1, 6, 6, 1], &acetylene);
        assert!(inverse.iter().all(|element| element.is_finite()));
    }

    #[test]
    fn stretching_a_bond_is_stiff_and_bending_softer() {
        let hessian = model_hessian(&WATER_NUMBERS, &WATER);
        // The oxygen moved along z stretches both bonds; a hydrogen moved along x leaves the
        // plane, which no spring of three atoms resists.
        let oxygen_z = hessian[2 * 9 + 2];
        let hydrogen_x = hessian[3 * 9 + 3];
        assert!(oxygen_z > 0.1, "{oxygen_z}");
        assert!(hydrogen_x.abs() < 1e-12, "{hydrogen_x}");
    }

    #[test]
    fn the_inverse_is_the_inverse_of_the_model_with_its_floor() {
        let mut with_floor = model_hessian(&WATER_NUMBERS, &WATER);
        for coordinate in 0..9 {
            with_floor[coordinate * 9 + coordinate] += FLOOR;
        }
        let inverse = inverse_of_the_model(&WATER_NUMBERS, &WATER);
        for column in 0..9 {
            let mut unit = vec![0.0; 9];
            unit[column] = 1.0;
            let back = times(&with_floor, &times(&inverse, &unit));
            for row in 0..9 {
                let expected = if row == column { 1.0 } else { 0.0 };
                assert!((back[row] - expected).abs() < 1e-10, "{row}, {column}");
            }
        }
    }

    #[test]
    fn atoms_far_apart_have_no_spring_between_them() {
        // Two hydrogens 10 bohr apart.
        let hessian = model_hessian(&[1, 1], &[0.0, 0.0, 0.0, 10.0, 0.0, 0.0]);
        assert!(hessian.iter().all(|&element| element == 0.0));
    }
}
