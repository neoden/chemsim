// The rules of the diagram of levels (app/src/levels-layout.js): where a line stands.
//   node tests/levels-layout.test.mjs
import { createLevelsLayout, atTheGap, PIXELS_PER_VOLT } from '../app/src/levels-layout.js';

let failed = 0;
function check(holds, what, why = '') {
  console.log(`${holds ? '  ok ' : 'FAIL '} ${what}`);
  if (!holds) {
    failed += 1;
    if (why) console.log(`      ${why}`);
  }
}

const filled = (energies, electronsOfEach) => energies.map((energy, place) => ({ energy, electrons: electronsOfEach[place] }));
const HEIGHT = 362;
const BAND = 200;
const lay = (layout, levels, more = {}) => layout.layOut(levels, { height: HEIGHT, bandWidth: BAND, ...more });

// ---- the levels at the gap
{
  const water = filled([-18.5, -15.4, -13.7, -12.1, 2.4, 6.9], [2, 2, 2, 2, 0, 0]);
  const gap = atTheGap(water);
  check(gap.homo === 3 && gap.lumo === 4 && gap.halfFull.length === 0, 'a closed shell has its gap between the highest full level and the lowest empty one');

  const radical = filled([-15, -12, -9, 1, 4], [2, 2, 1, 0, 0]);
  const ofRadical = atTheGap(radical);
  check(ofRadical.homo === 2 && ofRadical.lumo === 2 && ofRadical.halfFull.join() === '2', 'a level with one electron is the highest with electrons and the lowest with room at once');

  const bare = filled([-5, 1], [0, 0]);
  check(atTheGap(bare).homo === -1 && atTheGap(bare).lumo === 0, 'with no electrons there is no highest level with them');
}

// ---- a spectrum that fits is shown whole; one that does not, around its gap
{
  const water = filled([-18.5, -15.4, -13.7, -12.1, 2.4, 6.9], [2, 2, 2, 2, 0, 0]);
  const laid = lay(createLevelsLayout(), water);
  check(laid.lines.length === 6 && !laid.beyond.above && !laid.beyond.below, 'six levels over 25 eV fit: all are drawn, none is beyond an edge');
  const heights = laid.lines.map((line) => line.centre);
  check(heights.every((height) => height >= 11.9 && height <= HEIGHT - 11.9), 'and they keep off the edges', heights.join(' '));
  const apart = heights[3] - heights[4];
  check(Math.abs(apart - 14.5 * PIXELS_PER_VOLT) < 1e-9, 'a level stands at the height of its energy: 14.5 eV are 153.7 px on the scale of every world', `${apart}`);
  check(laid.gap && Math.abs(laid.gap.homo - heights[3]) < 1e-9 && Math.abs(laid.gap.lumo - heights[4]) < 1e-9, 'the gap is told as the heights of the two levels at it');
  check(laid.lines.every((line) => line.left === 0 && line.width === 56), 'levels far enough apart stand in one column, with lines of the widest kind');
  check(laid.lines[0].bright === 1 && laid.lines[5].bright === 0, 'the bright part of a line is how full the level is');

  // Sixty levels over 100 eV: the window is around the gap, the rest is counted at the edges.
  const energies = Array.from({ length: 60 }, (_, place) => -60 + place * 1.7);
  const wide = filled(energies, energies.map((_, place) => (place < 30 ? 2 : 0)));
  const ofWide = lay(createLevelsLayout(), wide);
  const middle = (energies[29] + energies[30]) / 2;
  const middleHeight = (ofWide.top - middle) * ofWide.scale;
  check(Math.abs(middleHeight - HEIGHT / 2) < 1e-9, 'a spectrum that does not fit has the middle of its gap in the middle of the window');
  const drawn = ofWide.lines.length;
  check(ofWide.beyond.above.count + ofWide.beyond.below.count + drawn === 60, 'every level is either drawn or counted beyond an edge');
  check(ofWide.beyond.above.energy === energies[59] && ofWide.beyond.below.energy === energies[0], 'of the levels beyond an edge the farthest is told');
  check(ofWide.beyond.below.places.join() === `0,${ofWide.beyond.below.count - 1}`, 'and which they are');
}

// ---- levels too close to stand one above another stand side by side
{
  const close = filled([-13.7, -13.69, -13.5, -11.7, -11.68, -10.5], [2, 2, 2, 2, 2, 2]);
  const laid = lay(createLevelsLayout(), close);
  const columns = laid.lines.map((line) => Math.round(line.left / (line.width + 3)));
  check(columns.join() === '0,1,2,0,1,0', 'each takes the first column where it does not touch the level below it', columns.join());

  // Three hundred levels in 30 eV: many columns, narrow lines, less space between them.
  const energies = Array.from({ length: 300 }, (_, place) => -25 + place * 0.1);
  const dense = lay(createLevelsLayout(), filled(energies, energies.map(() => 2)));
  const widths = new Set(dense.lines.map((line) => line.width));
  const rightmost = Math.max(...dense.lines.map((line) => line.left + line.width));
  check(widths.size === 1 && [...widths][0] >= 2 && [...widths][0] < 56, 'a dense spectrum has narrower lines, all of one width', [...widths].join());
  check(rightmost <= BAND, 'and stays inside its band', `${rightmost}`);
}

