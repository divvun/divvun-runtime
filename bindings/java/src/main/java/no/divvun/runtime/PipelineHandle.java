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
 * finish. {@link #close()} waits until no other thread is using the
 * pipeline.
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
     * @throws IllegalStateException if the pipeline is closed
     */
    public PipelineResponse forward(String input) {
        Objects.requireNonNull(input, "input");
        return handle.use(pointer -> new PipelineResponse(Calls.call(() ->
            Calls.take(Calls.LIB.DRT_PipelineHandle_forward(pointer, RustSlice.of(input), Calls.ERROR)))));
    }

    // [spec:drt:sem:java.concurrency]
    /**
     * Cancels every input in flight, so that each {@link #forward(String)}
     * still waiting for one throws. The pipeline stays open for the next
     * input.
     *
     * @throws IllegalStateException if the pipeline is closed
     */
    public void cancel() {
        handle.use(pointer -> {
            Calls.LIB.DRT_PipelineHandle_cancel(pointer);
            return null;
        });
    }

    // [spec:drt:req:java.close]
    /**
     * Stops the pipeline and frees it, once no other thread is using it.
     * Closing it again does nothing.
     */
    @Override
    public void close() {
        handle.close();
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
