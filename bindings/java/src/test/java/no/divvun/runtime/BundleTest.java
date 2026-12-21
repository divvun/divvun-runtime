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
 * that keeps only a cohort's {@code N} readings, and
 * {@code proofing.pkt.box} holds a bundle of several pipelines, of which the
 * default one cannot load.
 */
class BundleTest {
    private static final String INPUT = "\"<viessu>\"\n\t\"viessu\" N\n\t\"viessu\" V\n";

    private static final String MEMBER = "share/divvun/proofing/se.drb";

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

    // [spec:drt:def:java.bundle+1/test]
    @Test
    void aPipelineRunsFromAnUnpackedBundle() {
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"));
             PipelineHandle pipeline = bundle.create()) {
            assertDisambiguated(pipeline.forward(INPUT).string());
        }
    }

    // [spec:drt:def:java.bundle+1/test]
    @Test
    void aPipelineRunsFromABundleArchive() {
        try (Bundle bundle = Bundle.fromBundle(fixture("cg3.drb"));
             PipelineHandle pipeline = bundle.create()) {
            assertDisambiguated(pipeline.forward(INPUT).string());
        }
    }

    // [spec:drt:def:java.bundle+1/test]
    @Test
    void aPipelineRunsFromInsideAPackagesBox() {
        String box = fixture("proofing.pkt.box");
        try (Bundle bundle = Bundle.fromBox(box, MEMBER, "nouns");
             PipelineHandle pipeline = bundle.create()) {
            assertDisambiguated(pipeline.forward(INPUT).string());
        }

        // Its default pipeline names a grammar the bundle does not have.
        DivvunRuntimeException unnamed = assertThrows(DivvunRuntimeException.class, () -> Bundle.fromBox(box, MEMBER));
        assertTrue(unnamed.getMessage().contains("absent.cg3"), unnamed.getMessage());
        DivvunRuntimeException absent = assertThrows(DivvunRuntimeException.class,
            () -> Bundle.fromBox(box, "share/fi.drb", "speller"));
        assertTrue(absent.getMessage().contains("share/fi.drb"), absent.getMessage());
    }

    // [spec:drt:def:java.bundle+1/test]
    @Test
    void aPipelineLoadsByName() {
        String archive = fixture("cg3.drb");
        try (Bundle bundle = Bundle.fromBundle(archive, "disambiguate")) {
            assertDisambiguated(bundle.run(INPUT).string());
        }
        DivvunRuntimeException absent = assertThrows(DivvunRuntimeException.class,
            () -> Bundle.fromBundle(archive, "speller"));
        assertTrue(absent.getMessage().contains("Pipeline 'speller' not found"), absent.getMessage());
    }

    /**
     * The speller of the fixture whose pipeline gives its input back, so that
     * a test gives it what a speller's pipeline would give.
     */
    private static Speller echoingSpeller() {
        try (Bundle bundle = Bundle.fromBox(fixture("proofing.pkt.box"), MEMBER, "echo")) {
            return new Speller(bundle);
        }
    }

    // [spec:drt:def:java.speller/test]
    @Test
    void aSpellerGivesTheWordsOfAText() {
        String text = "Áhčči lea boazzu";
        String output = "[{\"index\": 0, \"word\": \"Áhčči\", \"is_correct\": true, \"suggestions\": []},"
            + "{\"index\": 9, \"word\": \"lea\", \"is_correct\": true, \"suggestions\": []},"
            + "{\"index\": 13, \"word\": \"boazzu\", \"is_correct\": false, \"suggestions\": ["
            + "{\"value\": \"boazu\", \"weight\": 5.5}, {\"value\": \"boazzut\", \"weight\": 21}]}]";
        try (Speller speller = echoingSpeller()) {
            List<SpelledWord> words = speller.check(output);
            assertEquals(3, words.size());
            for (SpelledWord word : words) {
                int start = word.startIn(text);
                assertEquals(word.word(), text.substring(start, start + word.word().length()));
            }
            assertTrue(words.get(0).isCorrect());
            SpelledWord wrong = words.get(2);
            assertFalse(wrong.isCorrect());
            assertEquals("[boazu 5.5, boazzut 21.0]", wrong.suggestions().toString());
            assertEquals(13, wrong.index());
            assertEquals(-1, wrong.startIn("Áhčči lea"));
            assertEquals(-1, wrong.startIn("Áhčči lea bohccot"));

            assertEquals(words.toString(), speller.checkLatest(output).get().toString());
            assertEquals(List.of(), speller.check("[]"));
            for (String other : List.of("{}", "[1]", "[{\"index\": 0, \"word\": \"a\"}]", "not JSON")) {
                assertThrows(DivvunRuntimeException.class, () -> speller.check(other), other);
            }
        }
    }

    // [spec:drt:def:java.speller/test]
    @Test
    void aTextIsCorrectWhenEveryWordIs() {
        String right = "{\"index\": 0, \"word\": \"a\", \"is_correct\": true, \"suggestions\": []}";
        String wrong = right.replace("true", "false");
        Speller speller = echoingSpeller();
        try (speller) {
            assertTrue(speller.isCorrect("[" + right + "," + right + "]"));
            assertFalse(speller.isCorrect("[" + right + "," + wrong + "]"));
            assertTrue(speller.isCorrect("[]"));
        }
        assertTrue(speller.isClosed());
        assertThrows(IllegalStateException.class, () -> speller.isCorrect("[]"));
        assertThrows(IllegalStateException.class, () -> speller.check("[]"));
    }

    // [spec:drt:req:java.speller.budget/test]
    @Test
    void everySearchOfASpellerIsLimited() {
        assertEquals(30_000, Speller.DEFAULT_SEARCH_BUDGET);
        Map<String, Object> settings =
            Map.of("suggestions", "incorrect", "search_budget", 50_000, "max_concurrent_searches", 1);
        assertEquals(Map.of("speller", settings), Speller.config(Speller.Suggestions.INCORRECT, 50_000));
    }

    // [spec:drt:req:java.speller.checks/test]
    @Test
    void aCancelLeavesCheckingOnlyAlone() throws Exception {
        ExecutorService threads = Executors.newFixedThreadPool(2);
        // Its first output comes ten seconds after the input.
        Speller speller;
        try (Bundle bundle = Bundle.fromPath(fixture("trickle"))) {
            speller = new Speller(bundle);
        }
        try (speller) {
            Future<Boolean> checking = threads.submit(() -> speller.isCorrect("a"));
            Future<List<SpelledWord>> suggesting = threads.submit(() -> speller.check("a"));
            Thread.sleep(500);
            speller.cancel();
            assertThrows(Exception.class, () -> suggesting.get(5, TimeUnit.SECONDS));
            assertEquals(Optional.empty(), replaced(speller, threads));
            assertFalse(checking.isDone());
            assertTimeoutPreemptively(Duration.ofSeconds(5), speller::close);
            assertThrows(Exception.class, () -> checking.get(5, TimeUnit.SECONDS));
        } finally {
            threads.shutdownNow();
        }
    }

    /** What a text gives when it is cancelled as the latest one. */
    private static Optional<List<SpelledWord>> replaced(Speller speller, ExecutorService threads) throws Exception {
        Future<Optional<List<SpelledWord>>> latest = threads.submit(() -> speller.checkLatest("ab"));
        Thread.sleep(500);
        speller.cancel();
        return latest.get(5, TimeUnit.SECONDS);
    }

    // [spec:drt:def:java.cursor-context/test]
    @Test
    void theCursorsWordComesWithItsNeighbours() {
        CursorContext inside = CursorContext.at("Mun lean oaidnán bo", "azu ja guoli.");
        assertEquals("boazu", inside.current());
        assertEquals(Optional.of("oaidnán"), inside.firstBefore());
        assertEquals(Optional.of("lean"), inside.secondBefore());
        assertEquals(Optional.of("ja"), inside.firstAfter());
        assertEquals(Optional.of("guoli"), inside.secondAfter());

        CursorContext nowhere = CursorContext.at("", "");
        assertEquals("", nowhere.current());
        assertEquals(Optional.empty(), nowhere.firstBefore());
        assertEquals(Optional.empty(), nowhere.firstAfter());
    }

    // [spec:drt:def:java.pipeline+1/test]
    @Test
    void aPipelineTakesOneInputAfterAnother() {
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"));
             PipelineHandle pipeline = bundle.create()) {
            for (int i = 0; i < 5; i++) {
                assertDisambiguated(pipeline.forward(INPUT).string());
            }
        }
    }

    // [spec:drt:def:java.bundle+1/test]
    @Test
    void runStartsThePipelineForOneInput() {
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"))) {
            assertDisambiguated(bundle.run(INPUT).string());
            assertDisambiguated(bundle.run(INPUT, Map.of("cg", Map.of())).string());
        }
    }

    // [spec:drt:def:java.bundle+1/test]
    @Test
    void theConfigurationNamesCommands() {
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"));
             PipelineHandle pipeline = bundle.create(Map.of("cg", Map.of()))) {
            assertDisambiguated(pipeline.forward(INPUT).string());
        }
    }

    // [spec:drt:req:java.memory+1/test]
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

    // [spec:drt:def:java.pipeline+1/test]
    @Test
    void theLatestInputReplacesTheOneBefore() throws Exception {
        ExecutorService threads = Executors.newFixedThreadPool(2);
        // Its first output comes ten seconds after the input.
        try (Bundle bundle = Bundle.fromPath(fixture("trickle"));
             PipelineHandle pipeline = bundle.create()) {
            Future<Optional<PipelineResponse>> first = threads.submit(() -> pipeline.forwardLatest("b"));
            Thread.sleep(500);
            Future<Optional<PipelineResponse>> second = threads.submit(() -> pipeline.forwardLatest("bo"));
            assertEquals(Optional.empty(), first.get(5, TimeUnit.SECONDS));
            Thread.sleep(500);
            assertFalse(second.isDone());
            pipeline.cancel();
            assertEquals(Optional.empty(), second.get(5, TimeUnit.SECONDS));
        } finally {
            threads.shutdownNow();
        }
        try (Bundle bundle = Bundle.fromPath(fixture("cg3"));
             PipelineHandle pipeline = bundle.create()) {
            assertDisambiguated(pipeline.forwardLatest(INPUT).get().string());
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

    // [spec:drt:def:java.bundle+1/test]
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
    // [spec:drt:def:java.bundle+1/test]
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

    // [spec:drt:def:java.pipeline+1/test]
    @Test
    void anOutputReadsAsJson() {
        PipelineResponse response = new PipelineResponse("{\"a\": [1, 2]}".getBytes(java.nio.charset.StandardCharsets.UTF_8));
        assertEquals(Map.of("a", List.of(1, 2)), response.json());
        assertThrows(DivvunRuntimeException.class, () -> new PipelineResponse(new byte[] {'x'}).json());
    }
}
