// Unit tests for the pipeline-authoring API that `divvun-runtime sync`
// writes as `.divvun-rt/mod.ts`.

import * as api from "../../src/init.ts";
import { _current, Command, merge, StringEntry, type ValueType } from "../../src/init.ts";

// [spec:drt:req:pipeline.entry-type/test]
Deno.test("an entry takes a string, bytes or JSON, and no path", () => {
  const types: ValueType[] = ["string", "bytes", "json"];
  // @ts-expect-error `path` is not a value type.
  const path: ValueType = "path";
  void [types, path];
  if ("PathEntry" in api) {
    throw new Error("the API exports PathEntry");
  }
  if (new StringEntry().value_type !== "string") {
    throw new Error("a StringEntry takes something other than a string");
  }
});

// [spec:drt:req:pipeline.merge+1/test]
Deno.test("merge throws while the pipeline function runs, making no command", () => {
  _current.clear();
  const entry = new StringEntry();
  const command = (name: string) =>
    new Command({ module: "example", command: name, input: entry, returns: "string" });
  const upper = command("upper");
  const reverse = command("reverse");
  const made = _current.size;

  let message = "it returned";
  try {
    merge(upper, reverse);
  } catch (error) {
    message = error instanceof Error ? error.message : String(error);
  }

  if (!message.includes("a command cannot yet take several inputs")) {
    throw new Error(`merge gave: ${message}`);
  }
  if (_current.size !== made) {
    throw new Error(`merge recorded a command: ${[..._current.keys()].join(", ")}`);
  }
  _current.clear();
});
