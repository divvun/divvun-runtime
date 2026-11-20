// The Web Worker that runs the end-to-end scenario: it becomes the module's
// host, as a user's worker would. It is sent the URLs of the test build's
// dist directory and of the fixtures, and posts back the scenario's results.

self.onmessage = async ({ data: { dist, fixtures } }) => {
  try {
    const api = await import(new URL("testing.js", dist).href);
    const { runScenario } = await import("./scenario.mjs");
    self.postMessage({ results: await runScenario(api, new URL(fixtures)) });
  } catch (error) {
    self.postMessage({ error: String(error?.stack ?? error) });
  }
};
