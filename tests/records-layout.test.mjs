// How the charts of the records are arranged (app/src/records-layout.js): a chart is shown
// and hidden, and put at a side of another one; an arrangement read back from the storage
// is taken only as far as it makes sense.
//   node tests/records-layout.test.mjs
const { isShown, withShown, withHidden, moved, arrangementOf } = await import('../app/src/records-layout.js');

let failed = 0;
function check(holds, what, why = '') {
  console.log(`${holds ? '  ok ' : 'FAIL '} ${what}`);
  if (!holds) {
    failed += 1;
    if (why) console.log(`      ${why}`);
  }
}

const written = (arrangement) => JSON.stringify(arrangement);
function checkIs(arrangement, expected, what) {
  check(written(arrangement) === written(expected), what, `${written(arrangement)}, expected ${written(expected)}`);
}

// ---- shown and hidden
{
  checkIs(withShown([], 'energy'), [['energy']], 'the first chart shown is a row of its own');
  checkIs(withShown([['energy']], 'spectrum'), [['energy', 'spectrum']], 'the next one comes to stand at its right');
  checkIs(withShown([['energy'], ['a', 'b']], 'spectrum'), [['energy'], ['a', 'b', 'spectrum']], 'of several rows, at the right end of the last');
  const already = [['energy', 'spectrum']];
  check(withShown(already, 'energy') === already, 'a chart that is shown is not shown twice');
  checkIs(withHidden([['energy', 'spectrum']], 'energy'), [['spectrum']], 'a hidden chart leaves its row to the others');
  checkIs(withHidden([['energy'], ['spectrum']], 'energy'), [['spectrum']], 'and the row it was alone in goes with it');
  checkIs(withHidden([['energy']], 'energy'), [], 'the last chart hidden leaves nothing');
  check(isShown([['energy'], ['spectrum']], 'spectrum') && !isShown([['energy']], 'spectrum'), 'whether a chart is shown can be asked');
}

// ---- moved
{
  const sideBySide = [['energy', 'spectrum']];
  checkIs(moved(sideBySide, 'spectrum', 'energy', 'below'), [['energy'], ['spectrum']], 'a chart put below another gets a row of its own under it');
  checkIs(moved(sideBySide, 'spectrum', 'energy', 'above'), [['spectrum'], ['energy']], 'put above, a row over it');
  checkIs(moved(sideBySide, 'spectrum', 'energy', 'left'), [['spectrum', 'energy']], 'put at its left, the place before it in its row');
  checkIs(moved([['energy'], ['spectrum']], 'spectrum', 'energy', 'right'), [['energy', 'spectrum']], 'put at its right from another row, the place after it, and the row it left is gone');
  const three = [['a', 'b'], ['c']];
  checkIs(moved(three, 'c', 'a', 'right'), [['a', 'c', 'b']], 'between two charts of a row');
  checkIs(moved(three, 'a', 'c', 'below'), [['b'], ['c'], ['a']], 'below the last row');
  checkIs(moved(three, 'b', 'a', 'above'), [['b'], ['a'], ['c']], 'out of its row into one above it');
  checkIs(moved(three, 'a', 'b', 'right'), [['b', 'a'], ['c']], 'past its neighbour');
  check(written(three) === written([['a', 'b'], ['c']]), 'the arrangement asked about is left as it was');
  check(moved(three, 'a', 'a', 'left') === three && moved(three, 'a', 'x', 'left') === three && moved(three, 'x', 'a', 'left') === three && moved(three, 'a', 'c', 'beside') === three,
    'what cannot be done changes nothing: a chart by itself, by one that is not shown, one that is not shown, a side there is not');
}

// ---- read back from the storage
{
  const names = ['energy', 'spectrum'];
  checkIs(arrangementOf([['energy'], ['spectrum']], names), [['energy'], ['spectrum']], 'an arrangement written down is read back as it was');
  checkIs(arrangementOf([['energy', 'other', 'energy'], ['other'], ['spectrum', 7]], names), [['energy'], ['spectrum']],
    'charts there are not, a chart twice and rows left empty are dropped');
  checkIs(arrangementOf([], names), [], 'no chart shown is an arrangement too');
  check(arrangementOf(null, names) === null && arrangementOf('energy', names) === null && arrangementOf(['energy'], names) === null, 'what is not rows of charts is no arrangement');
}

console.log(failed ? `\n${failed} checks FAILED` : '\nall checks passed');
process.exit(failed ? 1 : 0);
