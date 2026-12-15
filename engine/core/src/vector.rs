//! Vectors in three dimensions, rotations, and the two pieces of linear algebra the engine
//! needs: the eigenvectors of a small symmetric matrix and the best overlay of two sets of
//! points.

/// A vector or a point: x, y, z.
pub type Vec3 = [f64; 3];

/// A 3 × 3 matrix, row by row.
pub type Matrix3 = [[f64; 3]; 3];

pub const ZERO: Vec3 = [0.0, 0.0, 0.0];

pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn subtract(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale(a: Vec3, factor: f64) -> Vec3 {
    [a[0] * factor, a[1] * factor, a[2] * factor]
}

pub fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn length(a: Vec3) -> f64 {
    dot(a, a).sqrt()
}

pub fn distance(a: Vec3, b: Vec3) -> f64 {
    length(subtract(a, b))
}

/// The vector of length one in the same direction; the zero vector stays zero.
pub fn unit(a: Vec3) -> Vec3 {
    let size = length(a);
    if size > 0.0 {
        scale(a, 1.0 / size)
    } else {
        ZERO
    }
}

/// The angle between two vectors, in radians.
pub fn angle_between(a: Vec3, b: Vec3) -> f64 {
    let cosine = dot(unit(a), unit(b));
    cosine.clamp(-1.0, 1.0).acos()
}

/// The mean of the chosen points.
pub fn centroid(points: &[Vec3], indices: &[usize]) -> Vec3 {
    let count = indices.len() as f64;
    let mut centre = ZERO;
    for &index in indices {
        for axis in 0..3 {
            centre[axis] += points[index][axis] / count;
        }
    }
    centre
}

/// Turns `vector` about the unit vector `axis` by `angle` radians (Rodrigues' formula).
pub fn rotate_about_axis(vector: Vec3, axis: Vec3, angle: f64) -> Vec3 {
    let cosine = angle.cos();
    let sine = angle.sin();
    let along_axis = dot(axis, vector);
    let perpendicular = cross(axis, vector);
    let mut turned = ZERO;
    for k in 0..3 {
        turned[k] =
            vector[k] * cosine + perpendicular[k] * sine + axis[k] * along_axis * (1.0 - cosine);
    }
    turned
}

/// A rotation given by the axis it turns about and the angle in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AxisAngle {
    pub axis: Vec3,
    pub angle: f64,
}

