package no.divvun.runtime;

import com.sun.jna.Pointer;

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

    // [spec:drt:req:java.memory+1]
    /** A copy of bytes the library returned, which it then frees. */
    static byte[] take(RustSlice slice) {
        try {
            return slice.toByteArray();
        } finally {
            LIB.DRT_Vec_drop(slice);
        }
    }

    // [spec:drt:req:java.memory+1]
    /** {@code config} as the JSON object the library takes, or none. */
    static RustSlice config(Map<String, ?> config) {
        return config == null ? RustSlice.none() : RustSlice.of(Json.write("configuration", config));
    }
}
