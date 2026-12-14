// Small vector helpers for the scene core. Vectors are plain [x, y, z] arrays; positions
// are flat Float64Arrays of 3n numbers.

export const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
export const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
export const scale = (a, k) => [a[0] * k, a[1] * k, a[2] * k];
export const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
export const norm = (a) => Math.sqrt(dot(a, a));
export const unit = (a) => { const l = norm(a); return l > 0 ? scale(a, 1 / l) : [0, 0, 0]; };
export const atom = (x, i) => [x[3 * i], x[3 * i + 1], x[3 * i + 2]];
export const angleOf = (a, b) => Math.acos(Math.max(-1, Math.min(1, dot(unit(a), unit(b))))); // radians

export function centroid(x, idx) {
  const c = [0, 0, 0];
  for (const i of idx) for (let k = 0; k < 3; k++) c[k] += x[3 * i + k] / idx.length;
  return c;
}

// rotation of v about the unit axis u by angle a (Rodrigues)
export function rotate(v, u, a) {
  const c = Math.cos(a), s = Math.sin(a), d = dot(u, v), w = cross(u, v);
  return [0, 1, 2].map((k) => v[k] * c + w[k] * s + u[k] * d * (1 - c));
}

// the rotation (axis, angle) that turns unit vector a onto unit vector b
export function rotationBetween(a, b) {
  const c = Math.max(-1, Math.min(1, dot(a, b)));
  let axis = cross(a, b);
  if (norm(axis) < 1e-12) {
    if (c > 0) return { axis: [1, 0, 0], angle: 0 };
    // opposite: any axis perpendicular to a
    axis = cross(a, Math.abs(a[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]);
  }
  return { axis: unit(axis), angle: Math.acos(c) };
}

// rotates the atoms idx of x (in place) about the point o
export function rotateAtoms(x, idx, o, u, a) {
  for (const i of idx) {
    const v = rotate(sub(atom(x, i), o), u, a);
    for (let k = 0; k < 3; k++) x[3 * i + k] = o[k] + v[k];
  }
}

// eigenvalues (ascending) and eigenvectors of a symmetric n x n matrix, by Jacobi rotations
export function eigenSym(m) {
  const n = m.length, a = m.map((r) => r.slice()), v = Array.from({ length: n }, (_, i) => Array.from({ length: n }, (_, j) => +(i === j)));
  for (let sweep = 0; sweep < 100; sweep++) {
    let off = 0;
    for (let p = 0; p < n; p++) for (let q = p + 1; q < n; q++) off += a[p][q] ** 2;
    if (off < 1e-30) break;
    for (let p = 0; p < n; p++) for (let q = p + 1; q < n; q++) {
      if (Math.abs(a[p][q]) < 1e-300) continue;
      const th = (a[q][q] - a[p][p]) / (2 * a[p][q]);
      const t = Math.sign(th || 1) / (Math.abs(th) + Math.sqrt(th * th + 1)), c = 1 / Math.sqrt(t * t + 1), s = t * c;
      for (let k = 0; k < n; k++) { const akp = a[k][p], akq = a[k][q]; a[k][p] = c * akp - s * akq; a[k][q] = s * akp + c * akq; }
      for (let k = 0; k < n; k++) { const apk = a[p][k], aqk = a[q][k]; a[p][k] = c * apk - s * aqk; a[q][k] = s * apk + c * aqk; }
      for (let k = 0; k < n; k++) { const vkp = v[k][p], vkq = v[k][q]; v[k][p] = c * vkp - s * vkq; v[k][q] = s * vkp + c * vkq; }
    }
  }
  return a.map((_, k) => ({ value: a[k][k], vector: v.map((row) => row[k]) })).sort((p, q) => p.value - q.value);
}
export const eigenSym3 = eigenSym;

// The rotation matrix R that best turns the points a onto the points b (both lists of
// [x, y, z] about their own centres, weights w): Horn's quaternion method, which also copes
// with planar and linear sets.
export function bestRotation(a, b, w) {
  const S = [[0, 0, 0], [0, 0, 0], [0, 0, 0]];
  a.forEach((p, i) => { for (let r = 0; r < 3; r++) for (let c = 0; c < 3; c++) S[r][c] += w[i] * p[r] * b[i][c]; });
  const [[xx, xy, xz], [yx, yy, yz], [zx, zy, zz]] = S;
  const N = [
    [xx + yy + zz, yz - zy, zx - xz, xy - yx],
    [yz - zy, xx - yy - zz, xy + yx, zx + xz],
    [zx - xz, xy + yx, -xx + yy - zz, yz + zy],
    [xy - yx, zx + xz, yz + zy, -xx - yy + zz],
  ];
  const [q0, q1, q2, q3] = eigenSym(N)[3].vector;
  return [
    [q0 * q0 + q1 * q1 - q2 * q2 - q3 * q3, 2 * (q1 * q2 - q0 * q3), 2 * (q1 * q3 + q0 * q2)],
    [2 * (q1 * q2 + q0 * q3), q0 * q0 - q1 * q1 + q2 * q2 - q3 * q3, 2 * (q2 * q3 - q0 * q1)],
    [2 * (q1 * q3 - q0 * q2), 2 * (q2 * q3 + q0 * q1), q0 * q0 - q1 * q1 - q2 * q2 + q3 * q3],
  ];
}
export const applyMatrix = (R, v) => [0, 1, 2].map((r) => R[r][0] * v[0] + R[r][1] * v[1] + R[r][2] * v[2]);
