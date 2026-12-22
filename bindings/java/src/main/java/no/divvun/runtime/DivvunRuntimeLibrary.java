package no.divvun.runtime;

import com.sun.jna.Library;
import com.sun.jna.Native;
import com.sun.jna.Pointer;

import no.divvun.runtime.internal.RustSlice;

// [spec:drt:req:java.library]
/**
 * The C ABI of {@code bindings/c/divvun_runtime.h}. JNA loads
 * {@code divvun_runtime} with the platform's prefix and suffix
 * ({@code libdivvun_runtime.so}, {@code libdivvun_runtime.dylib},
 * {@code divvun_runtime.dll}) from {@code jna.library.path} or the system's
 * library path, the first time the binding calls it.
 */
interface DivvunRuntimeLibrary extends Library {
    DivvunRuntimeLibrary INSTANCE = Native.load("divvun_runtime", DivvunRuntimeLibrary.class);

    Pointer DRT_Bundle_fromBundle(RustSlice bundlePath, ErrorCallback error, Pointer context);

    Pointer DRT_Bundle_fromPath(RustSlice path, ErrorCallback error, Pointer context);

    Pointer DRT_Bundle_fromArchive(RustSlice path, RustSlice member, RustSlice pipeline, ErrorCallback error, Pointer context);

    void DRT_Bundle_drop(Pointer bundle);

    Pointer DRT_Bundle_create(Pointer bundle, RustSlice config, ErrorCallback error, Pointer context);

    void DRT_PipelineHandle_drop(Pointer handle);

    RustSlice DRT_PipelineHandle_forward(Pointer handle, RustSlice input, ErrorCallback error, Pointer context);

    RustSlice DRT_PipelineHandle_forwardLatest(Pointer handle, RustSlice input, ErrorCallback error, Pointer context);

    void DRT_PipelineHandle_cancel(Pointer handle);

    RustSlice DRT_Bundle_runPipeline(Pointer bundle, RustSlice input, RustSlice config, ErrorCallback error, Pointer context);

    RustSlice DRT_Bundle_errorPreferences(Pointer bundle, RustSlice locales, ErrorCallback error, Pointer context);

    RustSlice DRT_Bundle_messageLocales(Pointer bundle, ErrorCallback error, Pointer context);

    /** The C {@code bool}, one byte: zero is false. */
    byte DRT_Bundle_isCorrect(Pointer bundle, RustSlice word, ErrorCallback error, Pointer context);

    RustSlice DRT_Bundle_metadataAttr(RustSlice bundlePath, RustSlice key, ErrorCallback error, Pointer context);

    RustSlice DRT_Bundle_metadataKeys(RustSlice bundlePath, ErrorCallback error, Pointer context);

    RustSlice DRT_cursorContext(RustSlice before, RustSlice after, ErrorCallback error, Pointer context);

    void DRT_Vec_drop(RustSlice vec);
}
