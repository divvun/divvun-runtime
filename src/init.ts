// [spec:drt:def:ts-api.core]
export type ValueType = "string" | "path";

// [spec:drt:def:ts-api.core]
// [spec:drt:req:ts-api.core.registry]
export const _current = new Map<string, Command>();

// [spec:drt:def:ts-api.core]
export abstract class Entry {
  type: "entry" = "entry";
  value_type: ValueType;

  constructor(valueType: ValueType) {
    this.value_type = valueType;
  }
}

// [spec:drt:def:ts-api.core]
export class StringEntry extends Entry {
  constructor() {
    super("string");
  }
}

// [spec:drt:def:ts-api.core]
export class PathEntry extends Entry {
  constructor() {
    super("path");
  }
}

// [spec:drt:def:ts-api.core]
export class Arg {
  type: string;
  value: any;

  constructor(type: string, value: any) {
    this.type = type;
    this.value = value;
  }
}

// [spec:drt:def:ts-api.core]
export type InputSingle = Command | Entry | Ref;
// [spec:drt:def:ts-api.core]
export type PipelineValue = InputSingle | InputSingle[];

// [spec:drt:def:ts-api.core]
// [spec:drt:req:ts-api.core.registry]
export class Command {
  type: "command" = "command";
  module: string;
  command: string;
  input: PipelineValue;
  returns: string;
  config?: string;
  args?: { [key: string]: Arg };
  kind?: string;

  // [spec:drt:req:ts-api.core.registry]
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
export class Ref {
  type: "ref" = "ref";
  ref: string;

  // [spec:drt:def:ts-api.core.ref]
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

export function merge(...inputs: InputSingle[]): Command {
  return new Command({
    input: inputs,
    module: "std",
    command: "merge",
    returns: "unknown", // This should be inferred from context
  });
}

// [spec:drt:sem:ts-api.core.to-json]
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
