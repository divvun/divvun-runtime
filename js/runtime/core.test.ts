// Unit tests for the wrapper's module instance, against a fake glue, so they
// need no build.

import { Deferred, emptyModule, FakeGlue, glueNowhere, nowhere } from "../test/fake-glue.ts";
import { Core } from "./core.ts";
import { DivvunRuntimeError } from "./errors.ts";
import type { LogEvent } from "./logging.ts";

function assert(condition: boolean, message: string): asserts condition {
  if (!condition) throw new Error(message);
}

function codeOf(error: unknown): string {
  return error instanceof DivvunRuntimeError ? error.code : `not a DivvunRuntimeError: ${error}`;
}

function thrownCode(f: () => unknown): string {
  try {
    f();
  } catch (error) {
    return codeOf(error);
  }
  throw new Error("it returned");
}

async function rejectedCode(promise: Promise<unknown>): Promise<string> {
  try {
    await promise;
  } catch (error) {
    return codeOf(error);
  }
  throw new Error("it resolved");
}

async function started(glue = new FakeGlue()): Promise<{ core: Core; glue: FakeGlue }> {
  const core = new Core(glue, nowhere, glueNowhere);
  await core.init(emptyModule);
  return { core, glue };
}

// [spec:drt:req:wasm.package.init/test]
Deno.test("a call before init throws not-initialised, and init starts the runtime with the glue's URL", async () => {
  const glue = new FakeGlue();
  const core = new Core(glue, nowhere, glueNowhere);
  assert(thrownCode(() => core.call((g) => g.version())) === "not-initialised", "a call before init");
  await core.init(emptyModule);
  assert(glue.glueUrl === glueNowhere.href, "startRuntime is given the glue's URL");
  assert(glue.level === 2, "the module starts at warn");
  assert(core.call((g) => g.version()) === "0.0.0-fake", "a call after init");
});

// [spec:drt:req:wasm.package.init/test]
Deno.test("init without shared memory is init-failed, and can be tried again", async () => {
  const shared = globalThis.SharedArrayBuffer;
  const core = new Core(new FakeGlue(), nowhere, glueNowhere);
  Reflect.deleteProperty(globalThis, "SharedArrayBuffer");
  try {
    assert((await rejectedCode(core.init(emptyModule))) === "init-failed", "init without shared memory");
  } finally {
    globalThis.SharedArrayBuffer = shared;
  }
  await core.init(emptyModule);
});

// [spec:drt:def:wasm.package.errors/test]
Deno.test("a glue error object becomes a DivvunRuntimeError with its code", async () => {
  const { core, glue } = await started();
  glue.readBundle = () => Promise.reject({ code: "invalid-bundle", message: "not a box archive" });
  let error: unknown;
  try {
    await core.callAsync((g) => g.readBundle(emptyModule));
  } catch (e) {
    error = e;
  }
  assert(error instanceof DivvunRuntimeError, "a DivvunRuntimeError");
  assert(error.code === "invalid-bundle" && error.message === "not a box archive", `${error}`);
});

// [spec:drt:req:wasm.package.poison+1/test]
Deno.test("a trap on another thread rejects calls in flight and poisons every later call", async () => {
  const { core, glue } = await started();
  const pending = new Deferred<never>();
  glue.readBundle = () => pending.promise;
  const inFlight = core.callAsync((g) => g.readBundle(emptyModule));
  glue.sink?.trap("a thread panicked: out of luck");
  assert((await rejectedCode(inFlight)) === "poisoned", "the call in flight");
  pending.reject({ code: "internal", message: "too late" });
  let message = "";
  try {
    core.call((g) => g.version());
  } catch (error) {
    message = error instanceof Error ? error.message : "";
  }
  assert(message.includes("out of luck"), `a later call says why: ${message}`);
});

// [spec:drt:req:wasm.package.poison+1/test]
Deno.test("each trap after the first reaches the logger as an error", async () => {
  const { core, glue } = await started();
  const events: LogEvent[] = [];
  core.setLogger((event) => events.push(event));
  glue.sink?.trap("thread 2 panicked: first");
  glue.sink?.trap("thread 3 panicked: second");
  glue.sink?.panic("third");
  let message = "";
  try {
    core.call((g) => g.version());
  } catch (error) {
    message = error instanceof Error ? error.message : "";
  }
  assert(message.includes("thread 2 panicked: first"), `the first poisons: ${message}`);
  assert(JSON.stringify(events) === JSON.stringify([
    { level: "error", target: "divvun_runtime_wasm::sink", message: "thread 3 panicked: second" },
    { level: "error", target: "divvun_runtime_wasm::sink", message: "the module panicked on the host: third" },
  ]), JSON.stringify(events));
});

// [spec:drt:req:wasm.package.poison+1/test]
Deno.test("a panic on the host poisons the instance", async () => {
  const { core, glue } = await started();
  glue.sink?.panic("index out of bounds");
  assert(thrownCode(() => core.call((g) => g.version())) === "poisoned", "the next call");
});

// [spec:drt:req:wasm.package.poison+1/test]
Deno.test("a trap the glue throws poisons the instance", async () => {
  const { core } = await started();
  const thrown = thrownCode(() =>
    core.call(() => {
      throw new WebAssembly.RuntimeError("unreachable");
    })
  );
  assert(thrown === "poisoned", "the call that trapped");
  assert(thrownCode(() => core.call((g) => g.version())) === "poisoned", "the next call");
});

// [spec:drt:req:wasm.package.logging/test]
Deno.test("events reach the logger, and a logger that throws does not throw into the module", async () => {
  const { core, glue } = await started();
  const events: LogEvent[] = [];
  core.setLogger((event) => events.push(event));
  glue.sink?.log(3, "divvun_runtime::modules::cg3", "loaded");
  assert(JSON.stringify(events) === JSON.stringify([
    { level: "info", target: "divvun_runtime::modules::cg3", message: "loaded" },
  ]), JSON.stringify(events));
  const realError = console.error;
  console.error = () => {};
  try {
    core.setLogger(() => {
      throw new Error("a broken logger");
    });
    glue.sink?.log(1, "x", "y");
  } finally {
    console.error = realError;
  }
  core.setLogLevel("debug");
  assert(glue.level === 4, "setLogLevel reaches the module");
  assert(thrownCode(() => core.setLogLevel("loud" as never)) === "invalid-argument", "an unknown level");
});
