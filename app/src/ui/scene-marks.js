// What is drawn over the picture at the atoms: a ring around each selected atom, and, while
// the skeleton is on, a line for every bond. The rings are there whenever something is
// selected: they are not a layer. Thin rings show the atoms of what the pointer is on in a
// list. While a molecule is carried, a dashed line with a number says how far it is from
// the nearest atom of the others.

const SVG = 'http://www.w3.org/2000/svg';
// The radius of a ring, px.
const RING = 12;

// Keeps a list of elements of the drawing as long as it is needed.
function elementsFor(count, kept, make) {
  while (kept.length < count) {
    kept.push(make());
  }
  kept.forEach((one, index) => {
    one.style.display = index < count ? '' : 'none';
  });
}

// svg: the drawing, laid over the picture.
// draw({ at, rings, bonds, gap }): at(place) gives where the atom at a place of the scene is
// on the drawing, [x, y] in px; rings: [{ place, role }], role being 'first' or 'second'
// (the two atoms of a pair have a colour each) or 'pointed' (an atom of what the pointer is
// on); bonds: [[place, place]] to draw as lines, or null for none; gap: { from, to, text },
// a dashed line between two atoms with a text at its middle, or null or not given for none.
export function createSceneMarks(svg) {
  const lines = [];
  const rings = [];
  const gapLine = document.createElementNS(SVG, 'line');
  gapLine.setAttribute('class', 'gap');
  const gapText = document.createElementNS(SVG, 'text');
  gapText.setAttribute('class', 'gap');
  svg.append(gapLine, gapText);

  function drawGap(at, gap) {
    gapLine.style.display = gap ? '' : 'none';
    gapText.style.display = gap ? '' : 'none';
    if (!gap) return;
    const [x1, y1] = at(gap.from);
    const [x2, y2] = at(gap.to);
    gapLine.setAttribute('x1', x1.toFixed(1));
    gapLine.setAttribute('y1', y1.toFixed(1));
    gapLine.setAttribute('x2', x2.toFixed(1));
    gapLine.setAttribute('y2', y2.toFixed(1));
    gapText.setAttribute('x', ((x1 + x2) / 2).toFixed(1));
    gapText.setAttribute('y', ((y1 + y2) / 2 - 6).toFixed(1));
    if (gapText.textContent !== gap.text) gapText.textContent = gap.text;
  }

  function draw({ at, rings: wantedRings, bonds, gap = null }) {
    drawGap(at, gap);
    const wantedLines = bonds ?? [];
    elementsFor(wantedLines.length, lines, () => {
      const line = document.createElementNS(SVG, 'line');
      svg.prepend(line);
      return line;
    });
    wantedLines.forEach(([first, second], index) => {
      const [x1, y1] = at(first);
      const [x2, y2] = at(second);
      const line = lines[index];
      line.setAttribute('x1', x1.toFixed(1));
      line.setAttribute('y1', y1.toFixed(1));
      line.setAttribute('x2', x2.toFixed(1));
      line.setAttribute('y2', y2.toFixed(1));
    });

    elementsFor(wantedRings.length, rings, () => {
      const ring = document.createElementNS(SVG, 'circle');
      ring.setAttribute('r', String(RING));
      svg.append(ring);
      return ring;
    });
    wantedRings.forEach(({ place, role }, index) => {
      const [x, y] = at(place);
      const ring = rings[index];
      ring.setAttribute('cx', x.toFixed(1));
      ring.setAttribute('cy', y.toFixed(1));
      ring.setAttribute('class', role);
    });
  }

  return { draw };
}
