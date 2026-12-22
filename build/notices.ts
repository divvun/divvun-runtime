// The notices a phone package carries: everything linked into it, with the
// licence it is taken by and that licence's text.

import * as path from "jsr:@std/path@1";
import { agreed, chosen, licencesIn, parsed, textId } from "./licences.ts";

const root = path.join(import.meta.dirname ?? "", "..");

/** One thing the package holds. */
export interface Notice {
  name: string;
  /** Null for a part that has none of its own. */
  version: string | null;
  /** The licence it is taken by, where it offers several. */
  licence: string;
  url: string | null;
  text: string;
}

/** A package as `cargo metadata` describes it. */
export interface Package {
  name: string;
  version: string;
  license: string | null;
  repository: string | null;
  /** Null for a package of this workspace. */
  source: string | null;
  manifest_path: string;
}

const APACHE = "publishes no licence text of its own, so it is taken by the Apache " +
  "licence it offers, whose text is the same for all and names nobody";

// [spec:drt:req:mobile.notices]
/**
 * The crates that carry no text of any licence they offer, and why the
 * package can do without. A crate that is not here fails the build.
 */
const WITHOUT_TEXT: Record<string, string> = {
  "facet": APACHE,
  "facet-core": APACHE,
  "fluent-langneg": APACHE,
  "intl_pluralrules": APACHE,
  "unic-char-property": APACHE,
  "unic-char-range": APACHE,
  "unic-common": APACHE,
  "unic-emoji-char": APACHE,
  "unic-normal": APACHE,
  "unic-segment": APACHE,
  "unic-ucd": APACHE,
  "unic-ucd-age": APACHE,
  "unic-ucd-bidi": APACHE,
  "unic-ucd-block": APACHE,
  "unic-ucd-case": APACHE,
  "unic-ucd-category": APACHE,
  "unic-ucd-common": APACHE,
  "unic-ucd-hangul": APACHE,
  "unic-ucd-ident": APACHE,
  "unic-ucd-name": APACHE,
  "unic-ucd-name_aliases": APACHE,
  "unic-ucd-normal": APACHE,
  "unic-ucd-segment": APACHE,
  "unic-ucd-version": APACHE,
};

/** What the notice of a crate Divvun has a licence of its own for says before the text. */
const AGREEMENT = "Divvun has a licence to use CG-3 and HFST, cg3-rs and hfst-rs among them, as if\n" +
  "they were under the MIT licence or the Apache licence, version 2.0. This package\n" +
  "uses them under the Apache licence.";

/** Something of another's that a crate has in it, under a licence of its own. */
interface Part {
  name: string;
  licence: string;
  url: string;
  /** Its licence's text, in the crate. */
  text: string;
  /** A file of the crate that says its version, and what to find there. */
  version?: [string, RegExp];
}

// [spec:drt:req:mobile.notices]
const PARTS: Record<string, Part[]> = {
  "lzma-sys": [{
    name: "XZ Utils (liblzma)",
    licence: "public domain",
    url: "https://tukaani.org/xz/",
    text: "xz-5.2/COPYING",
    version: [
      "xz-5.2/src/liblzma/api/lzma/version.h",
      /VERSION_MAJOR (\d+)\s[^]*?VERSION_MINOR (\d+)\s[^]*?VERSION_PATCH (\d+)\s/,
    ],
  }],
  "zstd-sys": [{
    name: "Zstandard",
    licence: "BSD-3-Clause",
    url: "https://github.com/facebook/zstd",
    text: "zstd/LICENSE",
    version: [
      "zstd/lib/zstd.h",
      /VERSION_MAJOR\s+(\d+)\s[^]*?VERSION_MINOR\s+(\d+)\s[^]*?VERSION_RELEASE\s+(\d+)\s/,
    ],
  }],
  "regex-syntax": [{
    name: "Unicode Character Database",
    licence: "Unicode-DFS-2016",
    url: "https://www.unicode.org/ucd/",
    text: "src/unicode_tables/LICENSE-UNICODE",
    version: ["src/unicode_tables/age.rs", /Unicode version: (\d+)\.(\d+)\.(\d+)/],
  }],
  "tracing-core": [{
    name: "spin (in tracing-core)",
    licence: "MIT",
    url: "https://github.com/mvdnes/spin-rs",
    text: "src/spin/LICENSE",
  }],
};

/** Licence files in a crate that are for nothing that is linked. */
const UNUSED: Record<string, string[]> = {
  // The GPLs are for the xz command-line tools, which are not built.
  "lzma-sys": ["xz-5.2/COPYING.GPLv2", "xz-5.2/COPYING.GPLv3", "xz-5.2/COPYING.LGPLv2.1"],
  // The GPL is the other licence Zstandard offers.
  "zstd-sys": ["zstd/COPYING"],
};

const LICENCE_FILE = /^(un)?licen[cs]e|^copying|^notice/i;

function filesIn(dir: string): string[] {
  return [...Deno.readDirSync(dir)].filter((entry) => entry.isFile && LICENCE_FILE.test(entry.name))
    .map((entry) => path.join(dir, entry.name)).sort();
}

