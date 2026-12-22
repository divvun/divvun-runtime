import { assertEquals, assertStringIncludes, assertThrows } from "jsr:@std/assert@1";
import * as path from "jsr:@std/path@1";
import { androidNotices, crateNotices, type Notice, written } from "./notices.ts";

const MIT = "Copyright (c) A. Holder\n\nPermission is hereby granted, free of charge, to any person " +
  "obtaining a copy\nof this software and associated documentation files\n";
const APACHE = "Apache License\nVersion 2.0, January 2004\n" +
  "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION\n";
const GPL = "GNU GENERAL PUBLIC LICENSE\n  Version 3, 29 June 2007\n";

/** Runs `check` with a crate from a registry that holds `files`. */
function withCrate(
  files: Record<string, string>,
  check: (crate: (name: string, license: string, repository?: string) => Notice[]) => void,
) {
  const dir = Deno.makeTempDirSync();
  try {
    for (const [name, text] of Object.entries({ "Cargo.toml": "", ...files })) {
      Deno.mkdirSync(path.dirname(path.join(dir, name)), { recursive: true });
      Deno.writeTextFileSync(path.join(dir, name), text);
    }
    check((name, license, repository = "https://example.org") =>
      crateNotices({
        name,
        version: "1.2.3",
        license,
        repository,
        source: "registry+https://example.org",
        manifest_path: path.join(dir, "Cargo.toml"),
      })
    );
  } finally {
    Deno.removeSync(dir, { recursive: true });
  }
}

// [spec:drt:req:mobile.notices/test]
function aCrateIsTakenByALicenceItHas() {
  withCrate({ "LICENSE-MIT": MIT, "LICENSE-APACHE": APACHE, "COPYING": GPL }, (crate) => {
    assertEquals(crate("a", "Apache-2.0 OR MIT"), [{
      name: "a",
      version: "1.2.3",
      url: "https://example.org",
      licence: "MIT",
      text: MIT.trim(),
    }]);
    assertEquals(crate("a", "GPL-3.0-or-later OR Apache-2.0")[0].licence, "Apache-2.0");
    assertEquals(crate("a", "GPL-3.0-or-later")[0].text, GPL.trim());
    const both = crate("a", "MIT AND Apache-2.0")[0];
    assertEquals(both.licence, "MIT AND Apache-2.0");
    assertEquals(both.text, `${MIT.trim()}\n\n\n${APACHE.trim()}`);
  });
  withCrate({ "LICENSE": APACHE, "NOTICE": "Made by A. Holder\n" }, (crate) => {
    assertEquals(crate("a", "MIT OR Apache-2.0")[0].text, `${APACHE.trim()}\n\n\nMade by A. Holder`);
  });
}

// [spec:drt:req:mobile.notices/test]
function aCrateWithoutItsTextFailsUnlessListed() {
  withCrate({ "README.md": MIT }, (crate) => {
    assertThrows(() => crate("a", "MIT OR Apache-2.0"), Error, "a 1.2.3 (MIT OR Apache-2.0) carries no text");
    assertThrows(() => crate("facet", "MIT"), Error, "carries no text");
    assertEquals(crate("facet", "MIT OR Apache-2.0")[0].licence, "Apache-2.0");
  });
}

// [spec:drt:req:mobile.notices/test]
function aNoticeNamesDivvunsOwnLicence() {
  withCrate({ "COPYING": GPL }, (crate) => {
    const [notice] = crate("cg3", "GPL-3.0-or-later", "https://github.com/divvun/cg3-rs");
    assertEquals(notice.licence, "Apache-2.0");
    assertStringIncludes(notice.text, "Divvun has a licence to use CG-3");
    assertStringIncludes(notice.text, "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION");
    assertEquals(crate("cg3", "GPL-3.0-or-later")[0].licence, "GPL-3.0-or-later");
  });
}

// [spec:drt:req:mobile.notices/test]
function whatElseACrateHoldsMustBeKnown() {
  withCrate({ "LICENSE": MIT, "vendored/c/COPYING": GPL }, (crate) => {
    assertThrows(() => crate("a", "MIT"), Error, "vendored/c/COPYING");
  });
  withCrate({ "LICENSE": MIT, "src/spin/LICENSE": MIT }, (crate) => {
    assertEquals(crate("tracing-core", "MIT").map(({ name, version }) => [name, version]), [
      ["tracing-core", "1.2.3"],
      ["spin (in tracing-core)", null],
    ]);
  });
}

// [spec:drt:req:mobile.notices/test]
function theAarsDependenciesMustBeKnown() {
  const jna = `    implementation("net.java.dev.jna:jna:5.1.2@aar")\n`;
  const names = androidNotices(jna, "28.0.1").map(({ name, version }) => [name, version]);
  assertEquals(names, [
    ["Java Native Access (JNA)", "5.1.2"],
    ["libffi (in JNA)", null],
    ["LLVM libunwind (in the Android NDK)", "28.0.1"],
  ]);
  assertThrows(() => androidNotices(`${jna}    implementation("a:b:1")\n`, "28.0.1"), Error, "a:b:1");
}

// [spec:drt:def:mobile.notices.list/test]
function noticesAreWrittenOnceEachByName() {
  const notice = (name: string, version: string | null, text = "text") => (
    { name, version, licence: "MIT", url: null, text }
  );
  const list = [notice("b", "1"), notice("A", null), notice("b", "1"), notice("b", "2")];
  assertEquals(JSON.parse(written(list)), [notice("A", null), notice("b", "1"), notice("b", "2")]);
  assertThrows(() => written([notice("a", "1", " \n")]), Error, "no licence text: a");
}

Deno.test(aCrateIsTakenByALicenceItHas);
Deno.test(aCrateWithoutItsTextFailsUnlessListed);
Deno.test(aNoticeNamesDivvunsOwnLicence);
Deno.test(whatElseACrateHoldsMustBeKnown);
Deno.test(theAarsDependenciesMustBeKnown);
Deno.test(noticesAreWrittenOnceEachByName);
