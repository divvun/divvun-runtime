package no.divvun.runtime;

import com.fasterxml.jackson.databind.ObjectMapper;

// [spec:drt:req:java.response-pure]
/**
 * The binding's one Jackson mapper. It is kept out of {@link Calls}, whose
 * initialisation loads the native library, so that reading a
 * {@link PipelineResponse} does not.
 */
final class Json {
    static final ObjectMapper MAPPER = new ObjectMapper();

    private Json() {}
}
