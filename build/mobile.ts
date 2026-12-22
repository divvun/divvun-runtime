// The phone packages of the bindings, each built whole by one command:
//
// - `./x build-ios`: DivvunRuntime.xcframework, for iOS devices and the
//   simulator, beside the Package.swift that names it, and that package as the
//   archive a Swift registry takes, in target/ios;
// - `./x build-android`: the Android library (AAR), in target/android.
//
// `./x test-ios` and `./x test-android` build them and run the packages' tests
// on a simulator and on a connected device or emulator.

import { bold, cyan, dim } from "jsr:@std/fmt@1/colors";
import * as path from "jsr:@std/path@1";
import { crateVersion } from "./fieldbook.ts";
import { agreed, type Crate, cratesOf, withoutGpl } from "./licences.ts";
import { androidNotices, crateNotices, type Notice, type Package, standardNotices, written } from "./notices.ts";
import { exec, getEnvVars, getRustflags } from "./util.ts";

const root = path.join(import.meta.dirname ?? "", "..");

const IOS_MINIMUM = "26.0";
const ANDROID_MINIMUM = "26";
const ANDROID_TARGET = "aarch64-linux-android";

// The library's name, and the name of the framework and its Swift module.
const LIBRARY = "libdivvun_runtime";
const FRAMEWORK = "DivvunRuntime";
// The file of notices, in the framework and in the AAR's Java resources.
const NOTICES = "notices.json";

function mb(bytes: number): string {
  return `${(bytes / 1_000_000).toFixed(2)} MB`;
}

function size(file: string): string {
  return mb(Deno.statSync(file).size);
}

function step(what: string) {
  console.log(cyan(bold(what)));
}

/** Runs `cmd` and gives its standard output. */
async function read(cmd: string[]): Promise<string> {
  const { code, stdout } = await new Deno.Command(cmd[0], {
    args: cmd.slice(1),
    stderr: "inherit",
  }).output();
  if (code !== 0) {
    throw new Error(`${cmd.join(" ")} failed`);
  }
  return new TextDecoder().decode(stdout).trim();
}

/** Makes the directory `dir`, in target, afresh. */
async function emptied(...dir: string[]): Promise<string> {
  const at = path.join(root, "target", ...dir);
  await Deno.remove(at, { recursive: true }).catch((e) => {
    if (!(e instanceof Deno.errors.NotFound)) throw e;
  });
  await Deno.mkdir(at, { recursive: true });
  return at;
}

// [spec:drt:req:mobile.modules+1]
/**
 * The runtime's features in a phone package: the C ABI over the modules a
 * bundle's `speller` pipeline uses, which are in every build, and with
 * `grammar` those its other pipelines use.
 */
function features(grammar: boolean): string[] {
  const names = grammar ? "ffi,mod-divvun" : "ffi";
  return ["--no-default-features", "--features", names];
}

/** The crates the library built for `target` links. */
async function linkedCrates(target: string, grammar: boolean): Promise<Crate[]> {
  // Procedural macros run in the compiler, and are not linked.
  return cratesOf(await read([
    "cargo", "tree", "--locked", "-p", "divvun-runtime", ...features(grammar), "--target", target,
    "--edges", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}|{l}|{r}",
  ]));
}

// [spec:drt:req:mobile.licences+1]
/**
 * Fails if the library built for `target` links a crate that can be used only
 * under a GPL, LGPL or AGPL.
 */
async function checkLicences(target: string, grammar: boolean) {
  const crates = await linkedCrates(target, grammar);
  const refused = crates.filter(({ name, licence, repository }) =>
    !agreed(name.split(" ")[0], repository) && !withoutGpl(licence)
  ).map(({ name, licence }) => `  ${name}: ${licence || "no licence given"}`);
  if (refused.length > 0) {
    throw new Error(`linked for ${target} under a GPL, LGPL or AGPL:\n${refused.join("\n")}`);
  }
  console.log(dim(`${crates.length} crates linked for ${target}, none used under a GPL, LGPL or AGPL`));
}

