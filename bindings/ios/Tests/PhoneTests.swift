import DivvunRuntime
import XCTest

/// The package as an app uses it, on a simulator, with the bundles in
/// `bindings/fixtures`: `./x test-ios` runs these. What the binding does on
/// every platform is tested in `bindings/swift`.
final class PhoneTests: XCTestCase {
    private let member = "share/divvun/proofing/se.drb"

    private func fixture(_ name: String) -> String {
        Bundle.module.bundleURL.appendingPathComponent("fixtures/\(name)").path
    }

    private func load(_ pipeline: String?) throws -> PipelineBundle {
        try .fromBundle(fixture("proofing.pkt.box"), member: member, pipeline: pipeline)
    }

    // [spec:drt:def:mobile.ios+1/test]
    // [spec:drt:req:mobile.modules+1/test]
    func testTheSpellerInABoxSuggests() throws {
        let pipeline = try load("speller").create()
        let output = try pipeline.forward("viesu").json()
        let words = try XCTUnwrap(output as? [[String: Any]])
        XCTAssertEqual(words.first?["word"] as? String, "viesu")
        let suggestions = try XCTUnwrap(words.first?["suggestions"] as? [[String: Any]])
        XCTAssertEqual(suggestions.first?["value"] as? String, "viessu")
    }

    // [spec:drt:def:mobile.ios+1/test]
    /// The bundle's default pipeline cannot load, for want of its grammar or
    /// of the module that runs it, and nothing but naming it finds that out.
    func testOnlyTheNamedPipelineIsLoaded() throws {
        XCTAssertNoThrow(try load("speller"))
        XCTAssertThrowsError(try load(nil)) { error in
            XCTAssertTrue(error is DivvunRuntimeError, "\(error)")
        }
        XCTAssertThrowsError(try load("absent")) { error in
            XCTAssertTrue("\(error)".contains("Pipeline 'absent' not found"), "\(error)")
        }
    }

    // [spec:drt:def:mobile.ios+1/test]
    func testASpellerChecksOnTwoThreads() async throws {
        let word = #"{"index": 0, "word": "viesu", "is_correct": false, "suggestions": []}"#
        // `echo` gives its input back: what a speller's pipeline would give.
        let speller = try Speller(load("echo"), suggestions: .incorrect)
        try await withThrowingTaskGroup(of: Bool.self) { tasks in
            for _ in 0..<100 {
                tasks.addTask { try speller.check("[\(word)]").map(\.word) == ["viesu"] }
                tasks.addTask { try !speller.isCorrect("[\(word)]") }
            }
            for try await right in tasks {
                XCTAssertTrue(right)
            }
        }
    }

    // [spec:drt:def:mobile.ios+1/test]
    func testTheLatestInputReplacesTheOneBefore() async throws {
        // Its first output comes ten seconds after the input.
        let pipeline = try PipelineBundle.fromPath(fixture("trickle")).create()
        async let first = Task.detached { try pipeline.forwardLatest("b") }.value
        try await Task.sleep(for: .milliseconds(300))
        async let second = Task.detached { try pipeline.forwardLatest("bo") }.value
        let replaced = try await first
        XCTAssertNil(replaced)
        try await Task.sleep(for: .milliseconds(300))
        pipeline.cancel()
        let cancelled = try await second
        XCTAssertNil(cancelled)
    }

    // [spec:drt:def:mobile.notices.list/test]
    func testThePackageListsItsNotices() throws {
        let notices = try Notice.all()
        XCTAssertGreaterThan(notices.count, 100)
        for notice in notices {
            XCTAssertFalse(notice.text.isEmpty || notice.licence.isEmpty, notice.name)
        }
        XCTAssertEqual(Set(notices.map(\.id)).count, notices.count)
        let named = Dictionary(grouping: notices, by: \.name)
        for name in ["divvun-runtime", "Rust standard library", "XZ Utils (liblzma)", "Zstandard"] {
            XCTAssertNotNil(named[name]?.first?.version, name)
        }
        XCTAssertEqual(named["Zstandard"]?.first?.licence, "BSD-3-Clause")
        XCTAssertNil(named["Java Native Access (JNA)"])
    }

    // [spec:drt:def:mobile.ios+1/test]
    func testTheWordAtTheCursor() throws {
        let words = try CursorContext(before: "Mun lean oaidnán bo", after: "azu ja guoli.")
        XCTAssertEqual(words.current, "boazu")
        XCTAssertEqual(words.firstBefore, "oaidnán")
        XCTAssertEqual(words.firstAfter, "ja")
    }
}
