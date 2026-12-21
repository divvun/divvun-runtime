// [spec:drt:def:java+2]
/**
 * Divvun Runtime for Java and Kotlin: load a pipeline bundle, start its
 * pipeline, and run text through it.
 *
 * <pre>{@code
 * try (Bundle bundle = Bundle.fromBundle("se.drb");
 *      PipelineHandle pipeline = bundle.create()) {
 *     System.out.println(pipeline.forward("Mun leat").string());
 * }
 * }</pre>
 *
 * <p>The binding calls the native library {@code divvun_runtime} through
 * JNA, and loads it the first time it is used. Every failure the runtime
 * reports is a {@link no.divvun.runtime.DivvunRuntimeException}.
 */
package no.divvun.runtime;
