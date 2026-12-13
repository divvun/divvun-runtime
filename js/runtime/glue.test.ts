// The Core the package's API reaches the module through when it is not handed
// one. No other unit test sets it, so it starts out missing here.

import { FakeGlue, glueNowhere, nowhere } from "../test/fake-glue.ts";
import { Bundle } from "./bundle.ts";
import { Core } from "./core.ts";
import { DivvunRuntimeError } from "./errors.ts";
import type { Glue } from "./glue.ts";
import { packageCore, setPackageCore } from "./package-core.ts";

function internal(f: () => unknown): boolean {
  try {
    f();
  } catch (error) {
    return error instanceof DivvunRuntimeError && error.code === "internal";
  }
  return false;
}

// [spec:drt:def:wasm.package.glue/test]
Deno.test("the package's Core is missing until it is set", () => {
  if (!internal(packageCore)) throw new Error("packageCore gave a Core before one was set");
  if (!internal(() => Bundle.load(new Uint8Array()))) throw new Error("Bundle.load reached a module");

  const glue: Glue = new FakeGlue();
  const core = new Core(glue, nowhere, glueNowhere);
  setPackageCore(core);
  if (packageCore() !== core) throw new Error("packageCore gave another Core");
});
