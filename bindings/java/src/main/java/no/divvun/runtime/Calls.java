package no.divvun.runtime;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.core.type.TypeReference;
import com.sun.jna.Pointer;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import java.util.function.Supplier;

import no.divvun.runtime.internal.RustSlice;
import no.divvun.runtime.internal.SizeT;

/** Calls into the library, and what they share. */
final class Calls {
    // [spec:drt:req:java.library]
    static final DivvunRuntimeLibrary LIB = DivvunRuntimeLibrary.INSTANCE;

    /**
     * The message the library gave the last call on this thread that
     * failed. The library calls the callback on the thread that called it,
     * before it returns.
     */
    private static final ThreadLocal<String> FAILURE = new ThreadLocal<>();

    // [spec:drt:req:java.errors+1]
    /** One callback for every call, held here so JNA never frees it. */
    static final ErrorCallback ERROR = Calls::fail;

    /**
     * The context every call passes with {@link #ERROR}: none, as the
     * message goes through {@link #FAILURE}.
     */
    static final Pointer NO_CONTEXT = Pointer.NULL;

    private Calls() {}

    private static void fail(Pointer message, SizeT length, Pointer context) {
        FAILURE.set(message == null
            ? "unknown error"
            : new String(message.getByteArray(0, Math.toIntExact(length.longValue())), StandardCharsets.UTF_8));
    }

    // [spec:drt:req:java.errors+1]
    /**
     * Runs {@code call}, and throws the error the library reported during
     * it, if any.
     */
    static <T> T call(Supplier<T> call) {
        FAILURE.remove();
        T result = call.get();
        String failure = FAILURE.get();
        if (failure != null) {
            FAILURE.remove();
            throw new DivvunRuntimeException(failure);
        }
        return result;
    }

    // [spec:drt:req:java.memory]
    /** A copy of bytes the library returned, which it then frees. */
    static byte[] take(RustSlice slice) {
        try {
            return slice.toByteArray();
        } finally {
            LIB.DRT_Vec_drop(slice);
        }
    }

    // [spec:drt:req:java.memory]
    /** {@code config} as the JSON object the library takes, or none. */
    static RustSlice config(Map<String, ?> config) {
        if (config == null) {
            return RustSlice.none();
        }
        try {
            return RustSlice.of(Json.MAPPER.writeValueAsString(config));
        } catch (JsonProcessingException e) {
            throw new IllegalArgumentException("the configuration cannot be written as JSON: " + e.getOriginalMessage(), e);
        }
    }

    static RustSlice json(Object value) {
        try {
            return RustSlice.of(Json.MAPPER.writeValueAsString(value));
        } catch (JsonProcessingException e) {
            throw new IllegalArgumentException("the value cannot be written as JSON: " + e.getOriginalMessage(), e);
        }
    }

    // [spec:drt:req:java.errors+1]
    /** The JSON the library returned, read as {@code type}. */
    static <T> T parse(byte[] json, TypeReference<T> type) {
        try {
            return Json.MAPPER.readValue(json, type);
        } catch (IOException e) {
            throw new DivvunRuntimeException("the library returned JSON this binding cannot read: " + e.getMessage(), e);
        }
    }
}
