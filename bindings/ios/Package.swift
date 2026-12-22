// swift-tools-version:6.2
// The package `./x build-ios` archives, beside the xcframework it builds from
// the sources of bindings/swift.
import PackageDescription

let package = Package(
    name: "DivvunRuntime",
    platforms: [.iOS(.v26)],
    products: [
        .library(name: "DivvunRuntime", targets: ["DivvunRuntime"])
    ],
    targets: [
        .binaryTarget(name: "DivvunRuntime", path: "DivvunRuntime.xcframework")
    ]
)
