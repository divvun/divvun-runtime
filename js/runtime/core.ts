import { DivvunRuntimeError, fromGlue, messageOf } from "./errors.ts";
import type { Glue, GlueInitInput, GlueObject, GlueSink } from "./glue.ts";
import {
  consoleLogger,
  eventLevel,
  isLogLevel,
  levelNumber,
  type Logger,
  type LogLevel,
} from "./logging.ts";

/**
 * Where `init()` loads the module from: a URL (a string is read as one), a
 * `Response`, the module's bytes, or a compiled `WebAssembly.Module`.
 */
export type InitSource = string | URL | Response | BufferSource | WebAssembly.Module;

const SINK_TARGET = "divvun_runtime_wasm::sink";

// [spec:drt:def:wasm.package]
// [spec:drt:req:wasm.package.poison+1]
/**
 * The WebAssembly module instance and the state the wrapper keeps about it.
 * The package makes exactly one, in binding.ts, and every call into the
 * module goes through it.
 *
 * The module has threads. The one that calls `init()` is the host: it
 * starts every other thread, so it must never block, and every call that
 * waits for the runtime returns a promise. A trap on any thread poisons the
 * instance, and every call in flight rejects.
 */
export class Core<G extends Glue = Glue> {
  readonly #glue: G;
  readonly #defaultSource: URL;
  readonly #glueUrl: URL;
  #starting: Promise<void> | null = null;
  /** The module is instantiated, so a failed start cannot be tried again. */
  #instantiated = false;
  #ready = false;
  /** Set by the first trap or panic, and never cleared. */
  #poison: { message: string; cause: unknown } | null = null;
  /** Rejects each call in flight, for a trap that happens while it waits. */
  readonly #pending = new Set<(error: DivvunRuntimeError) => void>();
  #logger: Logger = consoleLogger;
  // [spec:drt:req:wasm.package.poison+1]
  /**
   * Glue objects held for the life of the worker once the instance is
   * poisoned. Unreachable, wasm-bindgen's own registry would free them by
   * entering the module, which a poisoned instance must never do.
   */
  readonly #kept: GlueObject[] = [];
  // [spec:drt:req:wasm.package.free+1]
  /**
   * Frees the glue object of a wrapper the caller dropped. Holding the glue
   * object as the held value keeps it reachable, so wasm-bindgen's registry
   * never frees it first.
   */
  readonly #registry = new FinalizationRegistry<GlueObject>((glue) => this.#free(glue, false));
  // [spec:drt:req:wasm.package.poison+1]
  readonly #sink: GlueSink = {
    log: (level, target, message) => this.#deliver(level, target, message),
    // Every panic aborts into a trap, which may surface far from any call: a
    // panic in a task the host runs traps in a microtask of its own.
    panic: (message) => this.#reported(`the module panicked on the host: ${message}`),
    trap: (message) => this.#reported(message),
  };

  /**
   * `defaultSource` is the module's `.wasm` file, and `glueUrl` its
   * wasm-bindgen glue, which every other thread imports. Nothing is loaded yet.
   */
  constructor(glue: G, defaultSource: URL, glueUrl: URL) {
    this.#glue = glue;
    this.#defaultSource = defaultSource;
    this.#glueUrl = glueUrl;
  }

  // [spec:drt:req:wasm.package.init]
  /**
   * Loads and starts the module, and the runtime's thread. Every call after
   * the first returns the first call's promise, whatever its argument, so
   * there is only ever one instance. A start that fails before the module
   * runs leaves no instance, and the next call tries again.
   */
  init(source?: InitSource): Promise<void> {
    if (this.#starting === null) {
      const starting = this.#start(source ?? this.#defaultSource);
      this.#starting = starting;
      starting.catch(() => {
        if (this.#starting === starting && !this.#instantiated) this.#starting = null;
      });
    }
    return this.#starting;
  }

  // [spec:drt:req:wasm.package.init]
  async #start(source: InitSource): Promise<void> {
    const unsupported = unsupportedHost();
    if (unsupported !== null) throw new DivvunRuntimeError("init-failed", unsupported);
    try {
      await this.#glue.default({ module_or_path: await load(source) });
    } catch (error) {
      throw new DivvunRuntimeError("init-failed", `cannot start Divvun Runtime: ${messageOf(error)}`, {
        cause: error,
      });
    }
    this.#instantiated = true;
    this.#enter(() => this.#glue.install(this.#sink, levelNumber("warn")));
    try {
      await this.#settle(this.#glue.startRuntime(this.#glueUrl.href));
    } catch (error) {
      throw new DivvunRuntimeError(
        "init-failed",
        `cannot start Divvun Runtime's thread: ${messageOf(error)}`,
        { cause: error },
      );
    }
    this.#ready = true;
  }

  // [spec:drt:req:wasm.package.init]
  // [spec:drt:req:wasm.package.poison+1]
  /**
   * Runs `f` against the glue once `init()` has resolved, and turns whatever
   * it throws into a `DivvunRuntimeError`. After a trap it throws `poisoned`
   * without running `f`.
   */
  call<T>(f: (glue: G) => T): T {
    this.#check();
    return this.#enter(() => f(this.#glue));
  }

  // [spec:drt:req:wasm.package.poison+1]
  /**
   * `call` for glue that returns a promise: the result rejects with a
   * `DivvunRuntimeError`, and with `poisoned` when the module traps first,
   * on whichever thread.
   */
  callAsync<T>(f: (glue: G) => Promise<T>): Promise<T> {
    try {
      this.#check();
      return this.#settle(this.#enter(() => f(this.#glue)));
    } catch (error) {
      return Promise.reject(error);
    }
  }

  // [spec:drt:req:wasm.package.poison+1]
  #settle<T>(promise: Promise<T>): Promise<T> {
    return new Promise<T>((resolve, reject) => {
      const fail = (error: DivvunRuntimeError) => {
        this.#pending.delete(fail);
        reject(error);
      };
      this.#pending.add(fail);
      promise.then(
        (value) => {
          if (!this.#pending.delete(fail)) return;
          if (this.#poison !== null) reject(this.#poisoned());
          else resolve(value);
        },
        (error: unknown) => {
          if (!this.#pending.delete(fail)) return;
          reject(this.#translate(error));
        },
      );
    });
  }

  // [spec:drt:req:wasm.package.init]
  // [spec:drt:req:wasm.package.poison+1]
  #check(): void {
    if (this.#poison !== null) throw this.#poisoned();
    if (!this.#ready) {
      throw new DivvunRuntimeError(
        "not-initialised",
        "Divvun Runtime is not initialised: call init() and wait for it to resolve first",
      );
    }
  }

  // [spec:drt:req:wasm.package.poison+1]
  #enter<T>(f: () => T): T {
    let result: T;
    try {
      result = f();
    } catch (error) {
      throw this.#translate(error);
    }
    // A logger that called back in can trap the module in a nested call. That
    // poisons the instance without unwinding this call, whose result is then
    // as untrustworthy as the memory it came from.
    if (this.#poison !== null) throw this.#poisoned();
    return result;
  }

  // [spec:drt:req:wasm.package.poison+1]
  // [spec:drt:def:wasm.package.errors]
  #translate(error: unknown): unknown {
    if (error instanceof DivvunRuntimeError) return error;
    if (error instanceof WebAssembly.RuntimeError) {
      this.#poisonWith(`the module trapped: ${error.message}`, error);
      return this.#poisoned();
    }
    return fromGlue(error) ?? error;
  }

  // [spec:drt:req:wasm.package.poison+1]
  /**
   * A panic or trap the sink reports. The first poisons the instance, and
   * each after it goes to the logger as an error, so that none is lost. A
   * trap out of a call does not come here: after a panic on the host it is
   * the abort the sink has already reported.
   */
  #reported(message: string): void {
    if (this.#poison === null) this.#poisonWith(message);
    else this.#deliver(levelNumber("error"), SINK_TARGET, message);
  }

  // [spec:drt:req:wasm.package.poison+1]
  #poisonWith(message: string, cause?: unknown): void {
    if (this.#poison !== null) return;
    this.#poison = { message, cause };
    const pending = [...this.#pending];
    this.#pending.clear();
    for (const fail of pending) fail(this.#poisoned());
  }

  // [spec:drt:req:wasm.package.poison+1]
  #poisoned(): DivvunRuntimeError {
    const message = this.#poison?.message ?? "the module trapped";
    return new DivvunRuntimeError("poisoned", `${message}. Start the worker again to recover.`, {
      cause: this.#poison?.cause,
    });
  }

  // [spec:drt:req:wasm.package.logging]
  /** Sends the runtime's log events to `logger`, or to the console for null. */
  setLogger(logger: Logger | null): void {
    this.#check();
    if (logger !== null && typeof logger !== "function") {
      throw new DivvunRuntimeError("invalid-argument", "a logger is a function, or null for the console");
    }
    this.#logger = logger ?? consoleLogger;
  }

  // [spec:drt:req:wasm.package.logging]
  /** Logs events at `level` and the levels before it. The module skips the rest. */
  setLogLevel(level: LogLevel): void {
    this.#check();
    if (!isLogLevel(level)) {
      throw new DivvunRuntimeError("invalid-argument", `there is no log level called ${String(level)}`);
    }
    this.#enter(() => this.#glue.setLogLevel(levelNumber(level)));
  }

  // A logger that throws must not throw into the module, which is mid-call.
  // [spec:drt:req:wasm.package.logging]
  #deliver(level: number, target: string, message: string): void {
    try {
      this.#logger({ level: eventLevel(level), target, message });
    } catch (error) {
      console.error("Divvun Runtime: the logger threw:", error);
    }
  }

  // [spec:drt:req:wasm.package.free+1]
  /** Frees `glue` when `owner` becomes unreachable, unless `release` frees it first. */
  adopt(owner: object, glue: GlueObject): void {
    this.#registry.register(owner, glue, owner);
  }

  // [spec:drt:req:wasm.package.free+1]
  /** Frees `glue` at once, for `owner.free()`. Throws `poisoned` only if freeing traps. */
  release(owner: object, glue: GlueObject): void {
    this.#registry.unregister(owner);
    this.#free(glue, true);
  }

  // [spec:drt:req:wasm.package.free+1]
  // [spec:drt:req:wasm.package.poison+1]
  #free(glue: GlueObject, explicit: boolean): void {
    if (this.#poison !== null) {
      this.#kept.push(glue);
      return;
    }
    try {
      this.#enter(() => glue.free());
    } catch (error) {
      // A finalizer has no caller to throw to. The next call reports the poison.
      if (explicit) throw error;
    }
  }
}

// [spec:drt:req:wasm.package.init]
/**
 * Why the module cannot start here, or null. Its threads share memory, which
 * needs `SharedArrayBuffer`: a page must be cross-origin isolated for that.
 * The host waits on locks its threads hold, which a page's main thread may not.
 */
function unsupportedHost(): string | null {
  if (typeof SharedArrayBuffer === "undefined") {
    return "Divvun Runtime needs shared memory, which a page has only when served cross-origin isolated (with the COOP and COEP headers)";
  }
  if ("document" in globalThis) {
    return "Divvun Runtime runs in a Web Worker, not on a page's main thread";
  }
  if (typeof Worker === "undefined") {
    return "Divvun Runtime needs Web Workers to start its threads";
  }
  return null;
}

// [spec:drt:req:wasm.package.init]
async function load(source: InitSource): Promise<GlueInitInput> {
  if (typeof source === "string" || source instanceof URL) return checked(await fetch(source));
  if (source instanceof Response) return checked(source);
  return source;
}

function checked(response: Response): Response {
  if (!response.ok) {
    throw new Error(`${response.url || "the response"} answered HTTP ${response.status}`);
  }
  return response;
}
