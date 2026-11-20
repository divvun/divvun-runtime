// Runs the end-to-end scenario in headless Chrome, with no driver package. A
// small HTTP server serves the test build (target/js-test), the scenario and
// a page, all cross-origin isolated, which the module's shared memory needs.
// The page starts js/test/runner.mjs as a Web Worker, which runs the scenario
// and hands its results to the page, which posts them back to the server.
//
//   node js/test/browser.mjs
//
// It finds Chrome or Chromium on PATH, at the macOS application path, or
// where CHROME names it.

import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, extname, join, normalize, sep } from "node:path";
import { fileURLToPath } from "node:url";

const TIMEOUT_MS = 180_000;
const js = dirname(dirname(fileURLToPath(import.meta.url)));
const testBuild = join(dirname(js), "target", "js-test");

/** What each URL prefix serves. */
const ROOTS = {
  "/dist/": join(testBuild, "dist"),
  "/fixtures/": join(testBuild, "fixtures"),
  "/test/": join(js, "test"),
};

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".json": "application/json",
  ".wasm": "application/wasm",
};

const PAGE = `<!doctype html>
<title>@divvun/runtime</title>
<script type="module">
const worker = new Worker("/test/runner.mjs", { type: "module" });
const report = (body) => fetch("/report", { method: "POST", body: JSON.stringify(body) });
worker.onmessage = (event) => report(event.data);
worker.onerror = (event) => report({ error: "the worker failed: " + event.message });
worker.postMessage({ dist: new URL("/dist/", location.href).href, fixtures: new URL("/fixtures/", location.href).href });
</script>`;

const ISOLATED = {
  "cross-origin-opener-policy": "same-origin",
  "cross-origin-embedder-policy": "require-corp",
};

function chrome() {
  const candidates = [
    process.env.CHROME,
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    ...(process.env.PATH ?? "")
      .split(":")
      .flatMap((dir) => ["chrome-headless-shell", "google-chrome", "chromium", "chrome"].map((name) => join(dir, name))),
  ];
  const found = candidates.find((path) => path !== undefined && existsSync(path));
  if (found === undefined) throw new Error("no Chrome or Chromium found; set CHROME to one");
  return found;
}

/** The file a request asks for, if it lies under one of ROOTS. */
function file(pathname) {
  for (const [prefix, dir] of Object.entries(ROOTS)) {
    if (!pathname.startsWith(prefix)) continue;
    const path = normalize(join(dir, decodeURIComponent(pathname.slice(prefix.length))));
    if (!path.startsWith(dir + sep)) return null;
    return existsSync(path) && statSync(path).isFile() ? path : null;
  }
  return null;
}

function serve(onReport) {
  return createServer((request, response) => {
    const { pathname } = new URL(request.url, "http://localhost");
    if (request.method === "POST" && pathname === "/report") {
      const chunks = [];
      request.on("data", (chunk) => chunks.push(chunk));
      request.on("end", () => {
        response.writeHead(204, ISOLATED).end();
        onReport(JSON.parse(Buffer.concat(chunks).toString("utf8")));
      });
      return;
    }
    if (pathname === "/") {
      response.writeHead(200, { ...ISOLATED, "content-type": TYPES[".html"] }).end(PAGE);
      return;
    }
    const path = file(pathname);
    if (path === null) {
      response.writeHead(404, ISOLATED).end();
      return;
    }
    const type = TYPES[extname(path)] ?? "application/octet-stream";
    response.writeHead(200, { ...ISOLATED, "content-type": type }).end(readFileSync(path));
  });
}

async function main() {
  if (!existsSync(join(testBuild, "dist", "testing.js"))) {
    throw new Error("there is no test build: run node js/build.mjs --test first");
  }
  let settle;
  const reported = new Promise((resolve) => (settle = resolve));
  const server = serve((report) => settle(report));
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const url = `http://127.0.0.1:${server.address().port}/`;

  const profile = mkdtempSync(join(tmpdir(), "divvun-runtime-chrome-"));
  const browser = spawn(
    chrome(),
    ["--headless=new", "--disable-gpu", "--no-first-run", "--no-default-browser-check", `--user-data-dir=${profile}`, url],
    { stdio: "ignore" },
  );
  const timeout = new Promise((resolve) =>
    setTimeout(() => resolve({ error: `no report within ${TIMEOUT_MS / 1000} s` }), TIMEOUT_MS),
  );
  try {
    const report = await Promise.race([reported, timeout]);
    if (report.error !== undefined) throw new Error(`the scenario did not run: ${report.error}`);
    for (const step of report.results) console.log(`${step.ok ? "ok  " : "FAIL"} ${step.name}`);
    const failed = report.results.filter((step) => !step.ok);
    for (const step of failed) console.error(`\n${step.name}:\n${step.detail}`);
    return failed.length === 0;
  } finally {
    // Chrome writes to its profile until it has exited.
    const exited = new Promise((resolve) => browser.once("exit", resolve));
    browser.kill();
    await exited;
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
}

main().then(
  (passed) => process.exit(passed ? 0 : 1),
  (error) => {
    console.error(error);
    process.exit(1);
  },
);