// [spec:drt:req:mobile.notices]
/** The notices of what the library built for `target` links, and of `others`. */
async function notices(target: string, grammar: boolean, others: Notice[] = []): Promise<string> {
  const { packages }: { packages: Package[] } = JSON.parse(
    await read(["cargo", "metadata", "--locked", "--format-version", "1"]),
  );
  const crates = (await linkedCrates(target, grammar)).flatMap((crate) => {
    const [name, version] = crate.name.split(" ");
    const found = packages.filter((p) => p.name === name && `v${p.version}` === version);
    if (found.length !== 1) throw new Error(`${found.length} packages are ${crate.name}`);
    return crateNotices(found[0]);
  });
  const sysroot = path.dirname(path.dirname(await read(["rustup", "which", "rustc"])));
  const version = (await read(["cargo", "--version"])).split(" ")[1];
  return written([...crates, ...standardNotices(sysroot, target, version), ...others]);
}

function cargoEnv(target: string): Record<string, string> {
  const env = getEnvVars(target);
  const rustflags = getRustflags(target);
  if (rustflags) env.RUSTFLAGS = rustflags;
  return env;
}

/** One platform of the xcframework. */
interface Slice {
  target: string;
  sdk: "iphoneos" | "iphonesimulator";
  /** The triple Swift compiles for. */
  triple: string;
  /** The name Swift looks a module's interface up by. */
  module: string;
}

const SLICES: Slice[] = [
  {
    target: "aarch64-apple-ios",
    sdk: "iphoneos",
    triple: `arm64-apple-ios${IOS_MINIMUM}`,
    module: "arm64-apple-ios",
  },
  {
    target: "aarch64-apple-ios-sim",
    sdk: "iphonesimulator",
    triple: `arm64-apple-ios${IOS_MINIMUM}-simulator`,
    module: "arm64-apple-ios-simulator",
  },
];

