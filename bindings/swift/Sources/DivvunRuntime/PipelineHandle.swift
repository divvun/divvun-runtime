// [spec:drt:req:swift.c-module]
@_implementationOnly import CDivvunRuntime
import Foundation

// [spec:drt:def:swift.pipeline]
// [spec:drt:sem:swift.concurrency]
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

    // [spec:drt:req:swift.lifetime]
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

    // [spec:drt:sem:swift.concurrency]
    /// Cancels every input in flight, so that each ``forward(_:)`` still
    /// waiting for one throws. The pipeline stays ready for the next input.
    public func cancel() {
        DRT_PipelineHandle_cancel(handle)
    }
}
