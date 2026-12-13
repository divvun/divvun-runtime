// The entry module of a test build: the package's API and the module's test
// hooks, from crates/divvun-runtime-wasm/src/test_hooks.rs. js/build.mjs
// compiles it only with --test, into target/js-test, so the published package
// never contains it.

import { core } from "./binding.ts";
import type { Glue } from "./glue.ts";

export * from "./index.ts";

// [spec:drt:sem:wasm.test-hooks+1]
/** The exports a test build of the module adds. */
interface TestHooksGlue {
  testPanic(message: string): void;
  testThreadPanics(messages: string[]): void;
  testLog(level: number, message: string): void;
  testThreadLog(level: number, message: string): void;
}

// [spec:drt:sem:wasm.test-hooks+1]
export interface TestHooks {
  /** Panics on the host, the worker that called `init()`. */
  panic(message: string): void;
  /**
   * Panics on a thread of its own for each of `messages`, all at once. Their
   * traps reach the host afterwards.
   */
  threadPanics(messages: string[]): void;
  /** Logs `message` at `level` (1 error to 5 trace) on the host. */
  log(level: number, message: string): void;
  /** Logs `message` at `level` (1 error to 5 trace) on another thread. */
  threadLog(level: number, message: string): void;
}

function hooks(glue: Glue): TestHooksGlue {
  return glue as unknown as TestHooksGlue;
}

// [spec:drt:sem:wasm.test-hooks+1]
export const testing: TestHooks = {
  panic: (message) => core.call((glue) => hooks(glue).testPanic(message)),
  threadPanics: (messages) => core.call((glue) => hooks(glue).testThreadPanics(messages)),
  log: (level, message) => core.call((glue) => hooks(glue).testLog(level, message)),
  threadLog: (level, message) => core.call((glue) => hooks(glue).testThreadLog(level, message)),
};
