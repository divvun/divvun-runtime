import Foundation

// [spec:drt:def:swift.pipeline+1]
/// What a pipeline gave for one input, as bytes.
///
/// How to read them depends on the pipeline's last command: text for most,
/// JSON for a grammar checker's errors, and a WAV file for speech.
public struct PipelineResponse: Sendable {
    /// The output as it came.
    public let data: Data

    /// Creates a response holding `data`.
    ///
    /// - Parameter data: The output's bytes.
    public init(data: Data) {
        self.data = data
    }

    /// The output read as UTF-8, with U+FFFD in place of any bytes that
    /// are not UTF-8.
    public var string: String {
        String(decoding: data, as: UTF8.self)
    }

    /// The output read as JSON by `JSONSerialization`: a dictionary, an
    /// array, a string, a number, or `NSNull`.
    ///
    /// - Throws: The serializer's error if the output is not JSON.
    public func json() throws -> Any {
        try JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])
    }

    /// The output decoded as JSON into a `T`.
    ///
    /// - Parameters:
    ///   - type: The type to decode the output into.
    ///   - decoder: The decoder to decode it with.
    /// - Returns: The decoded output.
    /// - Throws: The decoder's error if the output is not JSON, or does not
    ///   fit `T`.
    public func decode<T: Decodable>(_ type: T.Type, using decoder: JSONDecoder = JSONDecoder()) throws -> T {
        try decoder.decode(type, from: data)
    }
}
