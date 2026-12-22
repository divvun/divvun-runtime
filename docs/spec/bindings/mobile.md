# Phone packages

The packages an iOS or an Android app takes the runtime from: the Swift and
the Java binding, each with the native library built in, so that nobody who
uses one sees C.

> [spec:drt:def:mobile.ios+1]
> The iOS package is the Swift package `DivvunRuntime`, for iOS 26 and later: a
> `Package.swift` with one product and one target, `DivvunRuntime`, a binary
> target over `DivvunRuntime.xcframework`. The xcframework holds a dynamic
> framework for devices and one for the simulator, both arm64, each built from
> the sources of `bindings/swift` and the runtime's static library, so its API
> is that binding's, with `Notice` (`mobile.notices.list`) beside it.
> `./x build-ios` builds the whole of it in `target/ios/DivvunRuntime`, and
> archives it as `target/ios/DivvunRuntime-<version>.zip`, laid out as
> `swift package archive-source` does and named for a Swift registry, with the
> crate's version. The debug information of each framework stays beside it in
> `target/ios`, as a `.dSYM`. `./x test-ios` builds the package and runs the
> tests in `bindings/ios/Tests` on a simulator, in a package that depends on it
> as an app does.

> [spec:drt:req:mobile.ios.framework]
> The iOS package MUST hold no C header and no module map, and the module
> interface of its framework MUST NOT name one. The framework's library MUST
> export the symbols of its Swift module alone, so that its Rust and C symbols
> meet no other library's in an app that links several, and MUST use only what
> an app extension may. The framework MUST carry a privacy manifest that gives
> the reason for each API it calls that Apple asks a reason for.

> [spec:drt:def:mobile.android+1]
> The Android package is the AAR `no.divvun:divvun-runtime-android`, for API
> level 26 and later, arm64-v8a alone: the classes of the Java binding
> (`bindings/java/src/main/java`), a `Json` of its own (`java.json`), `Notice`
> (`mobile.notices.list`), the native library, and the rules R8 needs to shrink
> an app that uses them. Its one dependency is JNA's AAR. `./x build-android`
> builds the native library and then, with the Gradle project
> `bindings/android`, the AAR, as
> `target/android/divvun-runtime-android-<version>.aar`, with the crate's
> version. The native library with its symbols stays in
> `target/android/symbols`. `./x test-android` builds the package and runs its
> tests on the connected device or emulator.

> [spec:drt:req:mobile.android.pages]
> Every segment the Android native library loads MUST be aligned to 16 KB or
> more, and the build MUST fail when one is not: Android runs a library
> aligned to less in a slower mode, or not at all, on a phone with 16 KB pages.

> [spec:drt:req:mobile.modules+1]
> Unless it is asked for more, a phone package MUST hold only the modules that
> are in every build of the runtime, `spell` among them, so that it runs a
> proofing bundle's `speller` pipeline and carries none of the grammar
> checker's code. `--grammar`, given to any of the four commands, adds
> `mod-divvun`, and with it `mod-cg3` and `mod-hfst`. Loading a pipeline that
> needs a module the package does not hold fails, as `bundle.load` says.

> [spec:drt:req:mobile.licences+1]
> `./x build-ios` and `./x build-android`, and so the commands that test what
> they build, MUST fail, naming each crate and its licence, when the native
> library links a crate that can be used only under a GPL, LGPL or AGPL, or
> that gives no licence. A crate that offers another licence beside one of
> those, as `Apache-2.0 OR GPL-2.0-only` does, is not refused. Nor is one that
> Divvun has a licence of its own to use as if it were under
> `MIT OR Apache-2.0`, which `build/licences.ts` MUST list by its name and its
> repository: `cg3`, `hfst` and `hfst-openfst`, which `--grammar` adds.
> Procedural macros and build scripts are not linked, and are not looked at.

> [spec:drt:req:mobile.notices]
> `./x build-ios` and `./x build-android` MUST put in the package a notice of
> everything that is linked into its native library, or that an app takes with
> it: each crate `cargo tree` gives for the build, procedural macros left out;
> what a crate has in it under a licence of its own, xz's and Zstandard's C
> code among it; the Rust standard library, and each crate the toolchain's
> build of it holds; and, for Android, each library the AAR depends on, what
> that has in it, and what the NDK links. A notice gives the thing's name,
> version, licence, address and the licence's text. Where a licence is a
> choice, the notice MUST name the one the package takes it by, which is never
> a GPL while another is offered. The text MUST be the one the thing itself
> carries, and the build MUST fail for one that carries none, or that has a
> licence file nothing accounts for, unless `build/notices.ts` lists it with
> the reason it can do without. The notice of a crate that Divvun has a licence
> of its own for (`mobile.licences`) MUST give that licence, and say so before
> its text.

> [spec:drt:def:mobile.notices.list]
> A package's notices are `notices.json`, at the root of the iOS framework and
> at `/no/divvun/runtime/notices.json` among the AAR's Java resources: a JSON
> array, sorted by name, of objects with the strings `name`, `licence` and
> `text`, and `version` and `url`, each a string or null. No two have the same
> name and version. `Notice.all()` reads them, in Swift as an array of
> `Notice`, a `Decodable`, `Equatable`, `Identifiable` and `Sendable` struct of
> those fields, and in Java as a list of `Notice`, with a method for each field,
> `version()` and `url()` giving an `Optional`.
