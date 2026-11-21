// The package's module instance, for the API that reaches it without being
// handed one, such as `Bundle.load`. binding.ts sets it as it makes the
// instance; the unit tests set a Core over a fake glue, and never load
// binding.ts, which imports the generated glue.

import type { Core } from "./core.ts";
import { DivvunRuntimeError } from "./errors.ts";

// [spec:drt:def:wasm.package]
// [spec:drt:def:wasm.package.glue]
let core: Core | null = null;

// [spec:drt:def:wasm.package]
// [spec:drt:def:wasm.package.glue]
export function setPackageCore(value: Core): void {
  core = value;
}

// [spec:drt:def:wasm.package]
// [spec:drt:def:wasm.package.glue]
export function packageCore(): Core {
  if (core === null) throw new DivvunRuntimeError("internal", "the package's module instance is missing");
  return core;
}
