// An idealized zigzag alkane C_n H_(2n+2) in the xy plane: { numbers, pos } with pos in bohr,
// flat [x0, y0, z0, x1, ...]. A molecule of any size made of H and C only, with a large gap,
// for timing the engine (an easy case for the SCF: few iterations).
const BOHR = 0.529177210903;

export function alkane(n) {
  const numbers = [], pos = [];
  const add = (z, x, y, w) => { numbers.push(z); pos.push(x / BOHR, y / BOHR, w / BOHR); };
  for (let i = 0; i < n; i++) {
    const x = 1.268 * i, y = i % 2 ? 0.856 : 0, out = i % 2 ? 1 : -1; // hydrogens point away from the chain
    add(6, x, y, 0);
    add(1, x, y + 0.63 * out, 0.89);
    add(1, x, y + 0.63 * out, -0.89);
    if (i === 0) add(1, x - 0.9036, y - 0.6093 * out, 0); // the end hydrogens lie in the plane, away from the CH2 pair
    if (i === n - 1) add(1, x + 0.9036, y - 0.6093 * out, 0);
  }
  return { numbers, pos };
}

// the molecule file md-step reads: one atom per line, Z x y z in bohr
export const toText = ({ numbers, pos }) => numbers.map((z, k) => `${z} ${pos[3 * k]} ${pos[3 * k + 1]} ${pos[3 * k + 2]}`).join('\n') + '\n';
