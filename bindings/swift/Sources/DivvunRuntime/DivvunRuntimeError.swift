import Foundation

// [spec:drt:req:swift.errors+1]
/// A call into Divvun Runtime failed: a bundle did not load, a pipeline did
/// not start, or an input failed.
public struct DivvunRuntimeError: Error, LocalizedError, CustomStringConvertible {
    /// What went wrong, in the runtime's words. It names the file and the
    /// place in it when the runtime knows them.
    public let message: String

    /// Creates an error with a message.
    ///
    /// - Parameter message: What went wrong.
    public init(message: String) {
        self.message = message
    }

    /// The message.
    public var errorDescription: String? {
        message
    }

    /// The message.
    public var description: String {
        message
    }
}
