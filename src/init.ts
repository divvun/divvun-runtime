/**
 * The core of the pipeline-authoring API: the entry a pipeline receives,
 * the commands it builds, and how they connect. `divvun-runtime sync`
 * writes this module as `.divvun-rt/mod.ts`, beside a module per runtime
 * module whose functions make {@link Command}s.
 *
 * @module
 */

// [spec:drt:def:ts-api.core]
/** What a pipeline's entry takes: text, or the path of a file. */
export type ValueType = "string" | "path";

// [spec:drt:def:ts-api.core]
// [spec:drt:req:ts-api.core.registry]
/**
 * Every command made while a pipeline function runs, by id. The CLI clears
 * it, calls the pipeline function, and reads the pipeline's commands from
 * it.
 *
 * @internal
 */
export const _current = new Map<string, Command>();

// [spec:drt:def:ts-api.core]
/**
 * The input of a pipeline: what the caller forwards to it. A pipeline
 * function receives one, and passes it as the input of its first commands.
 */
export abstract class Entry {
  /** Marks the object as an entry in the pipeline's JSON. */
  type: "entry" = "entry";
  /** What the entry takes. */
  value_type: ValueType;

  /**
   * @param valueType What the entry takes.
   */
  constructor(valueType: ValueType) {
    this.value_type = valueType;
  }
}

// [spec:drt:def:ts-api.core]
/** An entry that takes text. Most pipelines take one. */
export class StringEntry extends Entry {
  constructor() {
    super("string");
  }
}

// [spec:drt:def:ts-api.core]
/** An entry that takes the path of a file rather than text. */
export class PathEntry extends Entry {
  constructor() {
    super("path");
  }
}

// [spec:drt:def:ts-api.core]
/**
 * An argument of a command, as a module's command function writes it: the
 * value, and the type the runtime reads it as.
 */
export class Arg {
  /**
   * The type the runtime reads the value as, such as `string`, `int`, or
   * `path`, a file of the bundle's assets.
   */
  type: string;
  /** The value. */
  value: any;

  /**
   * @param type The type the runtime reads the value as.
   * @param value The value.
   */
  constructor(type: string, value: any) {
    this.type = type;
    this.value = value;
  }
}

// [spec:drt:def:ts-api.core]
/** One input of a command: another command's output, the entry, or a reference to either. */
export type InputSingle = Command | Entry | Ref;

// [spec:drt:def:ts-api.core]
/**
 * What a command takes as its input: one {@link InputSingle}, or several.
 * The runtime does not run a command with several inputs yet, and
 * {@link merge}, which would join them, throws.
 */
export type PipelineValue = InputSingle | InputSingle[];

// [spec:drt:def:ts-api.core]
// [spec:drt:req:ts-api.core.registry]
/**
 * One step of a pipeline: a command of a runtime module, run on its input.
 * The command functions of the modules make these; a pipeline function
 * returns the one whose output is the pipeline's.
 *
 * Each command made is recorded under its id, which names it in the
 * pipeline's JSON, in the CLI's output, and in the configuration a
 * pipeline is started with. An id already used gets a numeric suffix, with
 * a warning.
 */
export class Command {
  /** Marks the object as a command in the pipeline's JSON. */
  type: "command" = "command";
  /** The runtime module the command belongs to, such as `hfst`. */
  module: string;
  /** The command's name in its module, such as `tokenize`. */
  command: string;
  /** What the command runs on. */
  input: PipelineValue;
  /** The type of value the command gives, such as `string` or `json`. */
  returns: string;
  /** The name of the type of the configuration the command takes, if it takes one. */
  config?: string;
  /** The command's arguments, by name. */
  args?: { [key: string]: Arg };
  /**
   * The format of the command's output, for tools that show it: `cg3` for
   * a CG-3 stream, `audio` for speech.
   */
  kind?: string;

  // [spec:drt:req:ts-api.core.registry]
  /**
   * Makes the command and records it under `config.id`, or under a random
   * id when it has none.
   *
   * @param config The command and its input. `schema` is accepted and not
   *   kept.
   */
  constructor(config: {
    id?: string;
    module: string;
    command: string;
    input: PipelineValue;
    returns: string;
    config?: string;
    args?: { [key: string]: Arg };
    schema?: string;
    kind?: string;
  }) {
    this.module = config.module;
    this.command = config.command;
    this.input = config.input;
    this.returns = config.returns;
    if (config.config) {
      this.config = config.config;
    }
    if (config.args) {
      this.args = config.args;
    }
    if (config.kind) {
      this.kind = config.kind;
    }

    // Store reference for pipeline processing - use provided ID or generate random one
    let id = config.id || Math.random().toString(16).substring(2);
    if (_current.has(id)) {
      let suffix = 1;
      while (_current.has(`${id}_${suffix}`)) {
        suffix++;
      }
      const newId = `${id}_${suffix}`;
      console.error(`Warning: duplicate pipeline ID "${id}" renamed to "${newId}"`);
      id = newId;
    }
    _current.set(id, this);
  }
}

// [spec:drt:def:ts-api.core.ref]
/**
 * A reference to a command's output, or to the entry, by the id the
 * pipeline's JSON knows it by.
 */
export class Ref {
  /** Marks the object as a reference in the pipeline's JSON. */
  type: "ref" = "ref";
  /** The id of the command referred to, or `#/entry` for the entry. */
  ref: string;

  // [spec:drt:def:ts-api.core.ref]
  /**
   * @param something The command, entry, or reference to refer to. A
   *   command must have been made while this pipeline function runs.
   * @throws Error if the command was not.
   */
  constructor(something: InputSingle) {
    if (something instanceof Command) {
      // Find the command ID in our current map
      for (const [id, cmd] of _current.entries()) {
        if (cmd === something) {
          this.ref = id;
          return;
        }
      }
      throw new Error(
        `Command not found in pipeline registry. This is a bug in divvun-runtime.`
      );
    } else if (something instanceof Ref) {
      // If it's already a Ref, just use its ref
      this.ref = something.ref;
    } else {
      // It's an Entry
      this.ref = "#/entry";
    }
  }
}

// [spec:drt:req:pipeline.merge]
/**
 * Would join the outputs of `inputs` into one input. The runtime cannot yet
 * run a command with several inputs, so it throws, while the pipeline
 * function runs, rather than make a pipeline that cannot start.
 *
 * @param inputs The outputs to join.
 * @throws Always.
 */
export function merge(...inputs: InputSingle[]): never {
  throw new Error(
    `merge of ${inputs.length} inputs: a command cannot yet take several inputs`,
  );
}

// [spec:drt:sem:ts-api.core.to-json]
/**
 * A pipeline as the JSON the runtime reads: its entry, the reference to
 * the command whose output is the pipeline's, and every command by id.
 *
 * @param entry The pipeline's entry.
 * @param output The reference to the pipeline's last command.
 * @param commands Every command of the pipeline, by id.
 * @returns The pipeline's JSON, indented.
 */
export function toJson(
  entry: Entry,
  output: Ref,
  commands: { [key: string]: Command },
): string {
  return JSON.stringify(
    {
      commands,
      entry,
      output,
    },
    null,
    2,
  );
}

// Global function to convert pipeline to JSON - this will be called by Deno
// [spec:drt:sem:ts-api.core.to-json]
(globalThis as any).__divvun_runtime_to_json = toJson;
