// The names of the atoms of a world the page starts: each by its element and a running
// number among the atoms of that element, in the order of the scene (B1, H1, H2, H3, N1,
// H4, ...). They are the ids the engine then knows the atoms by. The page uses the same
// names for a scene that has no world yet, so that an atom is called the same before the
// run and in it. A world an agent loads has the names its scenario gives, and the page
// takes those from the engine.

// elements: the symbol of each atom, in the order of the scene.
export function namesOf(elements) {
  const countOf = {};
  return elements.map((element) => {
    countOf[element] = (countOf[element] ?? 0) + 1;
    return `${element}${countOf[element]}`;
  });
}
