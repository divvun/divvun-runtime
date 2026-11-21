// [spec:drt:def:wasm.package.errors]
/**
 * Every code a {@link DivvunRuntimeError} can carry. Code may test
 * `error.code` against these; they do not change between releases.
 *
 * From the wrapper:
 * - `not-initialised`: a call came before `init()` had resolved.
 * - `init-failed`: `init()` could not load, compile or start the module, or
 *   ran where it cannot: outside a Web Worker, or without shared memory.
 * - `poisoned`: the module trapped, on any of its threads, for instance on a
 *   panic. Its memory cannot be trusted after that, so every later call
 *   throws this without entering it, and every call in flight rejects with it.
 * - `freed`: a call on an object after its `free()`.
 *
 * From the module, which `crates/divvun-runtime-wasm/src/error.rs` raises:
 * - `invalid-argument`: an argument the module cannot use, such as a
 *   pipeline the bundle does not have, or an input that is not JSON.
 * - `invalid-bundle`: bytes that are not a bundle, or a bundle whose
 *   pipeline.json does not describe its pipelines.
 * - `load-failed`: a pipeline whose commands could not be built, such as one
 *   naming a model the bundle does not hold. The message says which.
 * - `run-failed`: a pipeline that failed on its input.
 * - `thread-failed`: a thread the runtime needs could not be started.
 * - `internal`: a failure inside the module that no input should cause.
 */
export const DIVVUN_RUNTIME_ERROR_CODES = [
  "not-initialised",
  "init-failed",
  "poisoned",
  "freed",
  "invalid-argument",
  "invalid-bundle",
  "load-failed",
  "run-failed",
  "thread-failed",
  "internal",
] as const;

export type DivvunRuntimeErrorCode = (typeof DIVVUN_RUNTIME_ERROR_CODES)[number];

// [spec:drt:def:wasm.package.errors]
/** An error from Divvun Runtime. `code` says what went wrong, in a form code can test. */
export class DivvunRuntimeError extends Error {
  readonly code: DivvunRuntimeErrorCode;

  constructor(code: DivvunRuntimeErrorCode, message: string, options?: ErrorOptions) {
    super(message, options);
    this.name = "DivvunRuntimeError";
    this.code = code;
  }
}

function isErrorCode(code: string): code is DivvunRuntimeErrorCode {
  return (DIVVUN_RUNTIME_ERROR_CODES as readonly string[]).includes(code);
}

// [spec:drt:def:wasm.package.errors]
/**
 * The error for an object a glue call threw or rejected with, or null when
 * it is not one. The glue throws plain objects with `code` and `message`.
 */
export function fromGlue(thrown: unknown): DivvunRuntimeError | null {
  if (typeof thrown !== "object" || thrown === null || thrown instanceof Error) return null;
  const code: unknown = Reflect.get(thrown, "code");
  const message: unknown = Reflect.get(thrown, "message");
  if (typeof code !== "string" || typeof message !== "string") return null;
  if (!isErrorCode(code)) {
    return new DivvunRuntimeError("internal", `${message} (the module sent the unknown code ${code})`);
  }
  return new DivvunRuntimeError(code, message);
}

/** The message of anything a caller might throw. */
export function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
