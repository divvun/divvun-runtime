package no.divvun.runtime;

// [spec:drt:req:java.errors+1]
/**
 * A call into Divvun Runtime failed: a bundle did not load, a pipeline did
 * not start, or an input failed. The message is the runtime's, and names
 * the file and the place in it when the runtime knows them.
 */
public class DivvunRuntimeException extends RuntimeException {
    private static final long serialVersionUID = 1L;

    /**
     * An error with the runtime's message.
     *
     * @param message what went wrong
     */
    public DivvunRuntimeException(String message) {
        super(message);
    }

    /**
     * An error with the runtime's message, caused by {@code cause}.
     *
     * @param message what went wrong
     * @param cause the exception that caused it
     */
    public DivvunRuntimeException(String message, Throwable cause) {
        super(message, cause);
    }
}
