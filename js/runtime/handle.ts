import type { Core } from "./core.ts";
import { DivvunRuntimeError } from "./errors.ts";
import type { GlueObject } from "./glue.ts";

// [spec:drt:req:wasm.package.free+1]
/**
 * The base of every object that owns WebAssembly memory. `free()` and
 * `[Symbol.dispose]()` release the memory, so a `using` declaration frees the
 * object at the end of its block. Freeing twice does nothing, and any other
 * call on a freed object throws `DivvunRuntimeError` with code `freed`, but
 * for the iterator calls an `Outputs` answers once it has ended. An object
 * dropped without `free()` is released once it has been garbage collected.
 */
export abstract class Handle<G extends GlueObject> implements Disposable {
  readonly #core: Core;
  #glue: G | null;

  protected constructor(core: Core, glue: G) {
    this.#core = core;
    this.#glue = glue;
    core.adopt(this, glue);
  }

  protected get core(): Core {
    return this.#core;
  }

  /** Runs `f` on the glue object, with the module instance's call checks. */
  protected use<T>(f: (glue: G) => T): T {
    return this.#core.call(() => f(this.#live()));
  }

  /** Runs `f` on the glue object, for glue that returns a promise. */
  protected useAsync<T>(f: (glue: G) => Promise<T>): Promise<T> {
    return this.#core.callAsync(() => f(this.#live()));
  }

  // [spec:drt:req:wasm.package.free+1]
  #live(): G {
    const glue = this.#glue;
    if (glue === null) throw new DivvunRuntimeError("freed", `this ${this.constructor.name} was freed`);
    return glue;
  }

  // [spec:drt:req:wasm.package.free+1]
  /** Releases the object's WebAssembly memory. Freeing twice does nothing. */
  free(): void {
    const glue = this.#glue;
    if (glue === null) return;
    this.#glue = null;
    this.#core.release(this, glue);
  }

  // [spec:drt:req:wasm.package.free+1]
  [Symbol.dispose](): void {
    this.free();
  }
}
