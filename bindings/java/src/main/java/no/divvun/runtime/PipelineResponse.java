package no.divvun.runtime;

import java.io.IOException;
import java.nio.charset.StandardCharsets;

// [spec:drt:def:java.pipeline+1]
/**
 * What a pipeline gave for one input, as bytes. How to read them depends on
 * the pipeline's last command: text for most, JSON for a grammar checker's
 * errors, and a WAV file for speech.
 */
public final class PipelineResponse {
    private final byte[] bytes;

    PipelineResponse(byte[] bytes) {
        this.bytes = bytes;
    }

    /**
     * The output as it came.
     *
     * @return a copy of the output's bytes
     */
    public byte[] bytes() {
        return bytes.clone();
    }

    /**
     * The output as text.
     *
     * @return the output, read as UTF-8
     */
    public String string() {
        return new String(bytes, StandardCharsets.UTF_8);
    }

    /**
     * The output read as JSON: a {@code Map}, {@code List}, {@code String},
     * {@code Number}, {@code Boolean}, or null.
     *
     * @return the parsed output
     * @throws DivvunRuntimeException if the output is not JSON
     */
    public Object json() {
        return json(Object.class);
    }

    /**
     * The output read as JSON into a {@code type}, as Jackson's
     * {@code ObjectMapper} reads it. The Android package carries no Jackson:
     * there, {@code type} is one of those {@link #json()} gives.
     *
     * @param type the class to read the JSON into
     * @param <T> the type to read the JSON into
     * @return the parsed output
     * @throws DivvunRuntimeException if the output is not JSON, or does not
     *     fit {@code type}
     */
    public <T> T json(Class<T> type) {
        try {
            return Json.read(bytes, type);
        } catch (IOException e) {
            throw new DivvunRuntimeException("the output is not JSON that fits " + type.getName() + ": " + e.getMessage(), e);
        }
    }

    /** The output, which is JSON the runtime itself makes, for the binding's own types. */
    Fields fields() {
        return Fields.of(bytes);
    }
}
