import DivvunRuntime
import Foundation
import XCTest

/// The bundles in `bindings/fixtures`: `cg3` runs a CG-3 grammar that keeps
/// only a cohort's `N` readings, and `proofing.pkt.box` holds a bundle of
/// several pipelines, of which the default one cannot load.
final class DivvunRuntimeTests: XCTestCase {
    private let input = "\"<viessu>\"\n\t\"viessu\" N\n\t\"viessu\" V\n"

    private func fixture(_ name: String) -> String {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .resolvingSymlinksInPath()
            .appendingPathComponent("../../../fixtures/\(name)")
            .standardizedFileURL
            .path
    }

    private func assertDisambiguated(_ output: String, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertTrue(output.contains("\"viessu\" N"), output, file: file, line: line)
        XCTAssertFalse(output.contains("\"viessu\" V"), output, file: file, line: line)
    }

    // [spec:drt:def:swift.bundle+2/test]
    // [spec:drt:req:swift.lifetime+2/test]
    func testAPipelineRunsFromAnUnpackedBundle() throws {
        let pipeline = try PipelineBundle.fromPath(fixture("cg3")).create()
        assertDisambiguated(try pipeline.forward(input).string)
    }

    // [spec:drt:def:swift.bundle+2/test]
    func testAPipelineRunsFromABundleArchive() throws {
        let pipeline = try PipelineBundle.fromBundle(fixture("cg3.drb")).create()
        assertDisambiguated(try pipeline.forward(input).string)
    }

    // [spec:drt:def:swift.bundle+2/test]
    func testAPipelineRunsInsideAPackagesBox() throws {
        let box = fixture("proofing.pkt.box")
        let member = "share/divvun/proofing/se.drb"
        let nouns = try PipelineBundle.fromBundle(box, member: member, pipeline: "nouns").create()
        assertDisambiguated(try nouns.forward(input).string)

        // Its default pipeline names a grammar the bundle does not have.
        XCTAssertThrowsError(try PipelineBundle.fromBundle(box, member: member)) { error in
            XCTAssertTrue("\(error)".contains("absent.cg3"), "\(error)")
        }
        XCTAssertThrowsError(try PipelineBundle.fromBundle(box, member: "share/fi.drb")) { error in
            XCTAssertTrue("\(error)".contains("share/fi.drb"), "\(error)")
        }
    }

    // [spec:drt:def:swift.bundle+2/test]
    func testAPipelineLoadsByName() throws {
        let archive = fixture("cg3.drb")
        let pipeline = try PipelineBundle.fromBundle(archive, pipeline: "disambiguate").create()
        assertDisambiguated(try pipeline.forward(input).string)
        XCTAssertThrowsError(try PipelineBundle.fromBundle(archive, pipeline: "speller")) { error in
            XCTAssertTrue("\(error)".contains("Pipeline 'speller' not found"), "\(error)")
        }
    }

    /// The speller of the fixture whose pipeline gives its input back, so
    /// that a test gives it what a speller's pipeline would give.
    private func echoingSpeller() throws -> Speller {
        try Speller(
            .fromBundle(
                fixture("proofing.pkt.box"), member: "share/divvun/proofing/se.drb", pipeline: "echo"))
    }

    // [spec:drt:def:swift.speller/test]
    func testASpellerGivesTheWordsOfAText() throws {
        let text = "Áhčči lea boazzu"
        let output = """
            [{"index": 0, "word": "Áhčči", "is_correct": true, "suggestions": []},
             {"index": 9, "word": "lea", "is_correct": true, "suggestions": []},
             {"index": 13, "word": "boazzu", "is_correct": false, "suggestions": [
                {"value": "boazu", "weight": 5.5}, {"value": "boazzut", "weight": 21}]}]
            """
        let speller = try echoingSpeller()
        let words = try speller.check(output)
        XCTAssertEqual(words.map(\.word), ["Áhčči", "lea", "boazzu"])
        XCTAssertEqual(words.map(\.isCorrect), [true, true, false])
        XCTAssertEqual(words[2].suggestions.map(\.value), ["boazu", "boazzut"])
        XCTAssertEqual(words[2].suggestions.map(\.weight), [5.5, 21])
        XCTAssertEqual(words.map { word in word.range(in: text).map { String(text[$0]) } }, words.map(\.word))
        XCTAssertNil(words[2].range(in: "Áhčči lea"))
        XCTAssertNil(words[2].range(in: "Áhčči lea bohccot"))

        XCTAssertEqual(try speller.checkLatest(output), words)
        XCTAssertEqual(try speller.check("[]"), [])
        XCTAssertThrowsError(try speller.check("{}")) { error in
            XCTAssertTrue(error is DivvunRuntimeError, "\(error)")
        }
    }

