// The generated wasm-bindgen glue, as the wrapper uses it. The generated
// module hands most results back untyped; these types give them the shapes
// the module builds, and tsc checks at build time that the generated module
// satisfies them when binding.ts hands it to Core. Declaring them here also
// lets the unit tests run the wrapper on a fake glue, and lets deno check the
// wrapper on a checkout that has no build output.

// [spec:drt:def:wasm.package.glue]
/** What the generated init function is given. The wrapper resolves URLs itself. */
export type GlueInitInput = BufferSource | Response | WebAssembly.Module;

// [spec:drt:def:wasm.package.glue]
/**
 * What the module calls back into, from `crates/divvun-runtime-wasm/src/sink.rs`,
 * always on the thread that called `init()`. Levels are numbers: 0 is off,
 * then 1 error, 2 warn, 3 info, 4 debug, 5 trace. These calls arrive while
 * the module is running, so none of them may throw.
 */
export interface GlueSink {
  /** One tracing event from any thread, which the module has already checked against the level. */
  log(level: number, target: string, message: string): void;
  /** A panic's message on this thread. The trap that ends the call follows at once. */
  panic(message: string): void;
  /** Another thread trapped, with the panic behind it when there was one. */
  trap(message: string): void;
}

// [spec:drt:def:wasm.package.glue]
/**
 * An object the glue hands out, which owns module memory until `free()`.
 * wasm-bindgen also frees one from its own `FinalizationRegistry` when the
 * object becomes unreachable, which the wrapper must never let happen after a
 * trap; see `Core`.
 */
export interface GlueObject {
  free(): void;
}

// [spec:drt:def:wasm.package.glue]
/** One value a pipeline gave, from `crates/divvun-runtime-wasm/src/pipeline.rs`. */
export type GlueValue =
  | { type: "string"; value: string }
  | { type: "bytes"; value: Uint8Array }
  /** `value` is JSON text, which the wrapper parses. */
  | { type: "json"; value: string };

// [spec:drt:def:wasm.package.glue]
/** The values a pipeline gives for one input. Freeing it before they run out cancels the input. */
export interface OutputGlue extends GlueObject {
  next(): Promise<GlueValue | undefined>;
}

// [spec:drt:def:wasm.package.glue]
/** A loaded pipeline, from `crates/divvun-runtime-wasm/src/pipeline.rs`. */
export interface PipelineGlue extends GlueObject {
  forwardString(input: string): OutputGlue;
  forwardBytes(input: Uint8Array): OutputGlue;
  /** `input` is JSON text. */
  forwardJson(input: string): OutputGlue;
}

// [spec:drt:def:wasm.package.glue]
/** A bundle held in module memory, from `crates/divvun-runtime-wasm/src/bundle.rs`. */
export interface BundleGlue extends GlueObject {
  pipelines(): string[];
  defaultPipeline(): string;
  /** `config` is JSON text: each command's config, keyed by command. */
  create(name: string | undefined, config: string): Promise<PipelineGlue>;
}

// [spec:drt:def:wasm.package.glue]
// [spec:drt:def:wasm+1]
/** The generated module's exports, as the wrapper uses them. */
export interface Glue {
  default(input: { module_or_path: GlueInitInput }): Promise<unknown>;
  install(sink: GlueSink, level: number): void;
  /** Starts the runtime's thread. Threads import the glue from `glueUrl`. */
  startRuntime(glueUrl: string): Promise<void>;
  setLogLevel(level: number): void;
  version(): string;
  readBundle(bytes: Uint8Array): Promise<BundleGlue>;
}
