/**
 * `@divvun/runtime`: Divvun Runtime for Web Workers. It loads pipeline
 * bundles (`.drb`) and runs their pipelines, with the runtime's threads as
 * Web Workers of its own. Import it in a Web Worker, in a browser or Deno: on
 * a page, serve the page cross-origin isolated, since its threads share
 * memory. Speech is not in the module.
 *
 * ```ts
 * await init();
 * const bundle = await Bundle.load(new URL("./grammar.drb", import.meta.url));
 * const pipeline = await bundle.create();
 * for await (const value of pipeline.forward("Mun leat")) console.log(value);
 * pipeline.free();
 * bundle.free();
 * ```
 *
 * @module
 */
import { core } from "./binding.ts";
import type { InitSource } from "./core.ts";
import type { Logger, LogLevel } from "./logging.ts";

export { Bundle, type BundleSource } from "./bundle.ts";
export type { InitSource } from "./core.ts";
export { DIVVUN_RUNTIME_ERROR_CODES, DivvunRuntimeError, type DivvunRuntimeErrorCode } from "./errors.ts";
export type { LogEvent, Logger, LogLevel } from "./logging.ts";
export { Outputs, Pipeline, type JsonValue, type PipelineInput, type PipelineOutput } from "./pipeline.ts";

// [spec:drt:req:wasm.package.init]
/**
 * Loads and starts the package's WebAssembly module, and the thread the
 * runtime runs on. Call it once, in a Web Worker, and wait for it before
 * anything else; that worker then starts each thread the runtime asks for,
 * so it must never block. With no argument it loads the `.wasm` file that
 * ships beside the package. Calling it again returns the same promise.
 */
export function init(source?: InitSource): Promise<void> {
  return core.init(source);
}

// [spec:drt:def:wasm.package]
/** The package's version. It is versioned on its own, apart from the runtime inside it. */
export function version(): string {
  return core.call((glue) => glue.version());
}

// [spec:drt:req:wasm.package.logging]
/**
 * Sends the runtime's log events, from every thread, to `logger`. `null`
 * puts back the default, which writes each event to the console method for
 * its level.
 */
export function setLogger(logger: Logger | null): void {
  core.setLogger(logger);
}

// [spec:drt:req:wasm.package.logging]
/**
 * Logs events at `level` and the more severe levels; `off` logs nothing.
 * The default is `warn`. The module never sends the levels below it.
 */
export function setLogLevel(level: LogLevel): void {
  core.setLogLevel(level);
}
