import type { Core } from "./core.ts";
import { DivvunRuntimeError, messageOf } from "./errors.ts";
import type { BundleGlue } from "./glue.ts";
import { Handle } from "./handle.ts";
import { packageCore } from "./package-core.ts";
import { type JsonValue, Pipeline } from "./pipeline.ts";

// [spec:drt:sem:wasm.package.forward]
/** Where `Bundle.load` reads a bundle from: a URL (a string is read as one), a `Response`, or its bytes. */
export type BundleSource = string | URL | Response | BufferSource;

// [spec:drt:sem:wasm.package.forward]
/**
 * A bundle (a `.drb`, as `divvun-runtime bundle` writes it) held in the
 * module's memory, and the pipelines its pipeline.json names. Pipelines made
 * from one bundle share the models they have in common.
 */
export class Bundle extends Handle<BundleGlue> {
  /** The names of its pipelines, in pipeline.json's order. */
  readonly pipelines: readonly string[];
  /** The pipeline `create` loads when given no name. */
  readonly defaultPipeline: string;

  /** @internal Made by `Bundle.load`. */
  constructor(core: Core, glue: BundleGlue) {
    super(core, glue);
    this.pipelines = Object.freeze(this.use((glue) => glue.pipelines()));
    this.defaultPipeline = this.use((glue) => glue.defaultPipeline());
  }

  // [spec:drt:sem:wasm.package.forward]
  /**
   * Reads a bundle into the module, which keeps a copy of its bytes for as
   * long as the bundle or a pipeline made from it lives.
   */
  static load(source: BundleSource): Promise<Bundle> {
    return loadBundle(packageCore(), source);
  }

  // [spec:drt:sem:wasm.package.forward]
  /**
   * Loads the pipeline `name`, or the default one, building each of its
   * commands. `config` is each command's config, keyed by the command's name
   * in pipeline.json.
   */
  create(name?: string, config: Record<string, JsonValue> = {}): Promise<Pipeline> {
    return this.useAsync((glue) => glue.create(name, JSON.stringify(config))).then(
      (pipeline) => new Pipeline(this.core, pipeline),
    );
  }
}

// [spec:drt:sem:wasm.package.forward]
export async function loadBundle(core: Core, source: BundleSource): Promise<Bundle> {
  const bytes = await read(source);
  const glue = await core.callAsync((glue) => glue.readBundle(bytes));
  return new Bundle(core, glue);
}

// [spec:drt:sem:wasm.package.forward]
async function read(source: BundleSource): Promise<Uint8Array> {
  if (ArrayBuffer.isView(source)) {
    return new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
  }
  if (source instanceof ArrayBuffer) return new Uint8Array(source);
  let response: Response;
  try {
    response = source instanceof Response ? source : await fetch(source);
  } catch (error) {
    throw new DivvunRuntimeError("invalid-argument", `cannot fetch the bundle: ${messageOf(error)}`, {
      cause: error,
    });
  }
  if (!response.ok) {
    throw new DivvunRuntimeError(
      "invalid-argument",
      `${response.url || "the bundle"} answered HTTP ${response.status}`,
    );
  }
  return new Uint8Array(await response.arrayBuffer());
}
