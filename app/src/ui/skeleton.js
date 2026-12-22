// The skeleton the molecule editor draws over the picture: bonds as lines, atoms as discs.
// It is what the editor's pointer works on.
import { colourOf } from './elements.js';

// The radius of the disc of an atom at the distance the view looks from, px.
const DISC_OF_HYDROGEN = 4.5;
const DISC_OF_OTHERS = 7.5;

// How far apart the lines of a double and of a triple bond are drawn, px from the middle.
const LINES_OF_BOND = { 1: [0], 2: [-2.5, 2.5], 3: [-4.5, 0, 4.5] };

// The radius an atom is drawn with, px: nearer atoms are larger. depth: how far the atom is
// from the viewer; viewDistance: how far the point the view looks at is.
export function discOf(element, depth, viewDistance) {
  const atViewDistance = element === 'H' ? DISC_OF_HYDROGEN : DISC_OF_OTHERS;
  return (atViewDistance * viewDistance) / depth;
}

// Draws the skeleton into an svg that lies over the canvas.
//   elements, bonds   of the molecule (editor.js)
//   points            for each atom [x, y, depth] on the canvas, px
//   discs             for each atom the radius of its disc, px
//   offset            [x, y]: where the canvas is in the svg
//   hotAtoms          a Set of atoms drawn as taken hold of; hotBond: the number of such a bond, or -1
//   rubber            a bond that is being drawn: { from: atom, to: [x, y] on the canvas }, or null
export function drawSkeleton(svg, { elements, bonds, points, discs, offset, hotAtoms, hotBond, rubber }) {
  const [offsetX, offsetY] = offset;
  const parts = [];
  const number = (value) => value.toFixed(1);

  bonds.forEach(([first, second, order], bond) => {
    const [x1, y1] = points[first];
    const [x2, y2] = points[second];
    const length = Math.hypot(x2 - x1, y2 - y1) || 1;
    // across the bond, to set the lines of a double and a triple one apart
    const acrossX = -(y2 - y1) / length;
    const acrossY = (x2 - x1) / length;
    const className = hotBond === bond ? 'hot' : '';
    for (const aside of LINES_OF_BOND[order]) {
      const fromX = offsetX + x1 + aside * acrossX;
      const fromY = offsetY + y1 + aside * acrossY;
      const toX = offsetX + x2 + aside * acrossX;
      const toY = offsetY + y2 + aside * acrossY;
      parts.push(`<line class="${className}" x1="${number(fromX)}" y1="${number(fromY)}" x2="${number(toX)}" y2="${number(toY)}"/>`);
    }
  });

  if (rubber) {
    const [x1, y1] = points[rubber.from];
    const [x2, y2] = rubber.to;
    parts.push(`<line class="rubber" x1="${number(offsetX + x1)}" y1="${number(offsetY + y1)}" x2="${number(offsetX + x2)}" y2="${number(offsetY + y2)}"/>`);
  }

  // the far atoms first, so that the near ones are drawn over them
  const farthestFirst = points.map((_, atom) => atom).sort((one, other) => points[other][2] - points[one][2]);
  for (const atom of farthestFirst) {
    const className = hotAtoms.has(atom) ? 'hot' : '';
    const x = offsetX + points[atom][0];
    const y = offsetY + points[atom][1];
    parts.push(`<circle class="${className}" cx="${number(x)}" cy="${number(y)}" r="${number(discs[atom])}" fill="${colourOf(elements[atom])}"/>`);
  }
  svg.innerHTML = parts.join('');
}
