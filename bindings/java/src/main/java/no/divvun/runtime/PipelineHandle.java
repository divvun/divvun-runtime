package no.divvun.runtime;

import java.util.Objects;

import no.divvun.runtime.internal.RustSlice;

// [spec:drt:def:java.pipeline]
// [spec:drt:sem:java.concurrency]
/**
 * A running pipeline, which {@link Bundle#create()} starts. Its stages run
 * until it is closed, ready for one input after another.
 *
 * <p>Any number of threads may forward through one pipeline at once, and
 * {@link #cancel()} may be called while they do. The pipeline takes up to
 * 16 inputs at a time; a forward beyond that waits for one of them to
 * finish. {@link #close()} cancels the inputs in flight and waits until no
 * other thread is using the pipeline; neither it nor {@link #cancel()}
 * waits for the other.
 */
public final class PipelineHandle implements AutoCloseable {
    private final Handle handle;

    PipelineHandle(com.sun.jna.Pointer pointer) {
        handle = new Handle("pipeline", pointer, Calls.LIB::DRT_PipelineHandle_drop);
    }

    /**
     * Runs {@code input} through the pipeline, and returns the first value
     * the pipeline gives for it. A pipeline whose last command gives more
     * than one value for an input, such as one that streams, gives only the
     * first here.
     *
     * @param input the text to run through the pipeline
     * @return the pipeline's output
     * @throws DivvunRuntimeException if the pipeline fails on the input, or
     *     the input is cancelled
     * @throws IllegalStateException if the pipeline is closed, or closing
     */
    public PipelineResponse forward(String input) {
        Objects.requireNonNull(input, "input");
        return handle.use(pointer -> new PipelineResponse(Calls.call(() ->
            Calls.take(Calls.LIB.DRT_PipelineHandle_forward(pointer, RustSlice.of(input), Calls.ERROR, Calls.NO_CONTEXT)))));
    }

    // [spec:drt:sem:java.concurrency]
    // [spec:drt:req:java.close-cancels]
    /**
     * Cancels every input in flight, so that each {@link #forward(String)}
     * still waiting for one throws. The pipeline stays open for the next
     * input. While the pipeline is closing, this cancels them too.
     *
     * @throws IllegalStateException if the pipeline is closed
     */
    public void cancel() {
        if (!handle.tryUse(Calls.LIB::DRT_PipelineHandle_cancel)) {
            throw handle.closed();
        }
    }

    // [spec:drt:req:java.close]
    // [spec:drt:req:java.close-cancels]
    /**
     * Cancels every input in flight, as {@link #cancel()} does, then stops
     * the pipeline and frees it once their forwards have returned. A forward
     * that begins once closing has begun throws
     * {@link IllegalStateException}. Closing it again does nothing.
     */
    @Override
    public void close() {
        handle.close(Calls.LIB::DRT_PipelineHandle_cancel);
    }

    /**
     * Whether {@link #close()} has been called.
     *
     * @return true once the pipeline is closed
     */
    public boolean isClosed() {
        return handle.isClosed();
    }
}
