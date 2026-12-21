package no.divvun.runtime;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.io.IOException;

// [spec:drt:req:java.response-pure]
// [spec:drt:req:java.json]
/**
 * JSON as the desktop package reads and writes it, with Jackson. The Android
 * package has a {@code Json} of its own with the same methods, on Android's
 * own JSON classes ({@code bindings/android}). It is kept out of
 * {@link Calls}, whose initialisation loads the native library, so that
 * reading a {@link PipelineResponse} does not.
 */
final class Json {
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private Json() {}

    /**
     * Writes {@code value}, which a failure calls {@code what}.
     *
     * @throws IllegalArgumentException if it cannot be written as JSON
     */
    static String write(String what, Object value) {
        try {
            return MAPPER.writeValueAsString(value);
        } catch (JsonProcessingException e) {
            throw new IllegalArgumentException("the " + what + " cannot be written as JSON: " + e.getOriginalMessage(), e);
        }
    }

    /**
     * Reads {@code json} as a {@code type}; for {@code Object}, as a
     * {@code Map}, {@code List}, {@code String}, {@code Number},
     * {@code Boolean}, or null.
     *
     * @throws IOException if it is not JSON, or does not fit {@code type}
     */
    static <T> T read(byte[] json, Class<T> type) throws IOException {
        return MAPPER.readValue(json, type);
    }
}
