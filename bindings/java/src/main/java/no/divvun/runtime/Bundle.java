package no.divvun.runtime;

import com.fasterxml.jackson.core.type.TypeReference;
import com.sun.jna.Pointer;

import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Optional;

import no.divvun.runtime.internal.RustSlice;

// [spec:drt:def:java.bundle]
/**
 * A loaded pipeline bundle: a pipeline definition and the models and other
 * files its commands use. {@link #create()} starts its pipeline, and
 * {@link #run(String)} runs one input through it.
 *
 * <p>A bundle is either a {@code .drb} archive, as
 * {@code divvun-runtime bundle} writes one, loaded with
 * {@link #fromBundle(String)}, or a directory holding {@code pipeline.json}
 * and an {@code assets} directory of the files it names, loaded with
 * {@link #fromPath(String)}. Either way
 * the bundle's default pipeline is the one loaded.
 *
 * <p>A bundle holds native memory until it is closed. Any number of threads
 * may use one at once; {@link #close()} waits until none is.
 */
public final class Bundle implements AutoCloseable {
    private static final TypeReference<List<String>> STRINGS = new TypeReference<List<String>>() {};
    private static final TypeReference<Map<String, String>> TITLES = new TypeReference<Map<String, String>>() {};

    private final Handle handle;

    private Bundle(Pointer pointer) {
        handle = new Handle("bundle", pointer, Calls.LIB::DRT_Bundle_drop);
    }

    // [spec:drt:req:java.bundle.null-arguments]
    /**
     * Loads the default pipeline of the bundle archive ({@code .drb}) at
     * {@code path}.
     *
     * @param path the archive's path
     * @return the loaded bundle
     * @throws DivvunRuntimeException if the archive does not open, or its
     *     pipeline does not load
     */
    public static Bundle fromBundle(String path) {
        Objects.requireNonNull(path, "path");
        return new Bundle(Calls.call(() -> Calls.LIB.DRT_Bundle_fromBundle(RustSlice.of(path), Calls.ERROR, Calls.NO_CONTEXT)));
    }

    // [spec:drt:req:java.bundle.null-arguments]
    /**
     * Loads the default pipeline of an unpacked bundle: a directory holding
     * {@code pipeline.json} and an {@code assets} directory of the files it
     * names, or a file in that directory.
     *
     * @param path the directory's path, or a file's in it
     * @return the loaded bundle
     * @throws DivvunRuntimeException if the pipeline does not load
     */
    public static Bundle fromPath(String path) {
        Objects.requireNonNull(path, "path");
        return new Bundle(Calls.call(() -> Calls.LIB.DRT_Bundle_fromPath(RustSlice.of(path), Calls.ERROR, Calls.NO_CONTEXT)));
    }

    // [spec:drt:req:java.bundle.null-arguments]
    /**
     * The value of the metadata attribute {@code key} of the bundle archive
     * at {@code path}. It reads only the archive's index, without loading
     * the pipeline, so it is cheap enough to scan every installed bundle.
     * {@code divvun-runtime bundle} sets {@code drb.type}, {@code drb.name},
     * {@code drb.version} and {@code drb.locales} (comma-separated BCP 47
     * tags) when it is given them.
     *
     * @param path the archive's path
     * @param key the attribute
     * @return the attribute's value, or nothing if the archive has none or
     *     an empty one
     * @throws DivvunRuntimeException if the archive does not open
     */
    public static Optional<String> metadata(String path, String key) {
        Objects.requireNonNull(path, "path");
        Objects.requireNonNull(key, "key");
        byte[] value = Calls.call(() -> Calls.take(
            Calls.LIB.DRT_Bundle_metadataAttr(RustSlice.of(path), RustSlice.of(key), Calls.ERROR, Calls.NO_CONTEXT)));
        return value.length == 0 ? Optional.empty() : Optional.of(new String(value, StandardCharsets.UTF_8));
    }

    // [spec:drt:req:java.bundle.null-arguments]
    /**
     * The keys of the metadata attributes of the bundle archive at
     * {@code path}, read as {@link #metadata(String, String)} reads them.
     *
     * @param path the archive's path
     * @return the keys
     * @throws DivvunRuntimeException if the archive does not open
     */
    public static List<String> metadataKeys(String path) {
        Objects.requireNonNull(path, "path");
        byte[] keys = Calls.call(() -> Calls.take(Calls.LIB.DRT_Bundle_metadataKeys(RustSlice.of(path), Calls.ERROR, Calls.NO_CONTEXT)));
        return Calls.parse(keys, STRINGS);
    }

    /**
     * Starts the bundle's pipeline with its commands' default
     * configuration.
     *
     * @return the running pipeline
     * @throws DivvunRuntimeException if the pipeline does not start
     * @throws IllegalStateException if the bundle is closed
     */
    public PipelineHandle create() {
        return create(null);
    }

