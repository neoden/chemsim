// Parameters of a scenario: named values with their limits. A set of values fully defines a
// run. Any numeric field of model, setup and program may be { "$param": name }; substitute()
// replaces those references with the values.
export class ScenarioError extends Error {}

// the values to run with: the scenario's own, overridden by `given`; checked against the limits
export function parameterValues(scenario, given = {}) {
  const decl = scenario.parameters ?? {}, out = {};
  for (const k of Object.keys(given)) if (!(k in decl)) throw new ScenarioError(`no parameter "${k}"; the scenario has: ${Object.keys(decl).join(', ') || 'none'}`);
  for (const [k, p] of Object.entries(decl)) {
    const v = k in given ? given[k] : p.value;
    if (typeof v !== 'number' || !Number.isFinite(v)) throw new ScenarioError(`parameter "${k}" is ${JSON.stringify(v)}, not a number`);
    if (p.kind === 'seed') {
      if (!Number.isInteger(v) || v < 0 || v > 0xffffffff) throw new ScenarioError(`parameter "${k}" is a seed: a whole number from 0 to 2^32 - 1, not ${v}`);
    } else if (p.range) {
      const [lo, hi] = p.range;
      if (v < lo || v > hi) throw new ScenarioError(`parameter "${k}" = ${v} is outside its range [${lo}, ${hi}]`);
    }
    out[k] = v;
  }
  return out;
}

// a deep copy of v with every { $param } replaced by its value
export function substitute(v, values) {
  if (Array.isArray(v)) return v.map((x) => substitute(x, values));
  if (v && typeof v === 'object') {
    if ('$param' in v) {
      if (Object.keys(v).length !== 1) throw new ScenarioError(`a parameter reference has nothing but "$param": ${JSON.stringify(v)}`);
      if (!(v.$param in values)) throw new ScenarioError(`no parameter "${v.$param}"`);
      return values[v.$param];
    }
    return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, substitute(x, values)]));
  }
  return v;
}