/// The rotation that turns the unit vector `from` onto the unit vector `to`.
pub fn rotation_between(from: Vec3, to: Vec3) -> AxisAngle {
    let cosine = dot(from, to).clamp(-1.0, 1.0);
    let mut axis = cross(from, to);
    let vectors_are_parallel = length(axis) < 1e-12;
    if vectors_are_parallel {
        if cosine > 0.0 {
            return AxisAngle {
                axis: [1.0, 0.0, 0.0],
                angle: 0.0,
            };
        }
        // The vectors are opposite: any axis perpendicular to `from` turns one onto the other.
        let helper = if from[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        axis = cross(from, helper);
    }
    AxisAngle {
        axis: unit(axis),
        angle: cosine.acos(),
    }
}

pub fn apply_matrix(matrix: &Matrix3, vector: Vec3) -> Vec3 {
    let mut result = ZERO;
    for row in 0..3 {
        result[row] =
            matrix[row][0] * vector[0] + matrix[row][1] * vector[1] + matrix[row][2] * vector[2];
    }
    result
}

/// One eigenvalue of a matrix with its eigenvector.
#[derive(Clone, Copy, Debug)]
pub struct Eigenpair<const N: usize> {
    pub value: f64,
    pub vector: [f64; N],
}

/// The eigenvalues and eigenvectors of a symmetric matrix, the smallest eigenvalue first.
///
/// Jacobi's method: plane rotations that remove the off-diagonal elements one at a time,
/// repeated until nothing is left of them. It is slow for large matrices and exact enough for
/// the 3 × 3 and 4 × 4 ones the engine has.
pub fn symmetric_eigenpairs<const N: usize>(matrix: [[f64; N]; N]) -> [Eigenpair<N>; N] {
    const MAX_SWEEPS: usize = 100;
    const CONVERGED_BELOW: f64 = 1e-30;
    const NEGLIGIBLE_ELEMENT: f64 = 1e-300;

    let mut a = matrix;
    let mut vectors = [[0.0; N]; N];
    for i in 0..N {
        vectors[i][i] = 1.0;
    }

    for _ in 0..MAX_SWEEPS {
        let mut off_diagonal = 0.0;
        for p in 0..N {
            for q in (p + 1)..N {
                off_diagonal += a[p][q] * a[p][q];
            }
        }
        if off_diagonal < CONVERGED_BELOW {
            break;
        }

        for p in 0..N {
            for q in (p + 1)..N {
                if a[p][q].abs() < NEGLIGIBLE_ELEMENT {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let sign = if theta < 0.0 { -1.0 } else { 1.0 };
                let tangent = sign / (theta.abs() + (theta * theta + 1.0).sqrt());
                let cosine = 1.0 / (tangent * tangent + 1.0).sqrt();
                let sine = tangent * cosine;

                for k in 0..N {
                    let (akp, akq) = (a[k][p], a[k][q]);
                    a[k][p] = cosine * akp - sine * akq;
                    a[k][q] = sine * akp + cosine * akq;
                }
                for k in 0..N {
                    let (apk, aqk) = (a[p][k], a[q][k]);
                    a[p][k] = cosine * apk - sine * aqk;
                    a[q][k] = sine * apk + cosine * aqk;
                }
                for k in 0..N {
                    let (vkp, vkq) = (vectors[k][p], vectors[k][q]);
                    vectors[k][p] = cosine * vkp - sine * vkq;
                    vectors[k][q] = sine * vkp + cosine * vkq;
                }
            }
        }
    }

    let mut pairs = [Eigenpair {
        value: 0.0,
        vector: [0.0; N],
    }; N];
    for column in 0..N {
        pairs[column].value = a[column][column];
        for row in 0..N {
            pairs[column].vector[row] = vectors[row][column];
        }
    }
    pairs.sort_by(|left, right| left.value.total_cmp(&right.value));
    pairs
}

/// The rotation matrix that best turns the points `moving` onto the points `fixed`.
///
/// Both sets are given about their own centres, and `weights` says how much each pair counts.
/// This is Horn's quaternion method, which also copes with points that lie in a plane or on a
/// line.
pub fn best_rotation(moving: &[Vec3], fixed: &[Vec3], weights: &[f64]) -> Matrix3 {
    let mut correlation = [[0.0; 3]; 3];
    for ((point, target), weight) in moving.iter().zip(fixed).zip(weights) {
        for row in 0..3 {
            for column in 0..3 {
                correlation[row][column] += weight * point[row] * target[column];
            }
        }
    }
    let [[xx, xy, xz], [yx, yy, yz], [zx, zy, zz]] = correlation;

    let quaternion_matrix = [
        [xx + yy + zz, yz - zy, zx - xz, xy - yx],
        [yz - zy, xx - yy - zz, xy + yx, zx + xz],
        [zx - xz, xy + yx, -xx + yy - zz, yz + zy],
        [xy - yx, zx + xz, yz + zy, -xx - yy + zz],
    ];
    // The quaternion of the best rotation is the eigenvector of the largest eigenvalue.
    let pairs = symmetric_eigenpairs(quaternion_matrix);
    let [q0, q1, q2, q3] = pairs[3].vector;

    [
        [
            q0 * q0 + q1 * q1 - q2 * q2 - q3 * q3,
            2.0 * (q1 * q2 - q0 * q3),
            2.0 * (q1 * q3 + q0 * q2),
        ],
        [
            2.0 * (q1 * q2 + q0 * q3),
            q0 * q0 - q1 * q1 + q2 * q2 - q3 * q3,
            2.0 * (q2 * q3 - q0 * q1),
        ],
        [
            2.0 * (q1 * q3 - q0 * q2),
            2.0 * (q2 * q3 + q0 * q1),
            q0 * q0 - q1 * q1 - q2 * q2 + q3 * q3,
        ],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn close(a: Vec3, b: Vec3) -> bool {
        distance(a, b) < 1e-12
    }

    #[test]
    fn a_quarter_turn_about_z_takes_x_to_y() {
        let turned = rotate_about_axis([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], PI / 2.0);
        assert!(close(turned, [0.0, 1.0, 0.0]));
    }

    #[test]
    fn rotation_between_turns_one_vector_onto_the_other() {
        let from = unit([1.0, 2.0, 3.0]);
        let to = unit([-2.0, 0.5, 1.0]);
        let rotation = rotation_between(from, to);
        assert!(close(
            rotate_about_axis(from, rotation.axis, rotation.angle),
            to
        ));
    }

    #[test]
    fn rotation_between_opposite_vectors_is_a_half_turn() {
        let from = [0.0, 0.0, 1.0];
        let rotation = rotation_between(from, [0.0, 0.0, -1.0]);
        assert!((rotation.angle - PI).abs() < 1e-12);
        assert!(close(
            rotate_about_axis(from, rotation.axis, rotation.angle),
            [0.0, 0.0, -1.0]
        ));
    }

    #[test]
    fn eigenpairs_come_smallest_first() {
        let matrix = [[2.0, 1.0, 0.0], [1.0, 2.0, 0.0], [0.0, 0.0, 5.0]];
        let pairs = symmetric_eigenpairs(matrix);
        assert!((pairs[0].value - 1.0).abs() < 1e-12);
        assert!((pairs[1].value - 3.0).abs() < 1e-12);
        assert!((pairs[2].value - 5.0).abs() < 1e-12);
    }

    #[test]
    fn best_rotation_recovers_a_known_rotation() {
        let axis = unit([1.0, 1.0, 0.5]);
        let angle = 0.7;
        let moving = [
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 1.0, 0.0],
        ];
        let fixed: Vec<Vec3> = moving
            .iter()
            .map(|point| rotate_about_axis(*point, axis, angle))
            .collect();
        let rotation = best_rotation(&moving, &fixed, &[1.0, 2.0, 3.0, 1.0]);
        for (point, target) in moving.iter().zip(&fixed) {
            assert!(distance(apply_matrix(&rotation, *point), *target) < 1e-10);
        }
    }
}
