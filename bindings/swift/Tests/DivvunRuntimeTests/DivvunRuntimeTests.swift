import DivvunRuntime
import Foundation
import XCTest

/// The bundles in `bindings/fixtures`: `cg3` runs a CG-3 grammar that keeps
/// only a cohort's `N` readings.
final class DivvunRuntimeTests: XCTestCase {
    private let input = "\"<viessu>\"\n\t\"viessu\" N\n\t\"viessu\" V\n"

    private func fixture(_ name: String) -> String {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .appendingPathComponent("../../../fixtures/\(name)")
            .standardizedFileURL
            .path
    }

    private func assertDisambiguated(_ output: String, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertTrue(output.contains("\"viessu\" N"), output, file: file, line: line)
        XCTAssertFalse(output.contains("\"viessu\" V"), output, file: file, line: line)
    }

    // [spec:drt:def:swift.bundle+1/test]
    // [spec:drt:req:swift.lifetime+1/test]
    func testAPipelineRunsFromAnUnpackedBundle() throws {
        let pipeline = try PipelineBundle.fromPath(fixture("cg3")).create()
        assertDisambiguated(try pipeline.forward(input).string)
    }

    // [spec:drt:def:swift.bundle+1/test]
    func testAPipelineRunsFromABundleArchive() throws {
        let pipeline = try PipelineBundle.fromBundle(fixture("cg3.drb")).create()
        assertDisambiguated(try pipeline.forward(input).string)
    }

    // [spec:drt:def:swift.pipeline/test]
    func testAPipelineTakesOneInputAfterAnother() throws {
        let pipeline = try PipelineBundle.fromPath(fixture("cg3")).create()
        for _ in 0..<5 {
            assertDisambiguated(try pipeline.forward(input).string)
        }
    }

    // [spec:drt:def:swift.bundle+1/test]
    func testRunStartsThePipelineForOneInput() throws {
        let bundle = try PipelineBundle.fromPath(fixture("cg3"))
        assertDisambiguated(try bundle.run(input).string)
        assertDisambiguated(try bundle.run(input, config: ["cg": [String: Any]()]).string)
    }

    // [spec:drt:def:swift.bundle+1/test]
    func testTheConfigurationNamesCommands() throws {
        let pipeline = try PipelineBundle.fromPath(fixture("cg3")).create(config: ["cg": [String: Any]()])
        assertDisambiguated(try pipeline.forward(input).string)
    }

    // [spec:drt:req:swift.errors+1/test]
    func testNonJSONConfigurationThrows() throws {
        let bundle = try PipelineBundle.fromPath(fixture("cg3"))
        XCTAssertThrowsError(try bundle.create(config: ["cg": Date()]))
    }

    // [spec:drt:req:swift.memory/test]
    func testAnEmptyInputIsStillAnInput() throws {
        let pipeline = try PipelineBundle.fromPath(fixture("cg3")).create()
        XCTAssertEqual(try pipeline.forward("").string.trimmingCharacters(in: .whitespacesAndNewlines), "")
    }

    // [spec:drt:sem:swift.concurrency+1/test]
    func testThreadsForwardThroughOnePipelineAtOnce() throws {
        let pipeline = try PipelineBundle.fromPath(fixture("cg3")).create()
        let outputs = Outputs()
        DispatchQueue.concurrentPerform(iterations: 20) { _ in
            outputs.append(Result { try pipeline.forward(self.input).string })
        }
        XCTAssertEqual(outputs.all.count, 20)
        for output in outputs.all {
            assertDisambiguated(try output.get())
        }
    }

    // [spec:drt:sem:swift.concurrency+1/test]
    func testCancelEndsAForwardWaitingOnAnotherThread() throws {
        let pipeline = try PipelineBundle.fromPath(fixture("trickle")).create()
        let ended = expectation(description: "the forward ends")
        let outputs = Outputs()
        Thread.detachNewThread {
            outputs.append(Result { try pipeline.forward("input").string })
            ended.fulfill()
        }
        Thread.sleep(forTimeInterval: 0.5)
        pipeline.cancel()
        wait(for: [ended], timeout: 5)
        XCTAssertThrowsError(try outputs.all.first?.get()) { error in
            XCTAssertTrue(error is DivvunRuntimeError, "\(error)")
        }
    }

