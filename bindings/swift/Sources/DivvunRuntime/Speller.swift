import Foundation

// [spec:drt:def:swift.speller]
// [spec:drt:req:swift.speller.checks]
// [spec:drt:req:swift.speller.budget]
/// The speller of a proofing bundle, which says of each word of a text whether
/// it is correct, and suggests corrections.
///
/// It takes a bundle loaded with its `speller` pipeline:
///
/// ```swift
/// let speller = try Speller(.fromBundle(box, member: "share/divvun/proofing/se.drb", pipeline: "speller"))
/// ```
///
/// Any number of threads may use one at once. It looks for the suggestions of
/// one word at a time, whichever thread asks, and ``isCorrect(_:)`` never
/// waits for that, which takes far longer than checking a word does. The bundle's models are freed
/// when the last reference to the speller goes.
public final class Speller: Sendable {
    /// Which words of a text get suggestions. Looking for them takes many
    /// times as long as checking the word.
    public enum Suggestions: String, Sendable {
        /// Every word, correct or not.
        case all
        /// The words that are not correct.
        case incorrect
        /// No word: the text is checked and no more.
        case none
    }

    /// How far a search for suggestions goes unless it is told otherwise.
    /// Without a limit, one search of a language with long words can take
    /// hundreds of megabytes, far more than iOS allows a keyboard.
    public static let defaultSearchBudget = 30_000

    private let suggesting: PipelineHandle
    private let checking: PipelineHandle

    /// Starts the speller of a bundle.
    ///
    /// - Parameters:
    ///   - bundle: A bundle loaded with its `speller` pipeline. The speller
    ///     goes on working without it.
    ///   - suggestions: Which words ``check(_:)`` and ``checkLatest(_:)``
    ///     suggest corrections of.
    ///   - searchBudget: The most steps the search for one word's suggestions
    ///     takes before it settles for those it has found. More steps find
    ///     more of the suggestions far from the word, and take more memory
    ///     and time.
    /// - Throws: ``DivvunRuntimeError`` if the pipeline does not start.
    public init(
        _ bundle: PipelineBundle,
        suggestions: Suggestions = .incorrect,
        searchBudget: Int = Speller.defaultSearchBudget
    ) throws {
        // The two share the models the bundle has loaded.
        suggesting = try bundle.create(config: Self.config(suggestions, searchBudget))
        checking = try bundle.create(config: Self.config(.none, searchBudget))
    }

    /// The configuration of the pipeline's one command, by its name.
    ///
    /// One search at a time bounds the memory they take together: a text that
    /// a later one replaces while it waits its turn is never searched for.
    static func config(_ suggestions: Suggestions, _ searchBudget: Int) -> [String: Any] {
        let settings: [String: Any] = [
            "suggestions": suggestions.rawValue,
            "search_budget": searchBudget,
            "max_concurrent_searches": 1,
        ]
        return ["speller": settings]
    }

    /// Checks each word of `text`, and suggests corrections.
    ///
    /// - Parameter text: The text, or a single word.
    /// - Returns: The words, in order. Punctuation and spaces are not words,
    ///   so a text of nothing else gives none.
    /// - Throws: ``DivvunRuntimeError`` if the speller fails, or the text is
    ///   cancelled.
    public func check(_ text: String) throws -> [SpelledWord] {
        try words(suggesting.forward(text))
    }

    /// Checks `text` as ``check(_:)`` does, in place of every text given to
    /// either before it: those still being checked are cancelled.
    ///
    /// This is for the word being typed, which each letter makes a new word
    /// of. Call it from any thread, with the text as it is.
    ///
    /// - Parameter text: The text, or a single word.
    /// - Returns: The words, or nil if a later call took this one's place, or
    ///   ``cancel()`` cancelled it.
    /// - Throws: ``DivvunRuntimeError`` if the speller fails.
    public func checkLatest(_ text: String) throws -> [SpelledWord]? {
        try suggesting.forwardLatest(text).map(words)
    }

    /// Whether the speller accepts every word of `text`, without looking for
    /// suggestions.
    ///
    /// - Parameter text: A single word, or a text.
    /// - Returns: True if no word of it is misspelt, as when it has none.
    /// - Throws: ``DivvunRuntimeError`` if the speller fails.
    public func isCorrect(_ text: String) throws -> Bool {
        try words(checking.forward(text)).allSatisfy(\.isCorrect)
    }

    /// Cancels every text being checked, so that each ``check(_:)`` still
    /// waiting throws, and each ``checkLatest(_:)`` returns nil. The speller
    /// stays ready for the next, and ``isCorrect(_:)`` is left alone.
    public func cancel() {
        suggesting.cancel()
    }

    // [spec:drt:req:swift.errors+1]
    private func words(_ response: PipelineResponse) throws -> [SpelledWord] {
        try decode([SpelledWord].self, from: response.data)
    }
}
