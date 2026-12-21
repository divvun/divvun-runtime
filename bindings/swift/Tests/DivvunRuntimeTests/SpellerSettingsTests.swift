@testable import DivvunRuntime
import XCTest

final class SpellerSettingsTests: XCTestCase {
    // [spec:drt:req:swift.speller.budget/test]
    func testEverySearchOfASpellerIsLimited() throws {
        XCTAssertEqual(Speller.defaultSearchBudget, 30_000)
        let config = Speller.config(.incorrect, 50_000)
        XCTAssertEqual(Array(config.keys), ["speller"])
        let settings = try XCTUnwrap(config["speller"] as? [String: Any])
        XCTAssertEqual(settings.count, 3)
        XCTAssertEqual(settings["suggestions"] as? String, "incorrect")
        XCTAssertEqual(settings["search_budget"] as? Int, 50_000)
        XCTAssertEqual(settings["max_concurrent_searches"] as? Int, 1)
    }
}
