// Numbers as the panels write them: a true minus sign.
export const fmt = (v, digits) => v.toFixed(digits).replace('-', '−');

// A time of the run, given in femtoseconds: to a tenth of one, and in picoseconds once
// that would take more than four digits before the point.
export function timeText(femtoseconds) {
  if (femtoseconds < 10000) {
    return `${femtoseconds.toFixed(1)} fs`;
  }
  return `${(femtoseconds / 1000).toFixed(2)} ps`;
}