function infoPlist(slice: Slice, version: string): string {
  const platform = slice.sdk === "iphoneos" ? "iPhoneOS" : "iPhoneSimulator";
  const strings = {
    CFBundleDevelopmentRegion: "en",
    CFBundleExecutable: FRAMEWORK,
    CFBundleIdentifier: "no.divvun.runtime",
    CFBundleInfoDictionaryVersion: "6.0",
    CFBundleName: FRAMEWORK,
    CFBundlePackageType: "FMWK",
    CFBundleShortVersionString: version,
    CFBundleVersion: version,
    MinimumOSVersion: IOS_MINIMUM,
  };
  const entries = Object.entries(strings)
    .map(([key, value]) => `\t<key>${key}</key>\n\t<string>${value}</string>\n`)
    .join("");
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
${entries}\t<key>CFBundleSupportedPlatforms</key>
\t<array>
\t\t<string>${platform}</string>
\t</array>
</dict>
</plist>
`;
}

// [spec:drt:def:mobile.ios+1]
// [spec:drt:req:mobile.ios.framework]
/**
 * Builds the framework for `slice` in `dir`: the runtime's static library and
 * the Swift sources of bindings/swift and bindings/ios, linked into one dynamic
 * library that exports the Swift module alone. Its symbols go beside it.
 */
async function framework(slice: Slice, dir: string, version: string, grammar: boolean) {
  step(`${FRAMEWORK}.framework for ${slice.target}`);
  // Before the library, which takes minutes to build.
  const listed = await notices(slice.target, grammar);
  await exec([
    "cargo", "rustc", "-p", "divvun-runtime", "--lib", "--profile", "phone", "--locked",
    "--target", slice.target, "--crate-type", "staticlib", ...features(grammar),
  ], { ...cargoEnv(slice.target), IPHONEOS_DEPLOYMENT_TARGET: IOS_MINIMUM });

  // The linker is given a directory with the static library alone in it.
  const libs = path.join(dir, "lib");
  const at = path.join(dir, `${FRAMEWORK}.framework`);
  const modules = path.join(at, "Modules", `${FRAMEWORK}.swiftmodule`);
  await Deno.mkdir(libs, { recursive: true });
  await Deno.mkdir(modules, { recursive: true });
  await Deno.copyFile(
    path.join(root, "target", slice.target, "phone", `${LIBRARY}.a`),
    path.join(libs, `${LIBRARY}.a`),
  );

  const swift = path.join(root, "bindings/swift/Sources");
  const sources: string[] = [];
  for (const from of [path.join(swift, FRAMEWORK), path.join(root, "bindings/ios/Sources")]) {
    for await (const entry of Deno.readDir(from)) {
      if (entry.name.endsWith(".swift")) sources.push(path.join(from, entry.name));
    }
  }
  // Linked beside the framework, not in it, since the compiler puts the
  // library's .dSYM next to it.
  const linked = path.join(dir, FRAMEWORK);
  const interfaces = path.join(modules, slice.module);
  const linker = [
    "-install_name", `@rpath/${FRAMEWORK}.framework/${FRAMEWORK}`,
    "-dead_strip",
    // Swift's names for what is in the module. The C ABI, and whatever Rust
    // and C symbols the static library has, stay inside.
    "-exported_symbol", `_$s${FRAMEWORK.length}${FRAMEWORK}*`,
  ].flatMap((arg) => ["-Xlinker", arg]);
  await exec([
    "xcrun", "--sdk", slice.sdk, "swiftc", "-target", slice.triple,
    "-module-name", FRAMEWORK, "-swift-version", "6", "-O", "-whole-module-optimization",
    "-parse-as-library", "-emit-library", "-application-extension",
    "-enable-library-evolution", "-emit-module",
    "-emit-module-path", `${interfaces}.swiftmodule`,
    "-emit-module-interface-path", `${interfaces}.swiftinterface`,
    "-I", path.join(swift, "CDivvunRuntime"), "-L", libs, ...linker,
    "-g", "-o", linked, ...sources.sort(),
  ]);
  // Only the compiler that wrote these reads them; any reads the interface.
  for (const extension of ["swiftmodule", "swiftsourceinfo", "private.swiftinterface", "abi.json"]) {
    await exec(["rm", "-f", `${interfaces}.${extension}`]);
  }

  await Deno.writeTextFile(path.join(at, "Info.plist"), infoPlist(slice, version));
  await Deno.copyFile(
    path.join(root, "bindings/ios/PrivacyInfo.xcprivacy"),
    path.join(at, "PrivacyInfo.xcprivacy"),
  );
  const exported = besideSwift((await read(["xcrun", "nm", "-gUj", linked])).split("\n"));
  if (exported.length > 0) {
    throw new Error(`the framework exports more than Swift: ${exported.slice(0, 5).join(", ")}`);
  }
  await Deno.writeTextFile(path.join(at, NOTICES), listed);
  await exec(["xcrun", "strip", "-x", "-S", linked, "-o", path.join(at, FRAMEWORK)]);
  await exec(["codesign", "--force", "--sign", "-", at]);
}

// [spec:drt:req:mobile.ios.framework]
/** Those of the symbols a library exports, `names`, that are not the Swift module's. */
export function besideSwift(names: string[]): string[] {
  const prefix = `_$s${FRAMEWORK.length}${FRAMEWORK}`;
  return names.filter((name) => name && !name.startsWith(prefix));
}

// [spec:drt:req:mobile.ios.framework]
/**
 * What in the package at `packaged` shows C to whoever depends on it: its
 * headers and module maps, and its module interfaces that name the C module.
 */
export async function showingC(packaged: string): Promise<string[]> {
  const found: string[] = [];
  for await (const entry of Deno.readDir(packaged)) {
    const at = path.join(packaged, entry.name);
    if (entry.isDirectory) {
      found.push(...await showingC(at));
    } else if (/\.(h|modulemap)$/.test(entry.name)) {
      found.push(at);
    } else if (entry.name.endsWith(".swiftinterface")) {
      const text = await Deno.readTextFile(at);
      if (/\bCDivvunRuntime\b|\bDRT_/.test(text)) found.push(at);
    }
  }
  return found;
}

// [spec:drt:def:mobile.ios+1]
export async function buildIos(grammar: boolean): Promise<string> {
  if (Deno.build.os !== "darwin") {
    throw new Error("the iOS package is built on macOS, with Xcode");
  }
  Deno.chdir(root);
  for (const slice of SLICES) await checkLicences(slice.target, grammar);
  const version = crateVersion();
  const out = await emptied("ios");
  const frameworks: string[] = [];
  for (const slice of SLICES) {
    const dir = path.join(out, slice.target);
    await framework(slice, dir, version, grammar);
    frameworks.push("-framework", path.join(dir, `${FRAMEWORK}.framework`));
  }

  step(`${FRAMEWORK} ${version}, the Swift package`);
  // The archive's one directory is named for the package.
  const packaged = path.join(out, FRAMEWORK);
  await Deno.mkdir(packaged);
  await exec([
    "xcodebuild", "-create-xcframework", ...frameworks,
    "-output", path.join(packaged, `${FRAMEWORK}.xcframework`),
  ]);
  for (const file of ["bindings/ios/Package.swift", "bindings/ios/README.md", "LICENSE-APACHE", "LICENSE-MIT"]) {
    await Deno.copyFile(path.join(root, file), path.join(packaged, path.basename(file)));
  }
  const c = await showingC(packaged);
  if (c.length > 0) {
    throw new Error(`the Swift package shows C:\n${c.join("\n")}`);
  }
  const archive = path.join(out, `${FRAMEWORK}-${version}.zip`);
  await exec([
    "swift", "package", "--package-path", packaged, "--scratch-path", path.join(out, "archiving"),
    "archive-source", "--output", archive,
  ]);

  const device = path.join(out, SLICES[0].target, `${FRAMEWORK}.framework`, FRAMEWORK);
  console.log(`${packaged}\n${archive}`);
  console.log(dim(`the framework adds ${size(device)} to an app; the archive is ${size(archive)}`));
  return packaged;
}

/** The simulator to test on: the first iPhone with iOS `major`. */
async function simulator(major: string): Promise<string> {
  const listed = JSON.parse(await read(["xcrun", "simctl", "list", "devices", "available", "-j"]));
  for (const [runtime, devices] of Object.entries(listed.devices)) {
    if (!runtime.includes(`iOS-${major}-`)) continue;
    for (const { name, udid } of devices as { name: string; udid: string }[]) {
      if (name.startsWith("iPhone")) return udid;
    }
  }
  throw new Error(`no iPhone simulator with iOS ${major}`);
}

// [spec:drt:def:mobile.ios+1/test]
export async function testIos(grammar: boolean, udid?: string) {
  const packaged = await buildIos(grammar);
  const id = udid ?? await simulator(IOS_MINIMUM.split(".")[0]);
  step(`Testing the package on the simulator ${id}`);
  // A package of its own that depends on the built one, as an app does.
  const dir = await emptied("ios", "tests");
  await Deno.writeTextFile(
    path.join(dir, "Package.swift"),
    `// swift-tools-version:6.2
import PackageDescription

let package = Package(
    name: "PhoneTests",
    platforms: [.iOS(.v26)],
    dependencies: [.package(path: ${JSON.stringify(packaged)})],
    targets: [
        .testTarget(
            name: "PhoneTests",
            dependencies: [.product(name: "${FRAMEWORK}", package: "${FRAMEWORK}")],
            resources: [.copy("fixtures")])
    ]
)
`,
  );
  const tests = path.join(dir, "Tests/PhoneTests");
  await exec(["mkdir", "-p", tests]);
  await exec(["cp", "-R", "bindings/ios/Tests/PhoneTests.swift", tests]);
  await exec(["cp", "-R", "bindings/fixtures", path.join(tests, "fixtures")]);
  Deno.chdir(dir);
  await exec([
    "xcodebuild", "test", "-scheme", "PhoneTests-Package", "-quiet",
    "-destination", `platform=iOS Simulator,id=${id}`,
    "-derivedDataPath", path.join(dir, "derived"),
  ]);
  Deno.chdir(root);
  console.log("The package passes its tests on the simulator");
}

/** The newest NDK of the Android SDK, unless ANDROID_NDK_HOME names one. */
function ndk(): string {
  const named = Deno.env.get("ANDROID_NDK_HOME");
  if (named) return named;
  const sdk = Deno.env.get("ANDROID_HOME");
  if (!sdk) throw new Error("ANDROID_HOME is not set to an Android SDK");
  const versions = [...Deno.readDirSync(path.join(sdk, "ndk"))].map((entry) => entry.name)
    .filter((name) => /^\d/.test(name))
    .sort((a, b) => a.localeCompare(b, "en", { numeric: true }));
  if (versions.length === 0) throw new Error(`${sdk} has no NDK`);
  return path.join(sdk, "ndk", versions[versions.length - 1]);
}

// [spec:drt:req:mobile.android.pages]
/**
 * The segments a library loads that are aligned to less than 16 KB, from its
 * program headers as `readelf -lW` prints them. Phones with 16 KB pages need
 * that alignment, and Google Play requires it. Throws if there are no
 * segments, which is no library.
 */
export function unalignedSegments(headers: string): string[] {
  const segments = headers.split("\n").filter((line) => line.trim().startsWith("LOAD"));
  if (segments.length === 0) {
    throw new Error(`no segment is loaded:\n${headers}`);
  }
  return segments.filter((line) => Number(line.trim().split(/\s+/).at(-1)) < 0x4000);
}

// [spec:drt:def:mobile.android+1]
// [spec:drt:req:mobile.android.pages]
/** Builds the native library, then runs `tasks` of the Android project. */
async function android(grammar: boolean, tasks: string[]): Promise<string> {
  Deno.chdir(root);
  await checkLicences(ANDROID_TARGET, grammar);
  const out = await emptied("android");
  const home = ndk();
  const resources = path.join(out, "resources/no/divvun/runtime");
  await Deno.mkdir(resources, { recursive: true });
  const gradle = await Deno.readTextFile(path.join(root, "bindings/android/build.gradle.kts"));
  const revision = /^Pkg\.Revision = (.+)$/m.exec(
    await Deno.readTextFile(path.join(home, "source.properties")),
  );
  if (!revision) throw new Error(`${home} does not say its version`);
  await Deno.writeTextFile(
    path.join(resources, NOTICES),
    await notices(ANDROID_TARGET, grammar, androidNotices(gradle, revision[1])),
  );

  step(`${LIBRARY}.so for ${ANDROID_TARGET}`);
  await exec([
    "cargo", "ndk", "-t", "arm64-v8a", "-P", ANDROID_MINIMUM, "rustc",
    "-p", "divvun-runtime", "--lib", "--profile", "phone", "--locked",
    "--crate-type", "cdylib", ...features(grammar),
  ], { ...cargoEnv(ANDROID_TARGET), ANDROID_NDK_HOME: home });

  const [host] = [...Deno.readDirSync(path.join(home, "toolchains/llvm/prebuilt"))];
  const tools = path.join(home, "toolchains/llvm/prebuilt", host.name, "bin");
  const built = path.join(root, "target", ANDROID_TARGET, "phone", `${LIBRARY}.so`);
  const unaligned = unalignedSegments(await read([path.join(tools, "llvm-readelf"), "-lW", built]));
  if (unaligned.length > 0) {
    throw new Error(`${built} is not aligned to 16 KB pages:\n${unaligned.join("\n")}`);
  }
  // The one with its symbols is kept for reading crash reports.
  const symbols = path.join(out, "symbols/arm64-v8a");
  const libs = path.join(out, "jniLibs/arm64-v8a");
  await Deno.mkdir(symbols, { recursive: true });
  await Deno.mkdir(libs, { recursive: true });
  await Deno.copyFile(built, path.join(symbols, `${LIBRARY}.so`));
  await exec([
    path.join(tools, "llvm-strip"), "--strip-unneeded", built,
    "-o", path.join(libs, `${LIBRARY}.so`),
  ]);

  step("The Android library");
  await exec([gradlew(), "-p", "bindings/android", "-q", ...tasks]);
  const aar = path.join(out, `divvun-runtime-android-${crateVersion()}.aar`);
  await Deno.copyFile(
    path.join(root, "bindings/android/build/outputs/aar/divvun-runtime-android-release.aar"),
    aar,
  );
  console.log(aar);
  const library = path.join(libs, `${LIBRARY}.so`);
  console.log(dim(`its native library is ${size(library)}; the AAR is ${size(aar)}`));
  return aar;
}

/** The desktop package's Gradle wrapper, which both Java projects build with. */
function gradlew(): string {
  const script = Deno.build.os === "windows" ? "gradlew.bat" : "gradlew";
  return path.join(root, "bindings/java", script);
}

export async function buildAndroid(grammar: boolean) {
  await android(grammar, ["lintRelease", "assembleRelease"]);
}

// [spec:drt:def:mobile.android+1/test]
export async function testAndroid(grammar: boolean) {
  await android(grammar, ["lintRelease", "assembleRelease", "connectedDebugAndroidTest"]);
}