    /**
     * Starts the bundle's pipeline. {@code config} configures its commands:
     * each key names a command of the pipeline, and its value is that
     * command's configuration, as the command documents it. It is written
     * as JSON with Jackson.
     *
     * @param config each command's configuration, or null for none
     * @return the running pipeline
     * @throws DivvunRuntimeException if the pipeline does not start
     * @throws IllegalArgumentException if {@code config} cannot be written
     *     as JSON
     * @throws IllegalStateException if the bundle is closed
     */
    public PipelineHandle create(Map<String, ?> config) {
        RustSlice json = Calls.config(config);
        return handle.use(pointer -> new PipelineHandle(Calls.call(() ->
            Calls.LIB.DRT_Bundle_create(pointer, json, Calls.ERROR, Calls.NO_CONTEXT))));
    }

    /**
     * Starts the bundle's pipeline, runs {@code input} through it as
     * {@link PipelineHandle#forward(String)} does, and stops it. To run more
     * than one input, start the pipeline once with {@link #create()}.
     *
     * @param input the text to run through the pipeline
     * @return the pipeline's output
     * @throws DivvunRuntimeException if the pipeline does not start, or
     *     fails on the input
     * @throws IllegalStateException if the bundle is closed
     */
    public PipelineResponse run(String input) {
        return run(input, null);
    }

    // [spec:drt:req:java.bundle.null-arguments]
    /**
     * Starts the bundle's pipeline with {@code config}, as
     * {@link #create(Map)} takes it, runs {@code input} through it as
     * {@link PipelineHandle#forward(String)} does, and stops it.
     *
     * @param input the text to run through the pipeline
     * @param config each command's configuration, or null for none
     * @return the pipeline's output
     * @throws DivvunRuntimeException if the pipeline does not start, or
     *     fails on the input
     * @throws IllegalArgumentException if {@code config} cannot be written
     *     as JSON
     * @throws IllegalStateException if the bundle is closed
     */
    public PipelineResponse run(String input, Map<String, ?> config) {
        Objects.requireNonNull(input, "input");
        RustSlice json = Calls.config(config);
        return handle.use(pointer -> new PipelineResponse(Calls.call(() -> Calls.take(
            Calls.LIB.DRT_Bundle_runPipeline(pointer, RustSlice.of(input), json, Calls.ERROR, Calls.NO_CONTEXT)))));
    }

    // [spec:drt:req:java.bundle.null-arguments]
    /**
     * The errors the bundle's grammar checker reports, each with its title
     * in the first of {@code locales} that has one. An app shows these so
     * its user can choose which errors to see.
     *
     * @param locales BCP 47 tags, most preferred first
     * @return each error's id and title, in the bundle's order
     * @throws DivvunRuntimeException if the bundle has no grammar checker (a
     *     {@code suggest} command)
     * @throws IllegalStateException if the bundle is closed
     */
    public Map<String, String> errorPreferences(List<String> locales) {
        Objects.requireNonNull(locales, "locales");
        RustSlice json = Calls.json(locales);
        byte[] titles = handle.use(pointer -> Calls.call(() -> Calls.take(
            Calls.LIB.DRT_Bundle_errorPreferences(pointer, json, Calls.ERROR, Calls.NO_CONTEXT))));
        return Calls.parse(titles, TITLES);
    }

    /**
     * The locales the bundle's grammar checker has messages in.
     *
     * @return BCP 47 tags, sorted
     * @throws DivvunRuntimeException if the bundle has no grammar checker (a
     *     {@code suggest} command)
     * @throws IllegalStateException if the bundle is closed
     */
    public List<String> messageLocales() {
        byte[] locales = handle.use(pointer -> Calls.call(() -> Calls.take(
            Calls.LIB.DRT_Bundle_messageLocales(pointer, Calls.ERROR, Calls.NO_CONTEXT))));
        return Calls.parse(locales, STRINGS);
    }

    // [spec:drt:req:java.bundle.null-arguments]
    /**
     * Whether the bundle's speller accepts {@code word}, looked up directly
     * rather than by running the pipeline. A string with a space in it is
     * accepted only as a multi-word entry; any other whitespace is never
     * accepted. A string with no letter in it, such as a number or
     * punctuation, is accepted, as the speller checks words alone.
     *
     * @param word the word
     * @return whether the speller accepts it
     * @throws DivvunRuntimeException if {@code word} is empty, or if the
     *     bundle has no speller (a {@code cgspell} command)
     * @throws IllegalStateException if the bundle is closed
     */
    public boolean isCorrect(String word) {
        Objects.requireNonNull(word, "word");
        return handle.use(pointer -> Calls.call(() ->
            Calls.LIB.DRT_Bundle_isCorrect(pointer, RustSlice.of(word), Calls.ERROR, Calls.NO_CONTEXT) != 0));
    }

    // [spec:drt:req:java.close]
    /**
     * Frees the bundle, once no other thread is using it. Pipelines started
     * from it keep running. Closing it again does nothing.
     */
    @Override
    public void close() {
        handle.close();
    }

    /**
     * Whether {@link #close()} has been called.
     *
     * @return true once the bundle is closed
     */
    public boolean isClosed() {
        return handle.isClosed();
    }
}
