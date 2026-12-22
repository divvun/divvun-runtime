import Foundation
import XCTest

/// The binding's public interface, read from its sources.
final class InterfaceTests: XCTestCase {
    private let package = URL(fileURLWithPath: #filePath)
        .resolvingSymlinksInPath()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()

    private func read(_ path: String) throws -> String {
        try String(contentsOf: package.appendingPathComponent(path), encoding: .utf8)
    }

    /// Each source of the DivvunRuntime target, by file name.
    private func sources() throws -> [String: String] {
        let dir = package.appendingPathComponent("Sources/DivvunRuntime")
        let names = try FileManager.default.contentsOfDirectory(atPath: dir.path)
        var sources: [String: String] = [:]
        for name in names where name.hasSuffix(".swift") {
            sources[name] = try read("Sources/DivvunRuntime/\(name)")
        }
        return sources
    }

    private func matches(_ pattern: String, in text: String) -> [String] {
        let regex = try! NSRegularExpression(pattern: pattern, options: [.anchorsMatchLines])
        let range = NSRange(text.startIndex..., in: text)
        return regex.matches(in: text, range: range).map {
            String(text[Range($0.range(at: $0.numberOfRanges - 1), in: text)!])
        }
    }

    /// The declarations that start with `public`, comments left out.
    private func publicDeclarations(_ source: String) -> [String] {
        source.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { $0.hasPrefix("public ") }
    }

    // [spec:drt:req:swift.c-module+2/test]
    func testNoCTypeIsInThePublicInterface() throws {
        let header = try read("include/divvun_runtime.h")
        let cNames = Set(matches(#"\b(rust_\w+|\w+_t|DRT_\w+)\b"#, in: header))
        XCTAssertTrue(cNames.contains("rust_slice_t") && cNames.contains("DRT_Bundle_fromBundle"), "\(cNames)")

        for (name, source) in try sources() {
            let imports = matches(#"^(.*\bimport\b.*CDivvunRuntime.*)$"#, in: source)
            let usesC = cNames.contains { source.contains($0) }
            XCTAssertEqual(imports, usesC ? ["internal import CDivvunRuntime"] : [], name)
            for declaration in publicDeclarations(source) {
                let leaked = cNames.filter { declaration.contains($0) }
                XCTAssertTrue(leaked.isEmpty, "\(name): \(declaration) shows \(leaked)")
                for pointer in ["Unsafe", "OpaquePointer", "CDivvunRuntime"] {
                    XCTAssertFalse(declaration.contains(pointer), "\(name): \(declaration)")
                }
            }
        }
    }

    // [spec:drt:def:swift+2/test]
    func testThePackageHasSevenPublicTypes() throws {
        // Types that start a line, so none that lies inside another.
        let types = try sources().values.flatMap {
            matches(#"^public (?:final )?(?:class|struct|enum|protocol|actor) (\w+)"#, in: $0)
        }
        XCTAssertEqual(
            Set(types),
            [
                "PipelineBundle", "PipelineHandle", "PipelineResponse", "Speller", "SpelledWord",
                "CursorContext", "DivvunRuntimeError",
            ])

        let manifest = try read("Package.swift")
        for needed in [".macOS(.v10_15)", ".iOS(.v13)", "pkgConfig: \"divvun-runtime\"", "\"CDivvunRuntime\""] {
            XCTAssertTrue(manifest.contains(needed), needed)
        }
        let moduleMap = try read("Sources/CDivvunRuntime/module.modulemap")
        XCTAssertTrue(moduleMap.contains("header \"../../include/divvun_runtime.h\""), moduleMap)
        XCTAssertTrue(moduleMap.contains("link \"divvun_runtime\""), moduleMap)
    }
}
