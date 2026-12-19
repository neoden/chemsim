// Where the site is published: read by `cf deploy ./dist` (see .github/workflows/deploy.yml).
// The site is static files only, so the Worker has no code of its own.
// A plain object and not defineConfig() from 'cf/config', so that the repository needs no npm packages.
export default {
  worker: {
    name: 'chemsim',
    compatibilityDate: '2026-12-19',
    domains: ['chemsim.neoden.dev'],
    workersDev: false,
  },
};
