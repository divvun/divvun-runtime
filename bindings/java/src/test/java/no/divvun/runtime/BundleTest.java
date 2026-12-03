package no.divvun.runtime;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTimeoutPreemptively;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.net.URISyntaxException;
import java.nio.file.Paths;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;

import org.junit.jupiter.api.Test;

/**
 * The bundles in {@code bindings/fixtures}: {@code cg3} runs a CG-3 grammar
 * that keeps only a cohort's {@code N} readings.
 */
class BundleTest {
    private static final String INPUT = "\"<viessu>\"\n\t\"viessu\" N\n\t\"viessu\" V\n";

    private static String fixture(String name) {
        try {
            return Paths.get(BundleTest.class.getResource("/" + name).toURI()).toString();
        } catch (URISyntaxException e) {
            throw new IllegalStateException(e);
        }
    }

    private static void assertDisambiguated(String output) {
        assertTrue(output.contains("\"viessu\" N"), output);
        assertFalse(output.contains("\"viessu\" V"), output);
    }

    // [spec:drt:def:java.bundle/test]
    @Test
    void aPipelineRunsFromAnUnpackedBundle() {
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"));
             PipelineHandle pipeline = bundle.create()) {
            assertDisambiguated(pipeline.forward(INPUT).string());
        }
    }

    // [spec:drt:def:java.bundle/test]
    @Test
    void aPipelineRunsFromABundleArchive() {
        try (Bundle bundle = Bundle.fromBundle(fixture("cg3.drb"));
             PipelineHandle pipeline = bundle.create()) {
            assertDisambiguated(pipeline.forward(INPUT).string());
        }
    }

    // [spec:drt:def:java.pipeline/test]
    @Test
    void aPipelineTakesOneInputAfterAnother() {
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"));
             PipelineHandle pipeline = bundle.create()) {
            for (int i = 0; i < 5; i++) {
                assertDisambiguated(pipeline.forward(INPUT).string());
            }
        }
    }

    // [spec:drt:def:java.bundle/test]
    @Test
    void runStartsThePipelineForOneInput() {
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"))) {
            assertDisambiguated(bundle.run(INPUT).string());
            assertDisambiguated(bundle.run(INPUT, Map.of("cg", Map.of())).string());
        }
    }

    // [spec:drt:def:java.bundle/test]
    @Test
    void theConfigurationNamesCommands() {
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"));
             PipelineHandle pipeline = bundle.create(Map.of("cg", Map.of()))) {
            assertDisambiguated(pipeline.forward(INPUT).string());
        }
    }

    // [spec:drt:req:java.memory/test]
    @Test
    void anEmptyInputIsStillAnInput() {
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"));
             PipelineHandle pipeline = bundle.create()) {
            assertEquals("", pipeline.forward("").string().trim());
        }
    }

    // [spec:drt:req:java.close/test]
    @Test
    void aPipelineOutlivesItsBundle() {
        PipelineHandle pipeline;
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"))) {
            pipeline = bundle.create();
        }
        try (pipeline) {
            assertDisambiguated(pipeline.forward(INPUT).string());
        }
    }

    // [spec:drt:sem:java.concurrency/test]
    @Test
    void threadsForwardThroughOnePipelineAtOnce() throws Exception {
        ExecutorService threads = Executors.newFixedThreadPool(16);
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"));
             PipelineHandle pipeline = bundle.create()) {
            List<Future<String>> outputs = new ArrayList<>();
            for (int i = 0; i < 64; i++) {
                outputs.add(threads.submit(() -> pipeline.forward(INPUT).string()));
            }
            for (Future<String> output : outputs) {
                assertDisambiguated(output.get());
            }
        } finally {
            threads.shutdownNow();
        }
    }

    // [spec:drt:sem:java.concurrency/test]
    @Test
    void cancelEndsAForwardWaitingOnAnotherThread() throws Exception {
        ExecutorService thread = Executors.newSingleThreadExecutor();
        try (Bundle bundle = Bundle.fromPath(fixture("trickle"));
             PipelineHandle pipeline = bundle.create()) {
            Future<PipelineResponse> waiting = thread.submit(() -> pipeline.forward("input"));
            Thread.sleep(500);
            pipeline.cancel();
            Exception thrown = assertTimeoutPreemptively(Duration.ofSeconds(5),
                () -> assertThrows(Exception.class, waiting::get));
            assertTrue(thrown.getCause() instanceof DivvunRuntimeException, thrown.toString());
        } finally {
            thread.shutdownNow();
        }
    }

    // [spec:drt:sem:java.concurrency/test]
    @Test
    void aPipelineIsReadyAfterACancel() {
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"));
             PipelineHandle pipeline = bundle.create()) {
            pipeline.cancel();
            assertDisambiguated(pipeline.forward(INPUT).string());
        }
    }

    // [spec:drt:req:java.errors+1/test]
    @Test
    void unloadableBundlesThrowTheRuntimesMessage() {
        DivvunRuntimeException path = assertThrows(DivvunRuntimeException.class,
            () -> Bundle.fromPath(fixture("cg3") + "/assets"));
        assertFalse(path.getMessage().isEmpty());
        DivvunRuntimeException archive = assertThrows(DivvunRuntimeException.class,
            () -> Bundle.fromBundle(fixture("cg3") + "/absent.drb"));
        assertFalse(archive.getMessage().isEmpty());
    }

    // [spec:drt:def:java.bundle/test]
    @Test
    void metadataIsReadOffTheArchive() {
        String archive = fixture("cg3.drb");
        assertEquals(Optional.of("grammar"), Bundle.metadata(archive, "drb.type"));
        assertEquals(Optional.of("CG-3 fixture"), Bundle.metadata(archive, "drb.name"));
        assertEquals(Optional.of("1.0.0"), Bundle.metadata(archive, "drb.version"));
        assertEquals(Optional.of("se,nb"), Bundle.metadata(archive, "drb.locales"));
        assertEquals(Optional.empty(), Bundle.metadata(archive, "absent"));

        List<String> keys = new ArrayList<>(Bundle.metadataKeys(archive));
        Collections.sort(keys);
        assertEquals(List.of("drb.locales", "drb.name", "drb.type", "drb.version"), keys);

        assertThrows(DivvunRuntimeException.class, () -> Bundle.metadataKeys(archive + ".absent"));
    }

    // [spec:drt:req:java.errors+1/test]
    // [spec:drt:def:java.bundle/test]
    @Test
    void missingCheckerOrSpellerIsReported() {
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"))) {
            DivvunRuntimeException locales = assertThrows(DivvunRuntimeException.class, bundle::messageLocales);
            assertTrue(locales.getMessage().contains("suggest"), locales.getMessage());
            DivvunRuntimeException titles = assertThrows(DivvunRuntimeException.class,
                () -> bundle.errorPreferences(List.of("se", "en")));
            assertTrue(titles.getMessage().contains("suggest"), titles.getMessage());
            DivvunRuntimeException speller = assertThrows(DivvunRuntimeException.class,
                () -> bundle.isCorrect("viessu"));
            assertTrue(speller.getMessage().contains("cgspell"), speller.getMessage());
        }
    }

    // [spec:drt:req:java.close/test]
    @Test
    void aClosedBundleOrPipelineCannotBeUsed() {
        Bundle bundle = Bundle.fromPath(fixture("cg3"));
        PipelineHandle pipeline = bundle.create();
        bundle.close();
        bundle.close();
        assertTrue(bundle.isClosed());
        assertThrows(IllegalStateException.class, bundle::create);

        pipeline.close();
        assertTrue(pipeline.isClosed());
        assertThrows(IllegalStateException.class, () -> pipeline.forward(INPUT));
        assertThrows(IllegalStateException.class, pipeline::cancel);
    }

    // [spec:drt:req:java.close-cancels/test]
    @Test
    void closeCancelsTheForwardsInFlight() throws Exception {
        ExecutorService thread = Executors.newSingleThreadExecutor();
        try (Bundle bundle = Bundle.fromPath(fixture("trickle"))) {
            PipelineHandle pipeline = bundle.create();
            Future<PipelineResponse> waiting = thread.submit(() -> pipeline.forward("input"));
            Thread.sleep(500);
            assertTimeoutPreemptively(Duration.ofSeconds(5), pipeline::close);
            assertTrue(pipeline.isClosed());
            Exception thrown = assertThrows(Exception.class, () -> waiting.get(5, TimeUnit.SECONDS));
            assertTrue(thrown.getCause() instanceof DivvunRuntimeException, thrown.toString());
        } finally {
            thread.shutdownNow();
        }
    }

    // [spec:drt:req:java.close-cancels/test]
    @Test
    void aCloseBlocksNeitherCancelNorForward() throws Exception {
        ExecutorService threads = Executors.newFixedThreadPool(2);
        try (Bundle bundle = Bundle.fromPath(fixture("trickle"))) {
            PipelineHandle pipeline = bundle.create();
            threads.submit(() -> pipeline.forward("input"));
            Thread.sleep(500);
            Future<?> closing = threads.submit(pipeline::close);
            Thread.sleep(200);
            assertTimeoutPreemptively(Duration.ofSeconds(2), () -> {
                try {
                    pipeline.cancel();
                } catch (IllegalStateException closed) {
                    // The close finished first.
                }
            });
            assertTimeoutPreemptively(Duration.ofSeconds(2),
                () -> assertThrows(IllegalStateException.class, () -> pipeline.forward("input")));
            closing.get(5, TimeUnit.SECONDS);
        } finally {
            threads.shutdownNow();
        }
    }

    // [spec:drt:def:java.pipeline/test]
    @Test
    void anOutputReadsAsJson() {
        PipelineResponse response = new PipelineResponse("{\"a\": [1, 2]}".getBytes(java.nio.charset.StandardCharsets.UTF_8));
        assertEquals(Map.of("a", List.of(1, 2)), response.json());
        assertThrows(DivvunRuntimeException.class, () -> new PipelineResponse(new byte[] {'x'}).json());
    }
}
