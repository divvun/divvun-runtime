// Builds the npm package @divvun/runtime from crates/divvun-runtime-wasm.
//
//   node js/build.mjs          the package
//   node js/build.mjs --test   the package, then a test build of it
//
// This writes js/runtime/pkg (the wasm-bindgen output) and js/runtime/dist
// (the compiled wrapper, with a copy of pkg where it imports it from). It
// needs a nightly toolchain with rust-src, the wasm32-unknown-unknown target,
// the wasm-bindgen CLI at the version the crate pins, and npx. wasm-opt is
// used when it is on PATH.
//
// The module has threads, so its memory is shared: std is rebuilt with
// atomics, which only nightly cargo can do, and the linker makes the memory
// shared and imported, and exports the symbols wasm-bindgen sets up each
// thread with. Cargo builds it into target/js, apart from the workspace's
// other wasm builds, which have no atomics.
//
// A test build turns on the crate's test-hooks feature and adds the testing
// entry module. It is written to target/js-test, never to js/, so the hooks
// cannot reach the package. It also writes the suite's fixture bundles and
// the outputs the native runtime gives for them to target/js-test/fixtures.

import { execFileSync, spawnSync } from "node:child_process";
import { cpSync, readFileSync, rmSync, statSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { assertModuleContents } from "./test/module-contents.ts";

const js = dirname(fileURLToPath(import.meta.url));
const root = dirname(js);
const packageDir = join(js, "runtime");
const crate = "divvun-runtime-wasm";
const targetDir = join(root, "target", "js");
const testBuild = join(root, "target", "js-test");

const RUSTFLAGS = [
  "-C target-feature=+atomics,+bulk-memory,+mutable-globals",
  "-C link-arg=--shared-memory",
  "-C link-arg=--import-memory",
  // The most a wasm32 memory can grow to.
  "-C link-arg=--max-memory=4294967296",
  "-C link-arg=--export=__heap_base",
  "-C link-arg=--export=__tls_base",
  "-C link-arg=--export=__tls_size",
  "-C link-arg=--export=__tls_align",
  "-C link-arg=--export=__wasm_init_tls",
].join(" ");

/** The wasm features the module uses, which wasm-opt must be told of. */
const WASM_FEATURES = [
  "--enable-threads",
  "--enable-bulk-memory",
  "--enable-mutable-globals",
  "--enable-sign-ext",
  "--enable-nontrapping-float-to-int",
  "--enable-reference-types",
  "--enable-multivalue",
];

function run(command, args, env = {}) {
  console.log(`$ ${command} ${args.join(" ")}`);
  execFileSync(command, args, { cwd: root, stdio: "inherit", env: { ...process.env, ...env } });
}

function hasCommand(command) {
  const probe = spawnSync(command, ["--version"], { stdio: "ignore" });
  return probe.error === undefined && probe.status === 0;
}

// The CLI writes glue for its own version of the wasm-bindgen ABI, so it must
// be the version the crate pins.
function assertBindgenVersion() {
  const installed = execFileSync("wasm-bindgen", ["--version"], { encoding: "utf8" }).trim().split(" ")[1];
  const manifest = readFileSync(join(root, "crates", crate, "Cargo.toml"), "utf8");
  const pinned = /^wasm-bindgen = "=([^"]+)"$/m.exec(manifest)?.[1];
  if (pinned === undefined) throw new Error(`crates/${crate}/Cargo.toml does not pin wasm-bindgen`);
  if (installed !== pinned) throw new Error(`the wasm-bindgen CLI is ${installed}; ${crate} pins ${pinned}`);
}

// A test build uses the dev profile, so it never overwrites the release module.
function cargoBuild(testHooks) {
  const profile = testHooks ? "dev" : "wasm-release";
  const features = testHooks ? ["--features", "test-hooks"] : [];
  run(
    "cargo",
    [
      "+nightly", "build", "-Z", "build-std=std,panic_abort",
      "--target", "wasm32-unknown-unknown", "--target-dir", targetDir,
      "--profile", profile, "-p", crate, ...features,
    ],
    { RUSTFLAGS },
  );
  const profileDir = testHooks ? "debug" : "wasm-release";
  return join(targetDir, "wasm32-unknown-unknown", profileDir, `${crate.replaceAll("-", "_")}.wasm`);
}

function bindgen(wasm, outDir) {
  rmSync(outDir, { recursive: true, force: true });
  run("wasm-bindgen", ["--target", "web", "--out-dir", outDir, wasm]);
  return join(outDir, `${basename(wasm, ".wasm")}_bg.wasm`);
}

// The release build never turns test-hooks on; this makes that a checked fact.
function assertNoTestHooks(pkgDir) {
  const glue = readFileSync(join(pkgDir, `${crate.replaceAll("-", "_")}.d.ts`), "utf8");
  if (glue.includes("testPanic")) throw new Error(`the release glue of ${crate} has test hooks`);
}

function tsc(project, outDir) {
  rmSync(outDir, { recursive: true, force: true });
  run("npx", ["-y", "-p", "typescript@5", "tsc", "-p", project, "--outDir", outDir]);
}

/** Builds the package and returns the size of its .wasm file in bytes. */
function buildPackage() {
  assertBindgenVersion();
  const pkgDir = join(packageDir, "pkg");
  const module = bindgen(cargoBuild(false), pkgDir);
  // Before wasm-opt, which strips the names the check reads.
  const checked = assertModuleContents(readFileSync(module));
  console.log(`module contents: none of ${checked} functions comes from a part the module must not carry`);
  if (hasCommand("wasm-opt")) run("wasm-opt", ["-Oz", ...WASM_FEATURES, module, "-o", module]);
  assertNoTestHooks(pkgDir);
  const dist = join(packageDir, "dist");
  tsc(join(packageDir, "tsconfig.json"), dist);
  cpSync(pkgDir, join(dist, "pkg"), { recursive: true });
  return statSync(module).size;
}

// tsc type-checks the testing entry against the release glue in
// js/runtime/pkg, so the release build must come first. The test hooks are
// looked up at run time, which the release glue's types do not need to know
// about.
function buildTestPackage() {
  const dist = join(testBuild, "dist");
  tsc(join(packageDir, "tsconfig.test.json"), dist);
  bindgen(cargoBuild(true), join(dist, "pkg"));
  run("cargo", ["run", "-p", crate, "--example", "js_fixtures", "--", join(testBuild, "fixtures")]);
}

// The tests import this module for its constants, so it builds only when run.
if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const bytes = buildPackage();
  if (process.argv.includes("--test")) buildTestPackage();
  console.log(`@divvun/runtime: ${bytes} bytes of WebAssembly (${(bytes / 1024 / 1024).toFixed(1)} MiB)`);
}
