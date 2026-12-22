// The page's tools, shown to browser agents that take tools from a page (WebMCP).
//
// An agent that finds window.chemsim sees only the names of its functions. An agent whose
// browser supports WebMCP is shown tools as over MCP: each with a name, a description and
// the JSON Schema of its arguments, before it has called anything. This file registers the
// same functions that window.chemsim has as such tools. A tool called this way goes through
// the page as a call of window.chemsim does: the person watches, and may be asked first.
//
// The tools of the engine are listed by the engine itself, exactly as its MCP server lists
// them. The functions only the page has are listed here.
//
// WebMCP is a draft and its names are still changing. Late in 2026 a browser has one of:
//   window.toolManager.registerTool({ name, execute, naturalLanguageProperties: { description,
//     inputSchema, outputSchema } }, { signal })                     the draft of 2026-12
//   document.modelContext.registerTool({ name, description, inputSchema, execute }, { signal })
//                                                                    Chrome's documentation
//   navigator.modelContext.registerTool(...)                         earlier builds
// Every tool is registered with the fields of all of them: a browser reads the ones it knows.
import { PAGE_DESCRIPTIONS } from './agent-help.js';

const NO_ARGUMENTS = { type: 'object', properties: {}, additionalProperties: false };
const WAIT = { type: 'number', description: 'how many seconds to wait for the answer, 25 unless said' };

// The functions only the page has, as tools: the schema of what each takes, and how the one
// object a tool is called with becomes the arguments of the function.
const PAGE_TOOLS = [
  { name: 'page', inputSchema: NO_ARGUMENTS, call: (api) => api.page() },
  { name: 'pause', inputSchema: NO_ARGUMENTS, call: (api) => api.pause() },
  {
    name: 'wait',
    inputSchema: { type: 'object', properties: { wait_s: WAIT }, additionalProperties: false },
    call: (api, input) => api.wait(input),
  },
  { name: 'molecules', inputSchema: NO_ARGUMENTS, call: (api) => api.molecules() },
  {
    name: 'build',
    inputSchema: {
      type: 'object',
      properties: {
        what: {
          description: 'a key of the page\'s library ("h2o"), { "smiles": "CCO" } or { "pubchem": a name or a CID }; '
            + 'with "relax": false the geometry is not relaxed',
        },
        wait_s: WAIT,
      },
      required: ['what'],
      additionalProperties: false,
    },
    call: (api, input) => api.build(input.what, { wait_s: input.wait_s }),
  },
  {
    name: 'relax',
    inputSchema: {
      type: 'object',
      properties: {
        molecule: {
          type: 'object',
          description: 'as the action `add` takes it: { "charge", "elements", "positions": { "unit", "amount": [[x, y, z], ...] } }',
        },
        unpaired: { type: 'integer', description: 'its unpaired electrons; not written: the fewest its electron count allows' },
        wait_s: WAIT,
      },
      required: ['molecule'],
      additionalProperties: false,
    },
    call: (api, input) => api.relax(input.molecule, { unpaired: input.unpaired, wait_s: input.wait_s }),
  },
  {
    name: 'batch',
    inputSchema: {
      type: 'object',
      properties: {
        requests: {
          type: 'array',
          description: 'the requests, in order: each { "method": the name of a tool, "arguments": what that tool takes }',
          items: { type: 'object' },
        },
        name: { type: 'string', description: 'what the person is shown the batch as' },
        keep_going: { type: 'boolean', description: 'true: go on after a request that was refused' },
        wait_s: WAIT,
      },
      required: ['requests'],
      additionalProperties: false,
    },
    call: (api, input) => {
      const { requests, ...options } = input;
      return api.batch(requests, options);
    },
  },
  {
    name: 'look',
    inputSchema: {
      type: 'object',
      properties: {
        at: { description: 'a point to look at, as the engine writes a point; it is followed while the run goes' },
        along: { description: 'look along this axis, as the engine writes an axis' },
        side: { description: 'look from the side of this axis' },
        from: { description: 'look from this point' },
        fit: { description: 'a selector: atoms that must be in the frame' },
        distance: { type: 'object', description: 'how far to look from, a length: { "unit": "A", "amount": 12 }' },
        yaw: { type: 'object', description: 'an angle: { "unit": "deg", "amount": 30 }' },
        pitch: { type: 'object', description: 'an angle' },
        follow: { type: 'boolean', description: 'false: do not follow `at` while the run goes' },
      },
      additionalProperties: false,
    },
    call: (api, input) => api.look(input),
  },
  {
    name: 'select',
    inputSchema: {
      type: 'object',
      properties: {
        what: { description: 'null for nothing, an atom ("N1"), two atoms (["N1", "B1"]), or the molecule an atom is in ({ "fragment_of": "N1" })' },
      },
      required: ['what'],
      additionalProperties: false,
    },
    call: (api, input) => api.select(input.what),
  },
  {
    name: 'note',
    inputSchema: {
      type: 'object',
      properties: {
        text: { type: 'string', description: 'the words of the note' },
        at: { type: 'object', description: 'the time of the moment it is pinned to: { "unit": "fs", "amount": 199.5 }; not written: now' },
      },
      required: ['text'],
      additionalProperties: false,
    },
    call(api, input) {
      const { text, ...options } = input;
      return api.note(text, options);
    },
  },
  {
    name: 'save',
    inputSchema: {
      type: 'object',
      properties: {
        name: { type: 'string', description: 'what the experiment is called in the list of saved' },
      },
      required: ['name'],
      additionalProperties: false,
    },
    call: (api, input) => api.save(input.name),
  },
  { name: 'view', inputSchema: NO_ARGUMENTS, call: (api) => api.view() },
  { name: 'release', inputSchema: NO_ARGUMENTS, call: (api) => api.release() },
];