/** The licence files in directories under `dir`. */
function filesBelow(dir: string, top = true): string[] {
  const below = [...Deno.readDirSync(dir)].filter((entry) => entry.isDirectory)
    .flatMap((entry) => filesBelow(path.join(dir, entry.name), false));
  return top ? below : [...filesIn(dir), ...below];
}

function joined(texts: string[]): string {
  return [...new Set(texts.map((text) => text.replace(/^\s*\n|\s+$/g, "")))].join("\n\n\n");
}

function apacheText(): string {
  return Deno.readTextFileSync(path.join(root, "LICENSE-APACHE"));
}

// [spec:drt:req:mobile.notices]
/**
 * The licence `licence` offers that one of `files` has the text of, and the
 * text. What offers the Apache licence may also have a NOTICE file, which goes
 * wherever that licence is used. Undefined if no file has a text.
 */
function taken(licence: string, files: string[]): { licence: string; text: string } | undefined {
  const texts = files.map((file) => ({ file, text: Deno.readTextFileSync(file) }));
  const holding = (id: string) => {
    const some = texts.filter(({ text }) => licencesIn(text).includes(textId(id)));
    // Of several, the one with the fewest other licences in it.
    return some.sort((a, b) => licencesIn(a.text).length - licencesIn(b.text).length)[0];
  };
  const ids = chosen(parsed(licence), (id) => holding(id) !== undefined);
  if (ids === undefined) return undefined;
  const notices = ids.some((id) => id.startsWith("Apache"))
    ? texts.filter(({ file }) => /^notice/i.test(path.basename(file)))
    : [];
  return {
    licence: ids.join(" AND "),
    text: joined([...ids.map((id) => holding(id)), ...notices].map(({ text }) => text)),
  };
}

/** The directories a crate's licence can lie in: its own, and those above it in its repository. */
function directories(crate: Package): string[] {
  const dirs = [path.dirname(crate.manifest_path)];
  if (crate.source?.startsWith("registry")) return dirs;
  // Cargo marks the checkout it makes of a repository with this file.
  const top = crate.source === null ? path.resolve(root) : undefined;
  while (dirs[0] !== top && !filesNamed(dirs[0], ".cargo-ok") && dirs[0] !== path.dirname(dirs[0])) {
    dirs.unshift(path.dirname(dirs[0]));
  }
  return dirs.reverse();
}

function filesNamed(dir: string, name: string): boolean {
  return [...Deno.readDirSync(dir)].some((entry) => entry.name === name);
}

// [spec:drt:req:mobile.notices]
/**
 * The notice of `crate` and one for each of its parts. Throws if there is no
 * text of its licence, or if a crate from a registry, which has nothing but
 * its own files, holds a licence file that no part accounts for.
 */
export function crateNotices(crate: Package): Notice[] {
  const { name, version, repository: url } = crate;
  const dirs = directories(crate);
  const parts = PARTS[name] ?? [];
  if (crate.source?.startsWith("registry")) {
    const known = [...parts.map((part) => part.text), ...(UNUSED[name] ?? [])];
    const unknown = filesBelow(dirs[0]).map((file) => path.relative(dirs[0], file))
      .filter((file) => !known.includes(file.replaceAll("\\", "/")));
    if (unknown.length > 0) {
      throw new Error(`${name} has something else in it: ${unknown.join(", ")}. Say what in build/notices.ts`);
    }
  }

  let own = agreed(name, url)
    ? { licence: "Apache-2.0", text: joined([AGREEMENT, apacheText()]) }
    : taken(crate.license ?? "", dirs.flatMap(filesIn));
  if (own === undefined) {
    const offers = chosen(parsed(crate.license ?? ""), (id) => id === "Apache-2.0");
    if (!(name in WITHOUT_TEXT) || offers === undefined) {
      throw new Error(`${name} ${version} (${crate.license}) carries no text of its licence`);
    }
    own = { licence: "Apache-2.0", text: joined([apacheText()]) };
  }
  return [{ name, version, url, ...own }, ...parts.map((part) => {
    const read = (file: string) => Deno.readTextFileSync(path.join(dirs[0], file));
    const found = part.version && part.version[1].exec(read(part.version[0]));
    if (part.version && !found) throw new Error(`no version of ${part.name} in ${part.version[0]}`);
    return {
      name: part.name,
      version: found ? found.slice(1).join(".") : null,
      licence: part.licence,
      url: part.url,
      text: joined([read(part.text)]),
    };
  })];
}

// The standard library's own crates, which its one notice covers, and those
// that a library does not link.
const STANDARD = new Set([
  "alloc", "core", "panic_unwind", "std", "std_detect", "sysroot", "unwind",
  "rustc_std_workspace_alloc", "rustc_std_workspace_core", "rustc_std_workspace_std",
]);
const NOT_LINKED = new Set([
  "getopts", "panic_abort", "proc_macro", "profiler_builtins", "rustc_literal_escaper", "test",
]);

