// The end-to-end scenario, which js/test/runner.mjs runs in a Web Worker,
// under Deno for e2e.test.ts and in Chromium for browser.mjs. `api` is the
// test build's entry module (target/js-test/dist/testing.js), and `fixtures`
// the directory the fixture example wrote, with the outputs the native
// runtime gives, which the module must give too. The last step poisons the
// module instance, so nothing can follow it.

class Failure extends Error {}

function assert(condition, message) {
  if (!condition) throw new Failure(message);
}

function assertEqual(actual, expected, what) {
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  assert(a === e, `${what}: expected ${e}, got ${a}`);
}

async function rejectedCode(promise) {
  try {
    await promise;
  } catch (error) {
    return error?.code ?? `not a DivvunRuntimeError: ${error}`;
  }
  throw new Failure("it resolved");
}

function thrownCode(f) {
  try {
    f();
  } catch (error) {
    return error?.code ?? `not a DivvunRuntimeError: ${error}`;
  }
  throw new Failure("it returned");
}

async function collect(outputs) {
  const values = [];
  for await (const value of outputs) values.push(value);
  return values;
}

/** Waits for `condition`, which a thread makes true in its own time. */
async function until(condition, what, timeoutMs = 10_000) {
  const deadline = Date.now() + timeoutMs;
  while (!condition()) {
    if (Date.now() > deadline) throw new Failure(`timed out waiting for ${what}`);
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
}

export async function runScenario(api, fixtures) {
  const results = [];
  async function step(name, body) {
    try {
      await body();
      results.push({ name, ok: true });
    } catch (error) {
      results.push({ name, ok: false, detail: String(error?.stack ?? error) });
    }
  }

  const expected = await (await fetch(new URL("expected.json", fixtures))).json();
  const sentences = expected.cases.find((c) => c.pipeline === "sentences");

  await step("a call before init throws not-initialised", () => {
    assertEqual(thrownCode(() => api.version()), "not-initialised", "version()");
  });

  await step("init starts the module, and a second call returns the same promise", async () => {
    const first = api.init();
    assert(api.init() === first, "the second init() is the first's promise");
    await first;
    assert(typeof api.version() === "string", "version() is a string");
  });

  const events = [];
  await step("events from the host and from other threads reach the logger", async () => {
    api.setLogger((event) => events.push(event));
    api.setLogLevel("info");
    api.testing.log(3, "from the host");
    api.testing.threadLog(3, "from a thread");
    api.testing.threadLog(4, "below the level");
    await until(
      () => events.some((e) => e.message === "from the host") && events.some((e) => e.message === "from a thread"),
      "both events",
    );
    const fromThread = events.find((e) => e.message === "from a thread");
    assertEqual(fromThread.level, "info", "its level");
    assertEqual(fromThread.target, "divvun_runtime_wasm::test_hooks", "its target");
    assert(!events.some((e) => e.message === "below the level"), "a debug event at level info");
    api.setLogLevel("warn");
  });

  let bundle;
  await step("a bundle lists its pipelines", async () => {
    bundle = await api.Bundle.load(new URL(expected.bundle, fixtures));
    assertEqual(bundle.pipelines, ["disambiguate", "sentences"], "pipelines");
    assertEqual(bundle.defaultPipeline, "disambiguate", "defaultPipeline");
  });

  await step("each pipeline gives what the native runtime gives", async () => {
    for (const c of expected.cases) {
      const pipeline = await bundle.create(c.pipeline);
      assertEqual(await collect(pipeline.forward(c.input)), c.outputs, c.pipeline);
      pipeline.free();
    }
  });

  await step("create with no name loads the default pipeline", async () => {
    const pipeline = await bundle.create();
    const c = expected.cases.find((c) => c.pipeline === "disambiguate");
    assertEqual(await collect(pipeline.forward(c.input)), c.outputs, "the default pipeline");
    pipeline.free();
  });

  await step("pipelines run at once, each on threads of its own", async () => {
    const pipelines = await Promise.all(expected.cases.map((c) => bundle.create(c.pipeline)));
    const outputs = await Promise.all(expected.cases.map((c, i) => collect(pipelines[i].forward(c.input))));
    expected.cases.forEach((c, i) => assertEqual(outputs[i], c.outputs, `${c.pipeline}, at once`));
    for (const pipeline of pipelines) pipeline.free();
  });

  await step("inputs to one pipeline that overlap each get their own values", async () => {
    const pipeline = await bundle.create("sentences");
    const [first, second] = await Promise.all([
      collect(pipeline.forward(sentences.input)),
      collect(pipeline.forward(sentences.input)),
    ]);
    assertEqual(first, sentences.outputs, "the first input");
    assertEqual(second, sentences.outputs, "the second input");
    pipeline.free();
  });

  await step("leaving a loop early leaves the pipeline ready for the next input", async () => {
    const pipeline = await bundle.create("sentences");
    for await (const value of pipeline.forward(sentences.input)) {
      assertEqual(value, sentences.outputs[0], "the first value");
      break;
    }
    assertEqual(await collect(pipeline.forward(sentences.input)), sentences.outputs, "the next input");
    pipeline.free();
  });

  const trickle = expected.trickle;
  let trickles;
  await step("a command that waits keeps time with the host's timers", async () => {
    trickles = await api.Bundle.load(new URL(trickle.bundle, fixtures));
    const pipeline = await trickles.create("short");
    const started = Date.now();
    assertEqual(await collect(pipeline.forward(trickle.short.input)), trickle.short.outputs, "short");
    const elapsed = Date.now() - started;
    const least = trickle.short.count * trickle.short.delay_ms * 0.8;
    assert(elapsed >= least, `${trickle.short.count} delays of ${trickle.short.delay_ms} ms took ${elapsed} ms`);
    pipeline.free();
  });

  await step("leaving a loop early cancels the input", async () => {
    const pipeline = await trickles.create("long");
    for await (const value of pipeline.forward("first")) {
      assertEqual(value, "first#0", "the first value");
      break;
    }
    // Uncancelled, the first input would hold the stage for the whole of it.
    const started = Date.now();
    const next = [];
    for await (const value of pipeline.forward("next")) {
      next.push(value);
      if (next.length === 3) break;
    }
    const elapsed = Date.now() - started;
    assertEqual(next, ["next#0", "next#1", "next#2"], "only the next input's values");
    const uncancelled = trickle.long.count * trickle.long.delay_ms;
    assert(elapsed < uncancelled / 2, `the next input waited ${elapsed} ms, so the first was not cancelled`);
    pipeline.free();
  });

  await step("a pipeline the bundle does not have is invalid-argument", async () => {
    assertEqual(await rejectedCode(bundle.create("nonexistent")), "invalid-argument", "create");
  });

  await step("bytes that are no bundle are invalid-bundle", async () => {
    const bytes = new TextEncoder().encode("this is not a box archive");
    assertEqual(await rejectedCode(api.Bundle.load(bytes)), "invalid-bundle", "load");
  });

  await step("a pipeline whose model the bundle lacks is load-failed, naming the model", async () => {
    const missing = await api.Bundle.load(new URL("missing-grammar.drb", fixtures));
    let error;
    try {
      await missing.create();
    } catch (e) {
      error = e;
    }
    assertEqual(error?.code, "load-failed", "create");
    assert(String(error?.message).includes("absent.cg3"), `the message names the model: ${error?.message}`);
    missing.free();
  });

  await step("an input the pipeline cannot take is run-failed, and the pipeline runs on", async () => {
    const pipeline = await bundle.create("disambiguate");
    assertEqual(await rejectedCode(collect(pipeline.forward({ not: "a string" }))), "run-failed", "forward");
    const c = expected.cases.find((c) => c.pipeline === "disambiguate");
    assertEqual(await collect(pipeline.forward(c.input)), c.outputs, "the next input");
    pipeline.free();
  });

  await step("a freed pipeline throws freed", async () => {
    const pipeline = await bundle.create("disambiguate");
    pipeline.free();
    pipeline.free();
    assertEqual(thrownCode(() => pipeline.forward("x")), "freed", "forward");
  });

  await step("panics on two threads at once poison the module, and each is reported with its thread", async () => {
    const logged = [];
    api.setLogger((event) => {
      if (event.level === "error") logged.push(event.message);
    });
    const panics = ["the first planned panic", "the second planned panic"];
    api.testing.threadPanics(panics);
    let code;
    let message;
    await until(() => {
      try {
        api.version();
        return false;
      } catch (error) {
        code = error.code;
        message = error.message;
        return true;
      }
    }, "the first trap to reach the host");
    assertEqual(code, "poisoned", "the next call");
    assertEqual(await rejectedCode(bundle.create("disambiguate")), "poisoned", "a later create");
    await until(() => logged.some((m) => m.includes("trapped") || m.includes("panicked")), "the second trap to reach the logger");
    const reports = [message, ...logged];
    const threads = panics.map((panic) => {
      const report = reports.find((m) => m.includes(panic));
      assert(report !== undefined, `"${panic}" is reported: ${JSON.stringify(reports)}`);
      const thread = /thread (\d+) panicked:/.exec(report)?.[1];
      assert(thread !== undefined, `the report names the thread: ${report}`);
      return thread;
    });
    assert(threads[0] !== threads[1], `each panic is on its own thread: ${JSON.stringify(reports)}`);
  });

  return results;
}
