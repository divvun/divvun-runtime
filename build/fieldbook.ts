// The producers fieldbook.styx runs, one per package of the documentation
// site. Each writes a Fieldbook bundle to `out`, after what has to happen
// first: removing the bundle an earlier build left, since every producer
// refuses an `out` that is not empty, and building what the producer reads.
//
// The producers are Fieldbook's (`fieldbook-rust`, `fieldbook-swift`,
// `fieldbook-jvm`, `fieldbook-typescript`), found on PATH.

import { bold, cyan } from "jsr:@std/fmt@1/colors";
import * as path from "jsr:@std/path@1";
import { exec } from "./util.ts";

export const PRODUCERS = ["rust", "swift", "jvm", "wasm", "pipeline"] as const;
export type Producer = typeof PRODUCERS[number];

const root = path.join(import.meta.dirname ?? "", "..");

/** The version of the divvun-runtime crate, which the bindings share. */
function crateVersion(): string {
  const manifest = Deno.readTextFileSync(path.join(root, "Cargo.toml"));
  const pkg = manifest.split("[package]")[1]?.split("\n[")[0] ?? "";
  const version = /^version\s*=\s*"([^"]+)"/m.exec(pkg)?.[1];
  if (!version) {
    throw new Error("Cargo.toml has no [package] version");
  }
  return version;
}

function exists(file: string): boolean {
  try {
    Deno.statSync(file);
    return true;
  } catch (e) {
    if (e instanceof Deno.errors.NotFound) return false;
    throw e;
  }
}

/**
 * Removes the bundle directory `out` before a producer writes it again. It
 * must lie inside the repository's target directory, so that a mistyped
 * path cannot remove anything else.
 */
function clear(out: string) {
  const target = path.join(root, "target") + path.SEPARATOR;
  if (!path.resolve(out).startsWith(target)) {
    throw new Error(`a bundle directory must be inside ${target}, not ${out}`);
  }
  Deno.removeSync(out, { recursive: true });
}

export async function produce(producer: Producer, out: string, locale: string) {
  console.log(cyan(bold("Producing")) + ` the ${bold(producer)} bundle in ${out}`);
  out = path.resolve(out);
  Deno.chdir(root);
  if (exists(out)) {
    clear(out);
  }
  const common = ["--out", out, "--locale", locale];

  switch (producer) {
    case "rust":
      // The path and workspace packages only: cg3 and hfst are git
      // dependencies, and documenting every dependency takes long.
      await exec([
        "fieldbook-rust", "produce", "--crate", ".",
        "--document-dependencies", "local", ...common,
      ]);
      break;
    case "swift":
      await exec([
        "fieldbook-swift", "produce", "--package", "bindings/swift",
        "--target", "arm64-apple-macos13.0", "--version", crateVersion(), ...common,
      ]);
      break;
    case "jvm":
      await exec(["fieldbook-jvm", "produce", "--build", "bindings/java", ...common]);
      break;
    case "wasm":
      // The wrapper imports the wasm-bindgen glue, which only a build writes.
      if (!exists(path.join(root, "js/runtime/pkg/divvun_runtime_wasm.js"))) {
        await exec(["node", "js/build.mjs"]);
      }
      await exec([
        "fieldbook-typescript", "produce", "--tsconfig", "js/runtime/tsconfig.json", ...common,
      ]);
      break;
    case "pipeline": {
      const api = "target/fieldbook/pipeline-api";
      await exec(["cargo", "run", "--example", "pipeline_api", "--", api]);
      await exec([
        "fieldbook-typescript", "produce", "--tsconfig", `${api}/tsconfig.json`, ...common,
      ]);
      break;
    }
  }
}
