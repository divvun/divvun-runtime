import { assertEquals, assertThrows } from "jsr:@std/assert@1";
import * as path from "jsr:@std/path@1";
import { besideSwift, showingC, unalignedSegments } from "./mobile.ts";

// [spec:drt:req:mobile.android.pages/test]
function segmentsUnder16KbAreFound() {
  const headers = (alignment: string) => `
Program Headers:
  Type  Offset   VirtAddr           PhysAddr           FileSiz  MemSiz   Flg Align
  PHDR  0x000040 0x0000000000000040 0x0000000000000040 0x000268 0x000268 R   0x8
  LOAD  0x000000 0x0000000000000000 0x0000000000000000 0x0a0da4 0x0a0da4 R   0x4000
  LOAD  0x0a0da4 0x00000000000a4da4 0x00000000000a4da4 0x17103c 0x17103c R E ${alignment}
`;
  assertEquals(unalignedSegments(headers("0x4000")), []);
  assertEquals(unalignedSegments(headers("0x10000")), []);
  assertEquals(unalignedSegments(headers("0x1000")).length, 1);
  assertThrows(() => unalignedSegments("Program Headers:"));
}

// [spec:drt:req:mobile.ios.framework/test]
function exportsBesideSwiftAreFound() {
  const names = ["_$s13DivvunRuntime7SpellerC", "_DRT_Vec_drop", "_$s13DivvunRuntime7SpellerCMa", ""];
  assertEquals(besideSwift(names), ["_DRT_Vec_drop"]);
}

// [spec:drt:req:mobile.ios.framework/test]
async function whatShowsCIsFound() {
  const dir = await Deno.makeTempDir();
  try {
    const at = path.join(dir, "ios-arm64/DivvunRuntime.framework/Modules");
    await Deno.mkdir(at, { recursive: true });
    const write = (name: string, text: string) => Deno.writeTextFile(path.join(at, name), text);
    await write("arm64.swiftinterface", "import Foundation\npublic final class Speller {}\n");
    assertEquals(await showingC(dir), []);

    await write("divvun_runtime.h", "");
    await write("module.modulemap", "");
    await write("other.swiftinterface", "import CDivvunRuntime\n");
    const found = (await showingC(dir)).map((file) => path.basename(file)).sort();
    assertEquals(found, ["divvun_runtime.h", "module.modulemap", "other.swiftinterface"]);
  } finally {
    await Deno.remove(dir, { recursive: true });
  }
}

Deno.test(segmentsUnder16KbAreFound);
Deno.test(exportsBesideSwiftAreFound);
Deno.test(whatShowsCIsFound);