    // [spec:drt:sem:swift.concurrency+1/test]
    func testAPipelineIsReadyAfterACancel() throws {
        let pipeline = try PipelineBundle.fromPath(fixture("cg3")).create()
        pipeline.cancel()
        assertDisambiguated(try pipeline.forward(input).string)
    }

    // [spec:drt:req:swift.errors+1/test]
    func testUnloadableBundlesThrowTheRuntimesMessage() {
        XCTAssertThrowsError(try PipelineBundle.fromPath(fixture("cg3/assets"))) { error in
            XCTAssertFalse((error as? DivvunRuntimeError)?.message.isEmpty ?? true, "\(error)")
        }
        XCTAssertThrowsError(try PipelineBundle.fromBundle(fixture("absent.drb"))) { error in
            XCTAssertFalse((error as? DivvunRuntimeError)?.message.isEmpty ?? true, "\(error)")
        }
    }

    // [spec:drt:def:swift.bundle+1/test]
    func testMetadataIsReadOffTheArchive() throws {
        let archive = fixture("cg3.drb")
        XCTAssertEqual(try PipelineBundle.metadata(ofBundleAt: archive, key: "drb.type"), "grammar")
        XCTAssertEqual(try PipelineBundle.metadata(ofBundleAt: archive, key: "drb.name"), "CG-3 fixture")
        XCTAssertEqual(try PipelineBundle.metadata(ofBundleAt: archive, key: "drb.version"), "1.0.0")
        XCTAssertEqual(try PipelineBundle.metadata(ofBundleAt: archive, key: "drb.locales"), "se,nb")
        XCTAssertNil(try PipelineBundle.metadata(ofBundleAt: archive, key: "absent"))
        XCTAssertEqual(
            try PipelineBundle.metadataKeys(ofBundleAt: archive).sorted(),
            ["drb.locales", "drb.name", "drb.type", "drb.version"]
        )
        XCTAssertThrowsError(try PipelineBundle.metadataKeys(ofBundleAt: archive + ".absent"))
    }

    // [spec:drt:req:swift.errors+1/test]
    // [spec:drt:def:swift.bundle+1/test]
    func testMissingCheckerOrSpellerIsReported() throws {
        let bundle = try PipelineBundle.fromPath(fixture("cg3"))
        XCTAssertThrowsError(try bundle.messageLocales()) { error in
            XCTAssertTrue("\(error)".contains("suggest"), "\(error)")
        }
        XCTAssertThrowsError(try bundle.errorPreferences(locales: ["se", "en"])) { error in
            XCTAssertTrue("\(error)".contains("suggest"), "\(error)")
        }
        XCTAssertThrowsError(try bundle.isCorrect("viessu")) { error in
            XCTAssertTrue("\(error)".contains("cgspell"), "\(error)")
        }
    }

    // [spec:drt:req:swift.names/test]
    /// Names every public type unqualified beside Foundation's `Bundle`, so
    /// it compiles only while none of them shares a Foundation type's name.
    func testTypesNeedNoQualifyingBesideFoundation() throws {
        XCTAssertTrue(Bundle.self == Foundation.Bundle.self)
        let bundle: PipelineBundle = try .fromPath(fixture("cg3"))
        let pipeline: PipelineHandle = try bundle.create()
        let response: PipelineResponse = try pipeline.forward(input)
        assertDisambiguated(response.string)
        XCTAssertThrowsError(try PipelineBundle.fromBundle(fixture("absent.drb"))) { error in
            XCTAssertTrue(error is DivvunRuntimeError, "\(error)")
        }
    }

    // [spec:drt:def:swift.pipeline/test]
    func testAnOutputReadsAsJSON() throws {
        struct Output: Decodable, Equatable {
            let a: [Int]
        }
        let response = PipelineResponse(data: Data("{\"a\": [1, 2]}".utf8))
        XCTAssertEqual(try response.decode(Output.self), Output(a: [1, 2]))
        XCTAssertEqual((try response.json() as? [String: Any])?["a"] as? [Int], [1, 2])
        XCTAssertThrowsError(try PipelineResponse(data: Data("x".utf8)).json())
    }
}

/// Results collected from several threads.
private final class Outputs: @unchecked Sendable {
    private let lock = NSLock()
    private var results: [Result<String, Error>] = []

    func append(_ result: Result<String, Error>) {
        lock.lock()
        results.append(result)
        lock.unlock()
    }

    var all: [Result<String, Error>] {
        lock.lock()
        defer { lock.unlock() }
        return results
    }
}
