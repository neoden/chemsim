// The film: every moment of the run, kept by the page to look back at. It is the page's
// memory, not the engine's: the engine keeps no past states. A moment holds what the
// engine's `frame` answers, so that the picture of it can be computed again from the
// moment alone, and what was measured of the world there.
//
// A moment, as the film gives it:
//   { step, time (fs), epot, ekin, etot (hartree), temperature (K),
//     positions (bohr, flat, of every atom the world has had),
//     head: { ids, numbers, present, charge, unpaired, calculator },
//     fragmentOf (for each atom that is present, the number of its fragment),
//     bonds (the bonded pairs, each as two places among the atoms that are present) }
// head, fragmentOf and bonds change rarely: the moments between two changes share one object.
//
// The film does not look into any of this beyond `step` and `time`. It is written by the
// run's worker (workers/worker.js, "the film") in the form it arrives in here, so that
// something else, the engine itself, could write it one day.
//
// The film keeps the last stretch of the run and no more: a run can go on for as long as
// one likes, and the page's memory is not without end. What is older than that leaves the
// film from its start, with the events that happened in it.

// How much of the run the film keeps, fs: the last ten picoseconds.
export const FILM_KEEPS = 10000;

// keeps: how much of the run is kept, fs.
// The time of an event as the engine reports it, fs.
function timeOfEvent(event) {
  const time = event.at.time;
  return time.unit === 'ps' ? time.amount * 1000 : time.amount;
}

export function createFilm({ keeps = FILM_KEEPS } = {}) {
  let moments = [];
  let events = [];
  // What the moments that arrive without them go on with.
  let head = null;
  let fragmentOf = null;
  let bonds = null;

  function clear() {
    moments = [];
    events = [];
    head = null;
    fragmentOf = null;
    bonds = null;
  }

  // Takes moments in the order they happened. One that has the step of the last moment
  // takes its place: the world was changed while time stood. Answers how many moments
  // have left the film at its start: the numbers of those that stay are lower by that.
  function add(arrived) {
    for (const moment of arrived) {
      if (moment.head) head = moment.head;
      if (moment.fragmentOf) fragmentOf = moment.fragmentOf;
      if (moment.bonds) bonds = moment.bonds;
      while (moments.length && moments[moments.length - 1].step >= moment.step) {
        moments.pop();
      }
      moments.push({ ...moment, head, fragmentOf, bonds });
    }
    return dropTheOldest();
  }

  // Lets go of what is older than the film keeps. Answers how many moments went.
  function dropTheOldest() {
    if (!moments.length) return 0;
    const keptFrom = moments[moments.length - 1].time - keeps;
    let gone = 0;
    while (gone < moments.length - 1 && moments[gone].time < keptFrom) {
      gone += 1;
    }
    if (gone === 0) return 0;
    moments.splice(0, gone);
    // The events of the stretch that went, with it. They are in the order of time.
    const start = moments[0].time;
    let eventsGone = 0;
    while (eventsGone < events.length && timeOfEvent(events[eventsGone]) < start) {
      eventsGone += 1;
    }
    if (eventsGone) events.splice(0, eventsGone);
    return gone;
  }

  // Takes events of the run as the engine reports them: { at: { step, time }, type, ... }.
  function addEvents(arrived) {
    events.push(...arrived);
  }

  // The number of the moment nearest to this time, fs; -1 while the film is empty.
  function nearest(time) {
    if (!moments.length) return -1;
    let low = 0;
    let high = moments.length - 1;
    while (high - low > 1) {
      const middle = (low + high) >> 1;
      if (moments[middle].time <= time) {
        low = middle;
      } else {
        high = middle;
      }
    }
    const lowIsNearer = time - moments[low].time <= moments[high].time - time;
    return lowIsNearer ? low : high;
  }

  return {
    clear,
    add,
    addEvents,
    nearest,
    // How many moments there are.
    count: () => moments.length,
    // The moment with this number, the first being 0.
    moment: (number) => moments[number],
    last: () => moments[moments.length - 1] ?? null,
    events: () => events,
  };
}