// [spec:drt:req:mobile.notices]
/**
 * The notices of the Rust standard library built for `target`, in the
 * toolchain at `sysroot`: its own, and one for each crate its build of it
 * holds, whose sources and licences the component `rust-src` brings.
 */
export function standardNotices(sysroot: string, target: string, version: string): Notice[] {
  const library = path.join(sysroot, "lib/rustlib/src/rust/library");
  const vendored = path.join(library, "vendor");
  if (!filesNamed(path.join(sysroot, "lib/rustlib"), "manifest-rust-src")) {
    throw new Error("the standard library's licences come with its sources: rustup component add rust-src");
  }
  const text = joined([
    "Copyright The Rust Project Developers (see https://thanks.rust-lang.org)",
    apacheText(),
  ]);
  const notices: Notice[] = [
    { name: "Rust standard library", version, licence: "Apache-2.0", url: "https://www.rust-lang.org", text },
  ];
  const manifest = (dir: string): Notice => {
    const read = Deno.readTextFileSync(path.join(dir, "Cargo.toml"));
    const field = (name: string) => new RegExp(`^${name} = "(.*)"`, "m").exec(read)?.[1];
    const name = field("name") ?? "";
    const own = taken(field("license") ?? "", [...filesIn(dir), ...filesIn(path.dirname(dir))]);
    if (own === undefined) throw new Error(`the standard library's ${name} carries no text of its licence`);
    return { name, version: field("version") ?? null, url: field("repository") ?? null, ...own };
  };
  const built = [...Deno.readDirSync(path.join(sysroot, "lib/rustlib", target, "lib"))]
    .map((entry) => /^lib(.+)-[0-9a-f]+\.rlib$/.exec(entry.name)?.[1])
    .filter((name) => name !== undefined);
  if (built.length === 0) throw new Error(`the toolchain has no standard library for ${target}`);
  for (const name of built) {
    if (STANDARD.has(name) || NOT_LINKED.has(name)) continue;
    if (name === "compiler_builtins") {
      notices.push(manifest(path.join(library, "compiler-builtins/compiler-builtins")));
      continue;
    }
    const dirs = [...Deno.readDirSync(vendored)].map((entry) => entry.name)
      .filter((dir) => dir.replace(/-\d+\..*$/, "").replaceAll("-", "_") === name);
    if (dirs.length !== 1) throw new Error(`${dirs.length} sources of the standard library's ${name}`);
    notices.push(manifest(path.join(vendored, dirs[0])));
  }
  notices.push(manifest(path.join(library, "backtrace")));
  return notices;
}

// [spec:drt:req:mobile.notices]
/**
 * The notices of what the Android package has beside its Rust crates:
 * the libraries its Gradle project, `gradle`, depends on, and what the NDK
 * links into its native library. `ndk` is the NDK's version.
 */
export function androidNotices(gradle: string, ndk: string): Notice[] {
  const depended = [...gradle.matchAll(/^\s+(?:implementation|api)\("([^"]+)"\)/gm)].map((m) => m[1]);
  const jna = depended.map((name) => /^net\.java\.dev\.jna:jna:([\d.]+)@aar$/.exec(name)?.[1]);
  if (jna.length !== 1 || jna[0] === undefined) {
    throw new Error(`the notices know JNA alone, not ${depended.join(", ")}`);
  }
  // These two come as binaries alone, so bindings/licences has their texts:
  // libffi's from JNA 5.19.1's sources, libunwind's from LLVM 19.1.0's.
  const held = (file: string) => joined([Deno.readTextFileSync(path.join(root, "bindings/licences", file))]);
  return [
    {
      name: "Java Native Access (JNA)",
      version: jna[0],
      licence: "Apache-2.0",
      url: "https://github.com/java-native-access/jna",
      text: joined([apacheText()]),
    },
    {
      name: "libffi (in JNA)",
      version: null,
      licence: "MIT",
      url: "https://github.com/libffi/libffi",
      text: held("libffi.txt"),
    },
    {
      name: "LLVM libunwind (in the Android NDK)",
      version: ndk,
      licence: "Apache-2.0 WITH LLVM-exception",
      url: "https://github.com/llvm/llvm-project/tree/main/libunwind",
      text: held("libunwind.txt"),
    },
  ];
}

// [spec:drt:def:mobile.notices.list]
/** `notices` as the package holds them: each once, by name, as JSON. */
export function written(notices: Notice[]): string {
  const each = new Map(notices.map((notice) => [`${notice.name.toLowerCase()} ${notice.version}`, notice]));
  const sorted = [...each.entries()].sort(([a], [b]) => a < b ? -1 : 1).map(([, notice]) => notice);
  const empty = sorted.filter((notice) => notice.text.trim() === "");
  if (empty.length > 0) throw new Error(`no licence text: ${empty.map(({ name }) => name).join(", ")}`);
  return JSON.stringify(
    sorted.map(({ name, version, licence, url, text }) => ({ name, version, licence, url, text })),
    null,
    1,
  );
}
