// [spec:drt:req:swift.c-module+2]
internal import CDivvunRuntime
import Foundation

// [spec:drt:def:swift.pipeline+1]
// [spec:drt:sem:swift.concurrency+1]
/// A running pipeline, which ``PipelineBundle/create(config:)`` starts.
///
/// Its stages run until it is released, ready for one input after another.
/// Any number of threads may forward through one pipeline at once, and
/// ``cancel()`` may be called while they do. The pipeline takes up to 16
/// inputs at a time; a forward beyond that waits for one of them to finish.
public final class PipelineHandle: @unchecked Sendable {
    private let handle: UnsafeMutableRawPointer

    init(handle: UnsafeMutableRawPointer) {
        self.handle = handle
    }

    // [spec:drt:req:swift.lifetime+2]
    deinit {
        DRT_PipelineHandle_drop(handle)
    }

    /// Runs `input` through the pipeline, and returns the first value the
    /// pipeline gives for it.
    ///
    /// A pipeline whose last command gives more than one value for an
    /// input, such as one that streams, gives only the first here. The call
    /// blocks until that value comes.
    ///
    /// - Parameter input: The text to run through the pipeline.
    /// - Returns: The pipeline's output.
    /// - Throws: ``DivvunRuntimeError`` if the pipeline fails on the input,
    ///   or the input is cancelled.
    public func forward(_ input: String) throws -> PipelineResponse {
        let data = try withSlice(input) { input in
            try call { error, context in
                take(DRT_PipelineHandle_forward(handle, input, error, context))
            }
        }
        return PipelineResponse(data: data)
    }

    // [spec:drt:sem:swift.concurrency+1]
    /// Runs `input` through the pipeline as ``forward(_:)`` does, in place of
    /// every input given before it: those still in flight are cancelled.
    ///
    /// This is for an input that makes the ones before it worthless, such as
    /// the word being typed, whatever threads they were given on. The
    /// pipeline drops the work queued for them, so it comes to this one as
    /// soon as it can.
    ///
    /// - Parameter input: The text to run through the pipeline.
    /// - Returns: The pipeline's output, or nil if the input ended without
    ///   one, because a later call took its place or ``cancel()`` cancelled
    ///   it.
    /// - Throws: ``DivvunRuntimeError`` if the pipeline fails on the input.
    public func forwardLatest(_ input: String) throws -> PipelineResponse? {
        let data: Data? = try withSlice(input) { input in
            try call { error, context in
                let output = DRT_PipelineHandle_forwardLatest(handle, input, error, context)
                return output.data == nil ? nil : take(output)
            }
        }
        return data.map(PipelineResponse.init(data:))
    }

    // [spec:drt:sem:swift.concurrency+1]
    /// Cancels every input in flight, so that each ``forward(_:)`` still
    /// waiting for one throws, and each ``forwardLatest(_:)`` returns nil. The
    /// pipeline stays ready for the next input.
    public func cancel() {
        DRT_PipelineHandle_cancel(handle)
    }
}