// What the engine's own descriptions cannot say: what is different in the page.
const IN_THE_PAGE = {
  help: ' In this page there are topics of the page too; read "page" first: a person watches the same world.',
  describe: ' In this page it also describes the tools only the page has.',
  run: ' In this page time passes at a pace the person can watch, and the tool answers when the run has come to stand.',
  start: ' In this page a world is loaded already; a scenario is given written out, not as a path.',
};

// Whatever the browser has to register tools with, or null if it has nothing.
function registrarOfTheBrowser() {
  const candidates = [
    ['window.toolManager', globalThis.toolManager],
    ['document.modelContext', globalThis.document?.modelContext],
    ['navigator.modelContext', globalThis.navigator?.modelContext],
  ];
  for (const [name, candidate] of candidates) {
    if (typeof candidate?.registerTool === 'function') return { name, registrar: candidate };
  }
  return null;
}

// One tool as a browser registers it, with the fields of every draft there is.
function registration(name, description, inputSchema, readOnly, call) {
  const outputSchema = { type: 'object', description: 'JSON; a refusal is { "error", "consequence" }' };
  return {
    name,
    description,
    inputSchema,
    annotations: { readOnlyHint: readOnly },
    naturalLanguageProperties: { description, inputSchema, outputSchema },
    // A tool answers text: the JSON the function of window.chemsim resolves with.
    execute: async (input) => JSON.stringify(await call(input ?? {})),
  };
}

// Everything window.chemsim has, as tools. engineTools: the list the engine gives.
function toolsOfThePage(api, engineTools) {
  const tools = [];
  for (const tool of engineTools) {
    const description = tool.description + (IN_THE_PAGE[tool.name] ?? '');
    const readOnly = !!tool.annotations?.readOnlyHint;
    tools.push(registration(tool.name, description, tool.inputSchema, readOnly, (input) => api[tool.name](input)));
  }
  const READ_ONLY = ['page', 'wait', 'molecules', 'build', 'relax', 'view'];
  for (const tool of PAGE_TOOLS) {
    const description = PAGE_DESCRIPTIONS[tool.name].about;
    const readOnly = READ_ONLY.includes(tool.name);
    tools.push(registration(tool.name, description, tool.inputSchema, readOnly, (input) => tool.call(api, input)));
  }
  return tools;
}

// Registers the tools with the browser, if it takes tools from a page. Answers what was
// done: { registeredWith, tools, failed }. registeredWith is null in a browser without
// WebMCP, which is most of them today: nothing is lost there, window.chemsim is as it was.
export async function registerTools(api, listEngineTools, found = registrarOfTheBrowser()) {
  if (!found) return { registeredWith: null, tools: [], failed: [] };
  const tools = toolsOfThePage(api, await listEngineTools());
  const whileThePageLives = new AbortController();
  const registered = [];
  const failed = [];
  for (const tool of tools) {
    try {
      await found.registrar.registerTool(tool, { signal: whileThePageLives.signal });
      registered.push(tool.name);
    } catch (error) {
      failed.push({ name: tool.name, error: String(error?.message ?? error) });
    }
  }
  if (failed.length) console.warn('[chemsim] tools the browser did not take:', failed);
  return { registeredWith: found.name, tools: registered, failed };
}
