import type { Bundle } from "./bundle.ts";
import type { Core } from "./core.ts";
import { DivvunRuntimeError } from "./errors.ts";
import type { GlueValue, OutputGlue, PipelineGlue } from "./glue.ts";
import { Handle } from "./handle.ts";

export type JsonValue = null | boolean | number | string | JsonValue[] | { [key: string]: JsonValue };

/**
 * What a pipeline takes: a string, bytes, or any other value as JSON. Which
 * one a pipeline wants is its entry's `value_type`; an input of another type
 * fails with `run-failed`.
 */
export type PipelineInput = string | Uint8Array | JsonValue;

/**
 * What a pipeline gives: a string, bytes, or a value parsed from JSON. Which
 * one a pipeline gives is its output command's return type.
 */
export type PipelineOutput = string | Uint8Array | JsonValue;

// [spec:drt:sem:wasm.package.forward]
/**
 * A pipeline loaded from a {@link Bundle}, with the state its commands keep
 * from one input to the next. Its work runs on the runtime's threads.
 */
export class Pipeline extends Handle<PipelineGlue> {
  /** @internal Made by `Bundle.create`. */
  constructor(core: Core, glue: PipelineGlue) {
    super(core, glue);
  }

  // [spec:drt:sem:wasm.package.forward]
  /**
   * Runs the pipeline on `input`, yielding each value it gives, in order.
   * Inputs may overlap, each yielding its own values, and the stages take
   * them in the order they were given, so one stage can work on an input
   * while the next works on the one before. Leaving the loop early cancels
   * the input: each stage drops the work it has in flight for it.
   */
  forward(input: PipelineInput): Outputs {
    const output = this.use((glue) => {
      if (typeof input === "string") return glue.forwardString(input);
      if (input instanceof Uint8Array) return glue.forwardBytes(input);
      const json = JSON.stringify(input);
      if (json === undefined) {
        throw new DivvunRuntimeError("invalid-argument", "a pipeline takes a string, bytes or a JSON value");
      }
      return glue.forwardJson(json);
    });
    return new Outputs(this.core, output);
  }
}

// [spec:drt:sem:wasm.package.forward]
// [spec:drt:req:wasm.package.free+1]
/**
 * The values a pipeline gives for one input, as an async iterator. It frees
 * itself when the values run out, when the input fails, and when a loop
 * leaves early, which cancels the input; `next()` then resolves to
 * `{ done: true }` every time, but throws `freed` after a `free()` before then.
 */
export class Outputs extends Handle<OutputGlue> implements AsyncIterableIterator<PipelineOutput> {
  #ended = false;

  /** @internal Made by `Pipeline.forward`. */
  constructor(core: Core, glue: OutputGlue) {
    super(core, glue);
  }

  // [spec:drt:sem:wasm.package.forward]
  // [spec:drt:req:wasm.package.outputs-done]
  async next(): Promise<IteratorResult<PipelineOutput, undefined>> {
    if (this.#ended) return { done: true, value: undefined };
    let value: GlueValue | undefined;
    try {
      value = await this.useAsync((glue) => glue.next());
    } catch (error) {
      this.#end();
      throw error;
    }
    if (value === undefined) {
      this.#end();
      return { done: true, value: undefined };
    }
    return { done: false, value: fromGlue(value) };
  }

  // [spec:drt:sem:wasm.package.forward]
  async return(): Promise<IteratorResult<PipelineOutput, undefined>> {
    this.#end();
    return { done: true, value: undefined };
  }

  [Symbol.asyncIterator](): Outputs {
    return this;
  }

  /** Frees the output, unless the module is poisoned, whose error the caller already has. */
  #end(): void {
    this.#ended = true;
    try {
      this.free();
    } catch {
      // Freeing traps only on a poisoned instance; the next call reports it.
    }
  }
}

// [spec:drt:sem:wasm.package.forward]
function fromGlue(value: GlueValue): PipelineOutput {
  switch (value.type) {
    case "string":
    case "bytes":
      return value.value;
    case "json":
      return JSON.parse(value.value) as JsonValue;
  }
}
