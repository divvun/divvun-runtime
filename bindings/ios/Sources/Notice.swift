import Foundation

// [spec:drt:def:mobile.notices.list]
/// Something this package holds that has a licence, for an app to show: each
/// library linked into it, with the licence it is used under and its text.
///
/// Most of those licences ask that their text go with the app.
public struct Notice: Decodable, Equatable, Identifiable, Sendable {
    /// What the library calls itself, or what a part of one is and where it is.
    public let name: String

    /// The library's version, or nil for a part that has none of its own.
    public let version: String?

    /// The licence the package uses the library under, as an SPDX expression
    /// such as `MIT`, or `public domain`.
    public let licence: String

    /// Where the library comes from.
    public let url: String?

    /// The licence's text, with its line breaks.
    public let text: String

    /// The name and the version, which no two notices share.
    public var id: String {
        [name, version].compactMap { $0 }.joined(separator: " ")
    }

    /// Every notice of the package, by name.
    ///
    /// They are read from `notices.json` in the framework.
    ///
    /// - Returns: The notices.
    /// - Throws: ``DivvunRuntimeError`` if the framework lacks them, as the
    ///   package's own never does.
    public static func all() throws -> [Notice] {
        guard let file = Bundle(for: PipelineBundle.self).url(forResource: "notices", withExtension: "json"),
            let json = try? Data(contentsOf: file)
        else {
            throw DivvunRuntimeError(message: "the framework has no notices.json")
        }
        return try decode([Notice].self, from: json)
    }
}
