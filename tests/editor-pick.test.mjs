// What is under the pointer in the molecule editor (app/src/editor-pick.js): an atom by
// its disc, a bond by its middle, an atom again by the ring around it.
//   node tests/editor-pick.test.mjs
import { atomNear, bondNear, targetAt } from '../app/src/editor-pick.js';

let failed = 0;
function check(holds, what, why = '') {
  console.log(`${holds ? '  ok ' : 'FAIL '} ${what}`);
  if (!holds) {
    failed += 1;
    if (why) console.log(`      ${why}`);
  }
}
const said = (target) => `atom ${target.atom}, bond ${target.bond}`;

// ---- two atoms with a bond between them, far apart on the screen: 100 px
{
  const points = [[100, 100, 10], [200, 100, 10]];
  const discs = [7.5, 7.5];
  const bonds = [[0, 1, 1]];
  const at = (x, y) => targetAt(points, discs, bonds, x, y);
  check(at(100, 100).atom === 0 && at(100, 100).bond === -1, 'on an atom: the atom', said(at(100, 100)));
  check(at(150, 100).bond === 0 && at(150, 100).atom === -1, 'at the middle of the bond: the bond', said(at(150, 100)));
  check(at(150, 104).bond === 0, 'a little beside the line of the bond: still the bond', said(at(150, 104)));
  check(at(150, 110).bond === -1 && at(150, 110).atom === -1, 'farther beside it: nothing', said(at(150, 110)));
  check(at(111, 100).atom === 0, 'in the ring around an atom, where the bond has its end: the atom', said(at(111, 100)));
  check(at(100, 88).atom === 0, 'in the ring around an atom, away from the bond: the atom', said(at(100, 88)));
  check(at(100, 80).atom === -1, 'beyond the ring: nothing', said(at(100, 80)));
}

// ---- the same two atoms seen small: 29 px apart, as a double bond is in a low window.
// The rings of the two atoms cover nearly all of the bond; its middle is the bond's all the same.
{
  const points = [[100, 100, 25], [129, 100, 25]];
  const discs = [3.6, 3.6];
  const bonds = [[0, 1, 2]];
  const at = (x) => targetAt(points, discs, bonds, x, 100);
  check(at(114.5).bond === 0, 'the middle of a short bond is the bond', said(at(114.5)));
  check(at(110).bond === 0 && at(119).bond === 0, 'and so is the bond a few pixels to either side of its middle', `${said(at(110))}; ${said(at(119))}`);
  check(at(103).atom === 0 && at(126).atom === 1, 'its ends are the atoms', `${said(at(103))}; ${said(at(126))}`);
  check(at(100).atom === 0 && at(129).atom === 1, 'and the atoms are the atoms');
}

// ---- a double bond looked at nearly from its end, as the editor's check meets it: the
// discs of its two atoms are 4 px apart, and what shows of the bond between them is the bond
{
  const points = [[401.5, 275.0, 14.3], [393.7, 257.1, 11.5]];
  const discs = [6.8, 8.4];
  const bonds = [[0, 1, 2]];
  const middle = targetAt(points, discs, bonds, 397.6, 266.0);
  check(middle.bond === 0 && middle.atom === -1, 'between the discs of two atoms that nearly touch: the bond', said(middle));
  const onDisc = targetAt(points, discs, bonds, 395.5, 261.5);
  check(onDisc.atom === 1, 'on the disc of the nearer atom: that atom', said(onDisc));
}

// ---- one atom in front of another
{
  const points = [[100, 100, 12], [103, 101, 8]];
  const discs = [7, 10];
  check(targetAt(points, discs, [], 101, 100).atom === 1, 'of two atoms about as near to the pointer, the one in front is taken');
  check(atomNear(points, 101, 100, 1) === 0, 'unless it is the one a bond is being drawn from');
}

// ---- the parts
{
  const points = [[0, 0, 10], [40, 0, 10], [40, 40, 10]];
  const bonds = [[0, 1, 1], [1, 2, 1]];
  check(bondNear(points, bonds, 20, 2) === 0 && bondNear(points, bonds, 41, 20) === 1, 'each bond is found near its own middle part');
  check(bondNear(points, bonds, 4, 0) === -1, 'and not at its ends');
  check(atomNear(points, 20, 20) === -1 && atomNear(points, 45, 45) === 2, 'an atom is found within its reach, and not beyond');
}

console.log(failed ? `\n${failed} checks FAILED` : '\nall checks passed');
process.exit(failed ? 1 : 0);