// ---- while the nuclei move the diagram keeps still where it can
{
  const layout = createLevelsLayout();
  const before = filled([-13.7, -13.69, -11.7, -10.5, -7.2, 1.4], [2, 2, 2, 2, 0, 0]);
  const first = lay(layout, before);
  // The two close levels move apart: the second keeps the column it had.
  const after = filled([-13.9, -13.2, -11.7, -10.5, -7.2, 1.4], [2, 2, 2, 2, 0, 0]);
  const second = lay(layout, after);
  check(first.lines[1].left > 0 && second.lines[1].left === first.lines[1].left, 'a level keeps its column when it no longer has to stand aside');
  check(lay(createLevelsLayout(), after).lines[1].left === 0, 'laid out afresh it would stand in the first column');

  // A level comes close to another: the lines get narrower, and stay so afterwards.
  const crowded = filled([-13.9, -13.2, -11.7, -11.69, -11.68, -11.67, -7.2, 1.4], [2, 2, 2, 2, 2, 2, 0, 0]);
  const fresh = createLevelsLayout();
  const roomy = filled([-13.9, -13.2, -12.5, -11.9, -11.2, -10.5, -7.2, 1.4], [2, 2, 2, 2, 2, 2, 0, 0]);
  const wide = lay(fresh, roomy).lines[0].width;
  const narrow = lay(fresh, crowded).lines[0].width;
  const afterwards = lay(fresh, roomy).lines[0].width;
  check(wide === 56 && narrow < wide && afterwards === narrow, 'the lines only get narrower over a run, never wider again', `${wide} ${narrow} ${afterwards}`);

  // The window: a spectrum that does not fit, whose gap drifts.
  const energies = Array.from({ length: 60 }, (_, place) => -60 + place * 1.7);
  const drifted = (by) => filled(energies.map((energy) => energy + by), energies.map((_, place) => (place < 30 ? 2 : 0)));
  const held = createLevelsLayout();
  const top = lay(held, drifted(0)).top;
  check(lay(held, drifted(0.5)).top === top && lay(held, drifted(2)).top === top && lay(held, drifted(-2)).top === top,
    'a window around the gap stays where it is while the gap trembles (2 eV either way)');
  const moved = lay(held, drifted(3)).top;
  check(Math.abs(moved - (top + 3)) < 1e-9, 'and goes where the rules have it once the gap has gone farther (3 eV)', `${moved - top}`);

  // A spectrum that fits: the window stays while it holds every level.
  const small = (by, stretch = 1) => filled([-18.5, -15.4, -13.7, -12.1, 2.4, 6.9].map((energy) => energy * stretch + by), [2, 2, 2, 2, 0, 0]);
  const ofSmall = createLevelsLayout();
  const topOfSmall = lay(ofSmall, small(0)).top;
  check(lay(ofSmall, small(0.6)).top === topOfSmall && lay(ofSmall, small(-0.6)).top === topOfSmall,
    'a window that holds the whole spectrum stays while every level is inside it');
  const outgrown = lay(ofSmall, small(8));
  check(outgrown.top !== topOfSmall && outgrown.lines.length === 6, 'and moves when a level would leave it');
  // The levels swing back and forth: the window is placed for everywhere they have been.
  const swinging = createLevelsLayout();
  lay(swinging, small(0));
  const afterUp = lay(swinging, small(3)).top;
  const afterDown = lay(swinging, small(-3)).top;
  const tops = [3, -3, 2, -2, 3, -3].map((by) => lay(swinging, small(by)).top);
  check(tops.every((top) => top === afterDown), 'levels that swing move the window while it learns how far they go, and then no more',
    `${afterUp} ${afterDown} ${tops.join(' ')}`);

  // Another world: nothing is kept.
  held.forget();
  const anew = lay(held, drifted(0.5)).top;
  check(Math.abs(anew - (top + 0.5)) < 1e-9, 'after forget() the window is found anew', `${anew - top}`);
}

// ---- the window of the person's own, and the zoom
{
  const water = filled([-18.5, -15.4, -13.7, -12.1, 2.4, 6.9], [2, 2, 2, 2, 0, 0]);
  const layout = createLevelsLayout();
  const own = lay(layout, water, { top: -10 });
  check(own.top === -10 && own.beyond.above?.count === 2 && own.lines.length === 4, 'a window moved by hand is drawn as it was put: two levels are above it');
  const zoomed = lay(layout, water, { zoom: 4 });
  check(zoomed.scale === 4 * PIXELS_PER_VOLT && zoomed.beyond.below !== null, 'zoomed four times, a volt is four times as high, and less of the spectrum fits');
  const steps = zoomed.marks.map((mark) => mark.energy);
  check(steps.length >= 2 && Math.abs(steps[1] - steps[0] - 1) < 1e-9, 'the round marks of the axis come closer when zoomed: every 1 eV', steps.join(' '));
  const usual = lay(createLevelsLayout(), water).marks.map((mark) => mark.energy);
  check(usual[1] - usual[0] === 5, 'and stand every 5 eV on the usual scale', usual.join(' '));
}

console.log(failed ? `\n${failed} checks FAILED` : '\nall checks passed');
process.exit(failed ? 1 : 0);
