import { assertEquals, assertThrows } from "jsr:@std/assert@1";
import { cratesOf, withoutGpl } from "./licences.ts";

// [spec:drt:req:mobile.licences/test]
function onlyALicenceWithNoWayRoundTheGplIsRefused() {
  const free = [
    "MIT",
    "MIT/Apache-2.0",
    "Apache-2.0 OR GPL-2.0-only",
    "GPL-3.0 OR (MIT AND Unicode-3.0)",
    "(MIT OR Apache-2.0) AND Unicode-3.0",
    "CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception",
  ];
  const refused = [
    "GPL-3.0",
    "GPL-3.0-or-later",
    "LGPL-3.0-or-later",
    "AGPL-3.0-only",
    "MIT AND LGPL-2.1",
    "GPL-2.0-only WITH Classpath-exception-2.0",
    "(MIT OR Apache-2.0) AND GPL-3.0",
    "LGPL-2.1/GPL-3.0",
    "",
  ];
  assertEquals(free.filter((licence) => !withoutGpl(licence)), []);
  assertEquals(refused.filter(withoutGpl), []);
  assertThrows(() => withoutGpl("(MIT"));
  assertThrows(() => withoutGpl("MIT Apache-2.0"));
}

// [spec:drt:req:mobile.licences/test]
function eachCrateOfATreeIsListedOnce() {
  const tree = "zstd v1.0.0|MIT\ncffi v0.2.0 (https://github.com/x)|Apache-2.0 OR MIT\n" +
    "zstd v1.0.0|MIT (*)\nbare v1.0.0|\n";
  assertEquals(cratesOf(tree), [
    { name: "bare v1.0.0", licence: "" },
    { name: "cffi v0.2.0 (https://github.com/x)", licence: "Apache-2.0 OR MIT" },
    { name: "zstd v1.0.0", licence: "MIT" },
  ]);
}

Deno.test(onlyALicenceWithNoWayRoundTheGplIsRefused);
Deno.test(eachCrateOfATreeIsListedOnce);
