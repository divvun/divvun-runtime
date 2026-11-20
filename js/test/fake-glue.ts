// A stand-in for the generated glue, so the wrapper's unit tests need no
// build. It keeps what the wrapper hands it, and lets a test answer each
// call, panic, or trap a thread at the moment it chooses.

import type { BundleGlue, Glue, GlueSink, GlueValue, OutputGlue, PipelineGlue } from "../runtime/glue.ts";

/** A promise a test settles itself. */
export class Deferred<T> {
  readonly promise: Promise<T>;
  resolve!: (value: T) => void;
  reject!: (error: unknown) => void;

  constructor() {
    this.promise = new Promise<T>((resolve, reject) => {
      this.resolve = resolve;
      this.reject = reject;
    });
  }
}

export class FakeOutput implements OutputGlue {
  freed = false;
  readonly #values: (GlueValue | Error | object)[];

  /** Gives `values` in turn; an `Error` or a plain error object is thrown in its place. */
  constructor(values: (GlueValue | Error | object)[]) {
    this.#values = [...values];
  }

  next(): Promise<GlueValue | undefined> {
    const value = this.#values.shift();
    if (value === undefined) return Promise.resolve(undefined);
    if (!("type" in value)) return Promise.reject(value);
    return Promise.resolve(value as GlueValue);
  }

  free(): void {
    this.freed = true;
  }
}

export class FakePipeline implements PipelineGlue {
  freed = false;
  readonly inputs: { kind: string; input: string | Uint8Array }[] = [];
  outputs: (GlueValue | Error | object)[] = [];
  lastOutput: FakeOutput | null = null;

  #answer(kind: string, input: string | Uint8Array): OutputGlue {
    this.inputs.push({ kind, input });
    this.lastOutput = new FakeOutput(this.outputs);
    return this.lastOutput;
  }

  forwardString(input: string): OutputGlue {
    return this.#answer("string", input);
  }

  forwardBytes(input: Uint8Array): OutputGlue {
    return this.#answer("bytes", input);
  }

  forwardJson(input: string): OutputGlue {
    return this.#answer("json", input);
  }

  free(): void {
    this.freed = true;
  }
}

export class FakeBundle implements BundleGlue {
  freed = false;
  readonly created: { name: string | undefined; config: string }[] = [];
  /** What the next `create` gives; a test may swap in a deferred one. */
  creating: () => Promise<PipelineGlue> = () => Promise.resolve(new FakePipeline());

  pipelines(): string[] {
    return ["disambiguate", "sentences"];
  }

  defaultPipeline(): string {
    return "disambiguate";
  }

  create(name: string | undefined, config: string): Promise<PipelineGlue> {
    this.created.push({ name, config });
    return this.creating();
  }

  free(): void {
    this.freed = true;
  }
}

export class FakeGlue implements Glue {
  sink: GlueSink | null = null;
  level = -1;
  glueUrl: string | null = null;
  bundle = new FakeBundle();
  readBundles: Uint8Array[] = [];

  default(): Promise<unknown> {
    return Promise.resolve();
  }

  install(sink: GlueSink, level: number): void {
    this.sink = sink;
    this.level = level;
  }

  startRuntime(glueUrl: string): Promise<void> {
    this.glueUrl = glueUrl;
    return Promise.resolve();
  }

  setLogLevel(level: number): void {
    this.level = level;
  }

  version(): string {
    return "0.0.0-fake";
  }

  readBundle(bytes: Uint8Array): Promise<BundleGlue> {
    this.readBundles.push(bytes);
    return Promise.resolve(this.bundle);
  }
}

export const nowhere = new URL("http://127.0.0.1:9/never.wasm");
export const glueNowhere = new URL("http://127.0.0.1:9/never.js");
/** The smallest module there is; the fake glue never compiles it. */
export const emptyModule = new Uint8Array([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0]);
