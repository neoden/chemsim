// The solvents a scene can be in.
//
// A solvent is a setting of the engine's GFN2-xTB calculator (engine/core/src/axtb_calculator.rs):
// a continuous medium around the molecules, with no molecules of its own. `name` is what the
// engine calls it, `label` what the page shows. The engine has the list itself; a check holds
// this one to it (engine/tests/page-module.test.mjs).
export const SOLVENTS = [
  { name: 'acetone', label: 'Acetone' },
  { name: 'acetonitrile', label: 'Acetonitrile' },
  { name: 'aniline', label: 'Aniline' },
  { name: 'benzaldehyde', label: 'Benzaldehyde' },
  { name: 'benzene', label: 'Benzene' },
  { name: 'carbon_disulfide', label: 'Carbon disulfide' },
  { name: 'chloroform', label: 'Chloroform' },
  { name: 'dichloromethane', label: 'Dichloromethane' },
  { name: 'diethyl_ether', label: 'Diethyl ether' },
  { name: 'dioxane', label: 'Dioxane' },
  { name: 'dmf', label: 'DMF' },
  { name: 'dmso', label: 'DMSO' },
  { name: 'ethanol', label: 'Ethanol' },
  { name: 'ethyl_acetate', label: 'Ethyl acetate' },
  { name: 'furan', label: 'Furan' },
  { name: 'hexadecane', label: 'Hexadecane' },
  { name: 'hexane', label: 'Hexane' },
  { name: 'methanol', label: 'Methanol' },
  { name: 'nitromethane', label: 'Nitromethane' },
  { name: 'octanol', label: 'Octanol' },
  { name: 'phenol', label: 'Phenol' },
  { name: 'thf', label: 'THF' },
  { name: 'toluene', label: 'Toluene' },
  { name: 'water', label: 'Water' },
  { name: 'wet_octanol', label: 'Octanol, wet' },
];

// What the page calls the medium of a scene: the label of a solvent, or "Vacuum" for null.
// A name the list does not have is shown as it is.
export function mediumLabel(solvent) {
  if (solvent === null) return 'Vacuum';
  const known = SOLVENTS.find((item) => item.name === solvent);
  return known ? known.label : solvent;
}
