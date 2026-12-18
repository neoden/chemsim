//! A molecule the page asks about: what an axtb calculator is made of.

/// A molecule and where its atoms are.
#[derive(Clone, Debug, PartialEq)]
pub struct Molecule {
    /// One for each atom.
    pub atomic_numbers: Vec<usize>,
    /// Where the atoms are, in bohr.
    pub positions: Vec<[f64; 3]>,
    pub charge: i64,
    /// The number of unpaired electrons. `None`: the lowest the electron count allows.
    pub unpaired: Option<usize>,
}
