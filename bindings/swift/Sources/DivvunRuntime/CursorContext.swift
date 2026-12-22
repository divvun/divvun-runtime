// [spec:drt:req:swift.c-module+2]
internal import CDivvunRuntime
import Foundation

// [spec:drt:def:swift.cursor-context]
/// The word at the cursor in a text, and the two nearest words on each side
/// of it. Punctuation and spaces are not words.
public struct CursorContext: Decodable, Equatable, Sendable {
    /// The word the cursor is in or beside, its parts before and after the
    /// cursor joined, or an empty string if it is at no word.
    public let current: String

    /// The nearest word before ``current``.
    public let firstBefore: String?

    /// The word before ``firstBefore``.
    public let secondBefore: String?

    /// The nearest word after ``current``.
    public let firstAfter: String?

    /// The word after ``firstAfter``.
    public let secondAfter: String?

    private enum CodingKeys: String, CodingKey {
        case current
        case firstBefore = "first_before"
        case secondBefore = "second_before"
        case firstAfter = "first_after"
        case secondAfter = "second_after"
    }

    /// Finds the words at a cursor, such as from a `UITextDocumentProxy`'s
    /// `documentContextBeforeInput` and `documentContextAfterInput`.
    ///
    /// - Parameters:
    ///   - before: The text before the cursor.
    ///   - after: The text after the cursor.
    /// - Throws: ``DivvunRuntimeError`` if the runtime fails.
    public init(before: String, after: String) throws {
        let words = try withSlice(before) { before in
            try withSlice(after) { after in
                try call { error, context in take(DRT_cursorContext(before, after, error, context)) }
            }
        }
        self = try DivvunRuntime.decode(CursorContext.self, from: words)
    }
}