    // [spec:drt:def:swift.speller/test]
    func testTextIsCorrectWhenEveryWordIs() throws {
        func word(_ correct: Bool) -> String {
            #"{"index": 0, "word": "a", "is_correct": \#(correct), "suggestions": []}"#
        }
        let speller = try echoingSpeller()
        XCTAssertTrue(try speller.isCorrect("[\(word(true)), \(word(true))]"))
        XCTAssertFalse(try speller.isCorrect("[\(word(true)), \(word(false))]"))
        XCTAssertTrue(try speller.isCorrect("[]"))
    }

    // [spec:drt:req:swift.speller.checks/test]
    func testACancelLeavesCheckingOnlyAlone() throws {
        // Its first output comes ten seconds after the input.
        let speller = try Speller(.fromPath(fixture("trickle")))
        let outputs = Outputs()
        let ended = expectation(description: "the texts looked for suggestions of end")
        ended.expectedFulfillmentCount = 2
        Thread.detachNewThread {
            outputs.append(Result { "\(try speller.isCorrect("a"))" })
        }
        Thread.detachNewThread {
            outputs.append(Result { "\(try speller.check("a"))" })
            ended.fulfill()
        }
        Thread.sleep(forTimeInterval: 0.5)
        Thread.detachNewThread {
            outputs.append(Result { try speller.checkLatest("ab") == nil ? "replaced" : "ran" })
            ended.fulfill()
        }
        Thread.sleep(forTimeInterval: 0.5)
        speller.cancel()
        wait(for: [ended], timeout: 5)

        // The check that only checks is still running, so it gave nothing.
        XCTAssertEqual(outputs.all.count, 2)
        XCTAssertThrowsError(try outputs.all[0].get())
        XCTAssertEqual(try outputs.all[1].get(), "replaced")
    }

    // [spec:drt:def:swift.cursor-context/test]
    func testTheCursorsWordComesWithItsNeighbours() throws {
        let inside = try CursorContext(before: "Mun lean oaidnán bo", after: "azu ja guoli.")
        XCTAssertEqual(inside.current, "boazu")
        XCTAssertEqual([inside.secondBefore, inside.firstBefore], ["lean", "oaidnán"])
        XCTAssertEqual([inside.firstAfter, inside.secondAfter], ["ja", "guoli"])
        let nowhere = try CursorContext(before: "", after: "")
        XCTAssertEqual(nowhere.current, "")
        XCTAssertNil(nowhere.firstBefore)
        XCTAssertNil(nowhere.firstAfter)
    }

    // [spec:drt:def:swift.pipeline+1/test]
    func testAPipelineTakesOneInputAfterAnother() throws {
        let pipeline = try PipelineBundle.fromPath(fixture("cg3")).create()
        for _ in 0..<5 {
            assertDisambiguated(try pipeline.forward(input).string)
        }
    }

    // [spec:drt:def:swift.bundle+2/test]
    func testRunStartsThePipelineForOneInput() throws {
        let bundle = try PipelineBundle.fromPath(fixture("cg3"))
        assertDisambiguated(try bundle.run(input).string)
        assertDisambiguated(try bundle.run(input, config: ["cg": [String: Any]()]).string)
    }

    // [spec:drt:def:swift.bundle+2/test]
    func testTheConfigurationNamesCommands() throws {
        let pipeline = try PipelineBundle.fromPath(fixture("cg3")).create(config: ["cg": [String: Any]()])
        assertDisambiguated(try pipeline.forward(input).string)
    }

    // [spec:drt:req:swift.errors+1/test]
    func testNonJSONConfigurationThrows() throws {
        let bundle = try PipelineBundle.fromPath(fixture("cg3"))
        XCTAssertThrowsError(try bundle.create(config: ["cg": Date()]))
    }

    // [spec:drt:req:swift.memory+1/test]
    func testAnEmptyInputIsStillAnInput() throws {
        let pipeline = try PipelineBundle.fromPath(fixture("cg3")).create()
        XCTAssertEqual(try pipeline.forward("").string.trimmingCharacters(in: .whitespacesAndNewlines), "")
    }

