import Foundation

// [spec:drt:def:swift.speller]
/// What a ``Speller`` found of one word of a text.
public struct SpelledWord: Decodable, Equatable, Sendable {
    /// Where the word starts in the text, in bytes of UTF-8.
    /// ``range(in:)`` gives its place as a range of the text.
    public let index: Int

    /// The word, in the case the text has it in.
    public let word: String

    /// Whether the speller accepts the word.
    public let isCorrect: Bool

    /// What the speller suggests in place of the word, best first. Empty for
    /// a word the speller was not asked for suggestions of.
    public let suggestions: [Suggestion]

    /// A correction the speller suggests.
    public struct Suggestion: Decodable, Equatable, Sendable {
        /// The suggested word.
        public let value: String

        /// How far the suggestion is from the word, and how rare it is:
        /// lower is better.
        public let weight: Float
    }

    private enum CodingKeys: String, CodingKey {
        case index
        case word
        case isCorrect = "is_correct"
        case suggestions
    }

    /// The word's place in the text the speller was given.
    ///
    /// - Parameter text: That text.
    /// - Returns: The word's range in it, or nil if `text` does not hold the
    ///   word there, and so is another text.
    public func range(in text: String) -> Range<String.Index>? {
        let bytes = text.utf8
        guard index >= 0,
            let start = bytes.index(bytes.startIndex, offsetBy: index, limitedBy: bytes.endIndex),
            let end = bytes.index(start, offsetBy: word.utf8.count, limitedBy: bytes.endIndex),
            bytes[start..<end].elementsEqual(word.utf8)
        else {
            return nil
        }
        return start..<end
    }
}
