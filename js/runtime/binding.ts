import { Core } from "./core.ts";
import { setPackageCore } from "./package-core.ts";
import * as glue from "./pkg/divvun_runtime_wasm.js";

// [spec:drt:def:wasm.package]
/** The package's module instance. Making it loads nothing. */
export const core: Core = new Core(
  glue,
  new URL("./pkg/divvun_runtime_wasm_bg.wasm", import.meta.url),
  new URL("./pkg/divvun_runtime_wasm.js", import.meta.url),
);
setPackageCore(core);