    // [spec:drt:sem:swift.concurrency+1/test]
    func testThreadsForwardThroughOnePipelineAtOnce() throws {
        let pipeline = try PipelineBundle.fromPath(fixture("cg3")).create()
        let outputs = Outputs()
        let input = input
        DispatchQueue.concurrentPerform(iterations: 20) { _ in
            outputs.append(Result { try pipeline.forward(input).string })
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

    // [spec:drt:def:swift.pipeline+1/test]
    func testTheLatestInputReplacesTheOneBefore() throws {
        // Its first output comes ten seconds after the input.
        let pipeline = try PipelineBundle.fromPath(fixture("trickle")).create()
        let outputs = Outputs()
        let ended = expectation(description: "both end")
        ended.expectedFulfillmentCount = 2
        for input in ["b", "bo"] {
            Thread.detachNewThread {
                outputs.append(Result { try pipeline.forwardLatest(input)?.string ?? "nil after \(input)" })
                ended.fulfill()
            }
            Thread.sleep(forTimeInterval: 0.5)
        }
        XCTAssertEqual(try outputs.all.map { try $0.get() }, ["nil after b"])
        pipeline.cancel()
        wait(for: [ended], timeout: 5)
        XCTAssertEqual(try outputs.all.map { try $0.get() }, ["nil after b", "nil after bo"])

        let ready = try PipelineBundle.fromPath(fixture("cg3")).create()
        assertDisambiguated(try XCTUnwrap(ready.forwardLatest(input)).string)
    }

    // iOS keeps the call that lists a process's memory regions to itself.
    #if os(macOS)
    // [spec:drt:req:swift.lifetime+2/test]
    /// Loads, runs and lets go of a bundle again and again, as a keyboard
    /// does when its package is updated, and counts the maps of its file.
    func testReloadingABundleUnmapsTheOldOne() throws {
        let copy = FileManager.default.temporaryDirectory
            .appendingPathComponent("\(UUID().uuidString).pkt.box").path
        try FileManager.default.copyItem(atPath: fixture("proofing.pkt.box"), toPath: copy)
        defer { try? FileManager.default.removeItem(atPath: copy) }
        let load = {
            try PipelineBundle.fromBundle(copy, member: "share/divvun/proofing/se.drb", pipeline: "nouns")
        }

        let held = try load()
        XCTAssertGreaterThan(maps(of: copy), 0)
        for _ in 0..<20 {
            let pipeline = try load().create()
            assertDisambiguated(try pipeline.forward(input).string)
        }
        // A stopped pipeline's stages end on the runtime's own threads.
        let one = maps(of: copy, untilAtMost: 1)
        XCTAssertEqual(one, 1)
        withExtendedLifetime(held) {}
    }

    // [spec:drt:req:swift.lifetime+2/test]
    func testALastBundlesFileIsUnmapped() throws {
        let copy = FileManager.default.temporaryDirectory
            .appendingPathComponent("\(UUID().uuidString).pkt.box").path
        try FileManager.default.copyItem(atPath: fixture("proofing.pkt.box"), toPath: copy)
        defer { try? FileManager.default.removeItem(atPath: copy) }
        try autoreleasepool {
            let bundle = try PipelineBundle.fromBundle(
                copy, member: "share/divvun/proofing/se.drb", pipeline: "nouns")
            assertDisambiguated(try bundle.run(input).string)
        }
        XCTAssertEqual(maps(of: copy, untilAtMost: 0), 0)
    }

    /// How many of this process's memory regions map the file at `path`,
    /// once there are at most `limit`, or after five seconds.
    private func maps(of path: String, untilAtMost limit: Int = .max) -> Int {
        let deadline = Date(timeIntervalSinceNow: 5)
        while true {
            let count = regions(mapping: path)
            if count <= limit || Date() > deadline {
                return count
            }
            Thread.sleep(forTimeInterval: 0.05)
        }
    }

    private func regions(mapping path: String) -> Int {
        let name = (path as NSString).lastPathComponent
        var address: UInt64 = 0
        var count = 0
        var info = proc_regionwithpathinfo()
        let size = Int32(MemoryLayout<proc_regionwithpathinfo>.size)
        while proc_pidinfo(getpid(), PROC_PIDREGIONPATHINFO, address, &info, size) == size {
            let mapped = withUnsafeBytes(of: &info.prp_vip.vip_path) { bytes in
                String(decoding: bytes.prefix { $0 != 0 }, as: UTF8.self)
            }
            if mapped.hasSuffix(name) {
                count += 1
            }
            address = info.prp_prinfo.pri_address + info.prp_prinfo.pri_size
        }
        return count
    }
    #endif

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

    // [spec:drt:def:swift.bundle+2/test]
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
    // [spec:drt:def:swift.bundle+2/test]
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

    // [spec:drt:def:swift.pipeline+1/test]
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
