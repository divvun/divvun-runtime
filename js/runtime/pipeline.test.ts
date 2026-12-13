// Unit tests for bundles, pipelines and their outputs, against a fake glue,
// so they need no build.

import { emptyModule, FakeGlue, FakePipeline, glueNowhere, nowhere } from "../test/fake-glue.ts";
import { loadBundle } from "./bundle.ts";
import { Core } from "./core.ts";
import { DivvunRuntimeError } from "./errors.ts";
import type { PipelineOutput } from "./pipeline.ts";

function assert(condition: boolean, message: string): asserts condition {
  if (!condition) throw new Error(message);
}

function assertEqual(actual: unknown, expected: unknown, what: string): void {
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  assert(a === e, `${what}: expected ${e}, got ${a}`);
}

async function collect(outputs: AsyncIterable<PipelineOutput>): Promise<PipelineOutput[]> {
  const values: PipelineOutput[] = [];
  for await (const value of outputs) values.push(value);
  return values;
}

async function pipelineOver(values: FakePipeline["outputs"]) {
  const glue = new FakeGlue();
  const fake = new FakePipeline();
  fake.outputs = values;
  glue.bundle.creating = () => Promise.resolve(fake);
  const core = new Core(glue, nowhere, glueNowhere);
  await core.init(emptyModule);
  const bundle = await loadBundle(core, emptyModule);
  return { glue, fake, bundle, pipeline: await bundle.create("sentences", { cg: { trace: true } }) };
}

// [spec:drt:sem:wasm.package.forward/test]
Deno.test("a bundle lists its pipelines, and create hands the glue the name and config", async () => {
  const { glue, bundle } = await pipelineOver([]);
  assertEqual(bundle.pipelines, ["disambiguate", "sentences"], "pipelines");
  assertEqual(bundle.defaultPipeline, "disambiguate", "defaultPipeline");
  assertEqual(glue.bundle.created, [{ name: "sentences", config: '{"cg":{"trace":true}}' }], "create");
});

// [spec:drt:sem:wasm.package.forward/test]
Deno.test("inputs reach the glue as strings, bytes or JSON text", async () => {
  const { fake, pipeline } = await pipelineOver([]);
  await collect(pipeline.forward("text"));
  await collect(pipeline.forward(new Uint8Array([1, 2])));
  await collect(pipeline.forward({ a: [1, null] }));
  assertEqual(fake.inputs.map((i) => i.kind), ["string", "bytes", "json"], "kinds");
  assertEqual(fake.inputs[2]?.input, '{"a":[1,null]}', "the JSON text");
});

// [spec:drt:sem:wasm.package.forward/test]
Deno.test("outputs arrive in order as strings, bytes and parsed JSON, and free themselves at the end", async () => {
  const { fake, pipeline } = await pipelineOver([
    { type: "string", value: "Mun viessu ." },
    { type: "bytes", value: new Uint8Array([7]) },
    { type: "json", value: '{"errors":[]}' },
  ]);
  const values = await collect(pipeline.forward("x"));
  assertEqual(values[0], "Mun viessu .", "a string");
  assert(values[1] instanceof Uint8Array && values[1][0] === 7, "bytes");
  assertEqual(values[2], { errors: [] }, "JSON");
  assert(fake.lastOutput?.freed === true, "the output is freed");
});

// [spec:drt:sem:wasm.package.forward/test]
Deno.test("leaving a loop early frees the output", async () => {
  const { fake, pipeline } = await pipelineOver([
    { type: "string", value: "one" },
    { type: "string", value: "two" },
  ]);
  for await (const value of pipeline.forward("x")) {
    assertEqual(value, "one", "the first value");
    break;
  }
  assert(fake.lastOutput?.freed === true, "the output is freed");
});

// [spec:drt:sem:wasm.package.forward/test]
Deno.test("a pipeline that fails rejects with the glue's error, and frees the output", async () => {
  const { fake, pipeline } = await pipelineOver([
    { type: "string", value: "one" },
    { code: "run-failed", message: "Could not convert input to string" },
  ]);
  let error: unknown;
  const values: PipelineOutput[] = [];
  try {
    for await (const value of pipeline.forward("x")) values.push(value);
  } catch (e) {
    error = e;
  }
  assertEqual(values, ["one"], "the values before the error");
  assert(error instanceof DivvunRuntimeError && error.code === "run-failed", `${error}`);
  assert(fake.lastOutput?.freed === true, "the output is freed");
});

// [spec:drt:req:wasm.package.free+1/test]
// [spec:drt:sem:wasm.package.forward/test]
Deno.test("a freed pipeline throws freed, and an input JSON cannot hold is invalid-argument", async () => {
  const { pipeline } = await pipelineOver([]);
  let code = "";
  try {
    pipeline.forward(undefined as never);
  } catch (error) {
    code = error instanceof DivvunRuntimeError ? error.code : "";
  }
  assertEqual(code, "invalid-argument", "an undefined input");
  pipeline.free();
  pipeline.free();
  try {
    pipeline.forward("x");
    code = "";
  } catch (error) {
    code = error instanceof DivvunRuntimeError ? error.code : "";
  }
  assertEqual(code, "freed", "a freed pipeline");
});

// [spec:drt:req:wasm.package.outputs-done/test]
// [spec:drt:req:wasm.package.free+1/test]
Deno.test("an output that has ended gives done again, and one freed first throws freed", async () => {
  const { pipeline } = await pipelineOver([{ type: "string", value: "one" }]);
  const done = { done: true, value: undefined };

  const ran = pipeline.forward("x");
  await collect(ran);
  assertEqual(await ran.next(), done, "next after the values ran out");
  assertEqual(await ran.next(), done, "next once more");

  const left = pipeline.forward("x");
  for await (const _ of left) break;
  assertEqual(await left.next(), done, "next after a loop left early");

  const freedFirst = pipeline.forward("x");
  freedFirst.free();
  let code = "";
  try {
    await freedFirst.next();
  } catch (error) {
    code = error instanceof DivvunRuntimeError ? error.code : "";
  }
  assertEqual(code, "freed", "next after free");
});

// [spec:drt:req:wasm.package.outputs-done/test]
Deno.test("an output whose input failed gives done after the failure", async () => {
  const { pipeline } = await pipelineOver([{ code: "run-failed", message: "no" }]);
  const failed = pipeline.forward("x");
  let code = "";
  try {
    await failed.next();
  } catch (error) {
    code = error instanceof DivvunRuntimeError ? error.code : "";
  }
  assertEqual(code, "run-failed", "the failure");
  assertEqual(await failed.next(), { done: true, value: undefined }, "next after the failure");
});
