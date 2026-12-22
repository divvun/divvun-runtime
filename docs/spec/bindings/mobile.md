# Phone packages

The packages an iOS or an Android app takes the runtime from: the Swift and
the Java binding, each with the native library built in, so that nobody who
uses one sees C.

> [spec:drt:def:mobile.ios]
> The iOS package is the Swift package `DivvunRuntime`, for iOS 26 and later:
> a `Package.swift` with one product and one target, `DivvunRuntime`, a binary
> target over `DivvunRuntime.xcframework`. The xcframework holds a dynamic
> framework for devices and one for the simulator, both arm64, each built from
> the sources of `bindings/swift` and the runtime's static library, so its API
> is that binding's. `./x build-ios` builds the whole of it in
> `target/ios/DivvunRuntime`, and archives it as
> `target/ios/DivvunRuntime-<version>.zip`, laid out as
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

> [spec:drt:def:mobile.android]
> The Android package is the AAR `no.divvun:divvun-runtime-android`, for API
> level 26 and later, arm64-v8a alone: the classes of the Java binding
> (`bindings/java/src/main/java`), a `Json` of its own (`java.json`), the
> native library, and the rules R8 needs to shrink an app that uses them. Its
> one dependency is JNA's AAR. `./x build-android` builds the native library
> and then, with the Gradle project `bindings/android`, the AAR, as
> `target/android/divvun-runtime-android-<version>.aar`, with the crate's
> version. The native library with its symbols stays in
> `target/android/symbols`. `./x test-android` builds the package and runs its
> tests on the connected device or emulator.

> [spec:drt:req:mobile.android.pages]
> Every segment the Android native library loads MUST be aligned to 16 KB or
> more, and the build MUST fail when one is not: Android runs a library
> aligned to less in a slower mode, or not at all, on a phone with 16 KB pages.

> [spec:drt:req:mobile.modules]
> Unless it is asked for more, a phone package MUST hold only the modules that
> are in every build of the runtime, `spell` among them, so that it runs a
> proofing bundle's `speller` pipeline and carries neither the grammar
> checker's code nor its licence, the GPL. `--grammar`, given to any of the
> four commands, adds `mod-divvun`, and with it `mod-cg3` and `mod-hfst`.
> Loading a pipeline that needs a module the package does not hold fails, as
> `bundle.load` says.

> [spec:drt:req:mobile.licences]
> `./x build-ios` and `./x build-android`, and so the commands that test what
> they build, MUST fail, naming each crate and its licence, when the native
> library links a crate that can be used only under a GPL, LGPL or AGPL, or
> that gives no licence. A crate that offers another licence beside one of
> those, as `Apache-2.0 OR GPL-2.0-only` does, is not refused. Procedural
> macros and build scripts are not linked, and are not looked at. With
> `--grammar`, whose modules are such crates, the commands MUST name them and
> go on.
