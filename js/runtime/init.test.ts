// Unit tests for the pipeline-authoring API that `divvun-runtime sync`
// writes as `.divvun-rt/mod.ts`.

import { _current, Command, merge, StringEntry } from "../../src/init.ts";

// [spec:drt:req:pipeline.merge/test]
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
