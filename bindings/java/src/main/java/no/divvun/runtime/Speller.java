package no.divvun.runtime;

import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Optional;

// [spec:drt:def:java.speller]
// [spec:drt:req:java.speller.checks]
// [spec:drt:req:java.speller.budget]
/**
 * The speller of a proofing bundle, which says of each word of a text whether
 * it is correct, and suggests corrections. It takes a bundle loaded with its
 * {@code speller} pipeline:
 *
 * <pre>{@code
 * Speller speller;
 * try (Bundle bundle = Bundle.fromBox(box, "share/divvun/proofing/se.drb", "speller")) {
 *     speller = new Speller(bundle);
 * }
 * }</pre>
 *
 * <p>Any number of threads may use one at once. It looks for the suggestions
 * of one word at a time, whichever thread asks, and
 * {@link #isCorrect(String)} never waits for that, which takes far longer
 * than checking a word does.
 *
 * <p>A speller holds the bundle's models, open and mapped, until it is
 * closed, whether or not the bundle is closed before.
 */
public final class Speller implements AutoCloseable {
    /**
     * Which words of a text get suggestions. Looking for them takes many
     * times as long as checking the word.
     */
    public enum Suggestions {
        /** Every word, correct or not. */
        ALL("all"),
        /** The words that are not correct. */
        INCORRECT("incorrect"),
        /** No word: the text is checked and no more. */
        NONE("none");

        private final String setting;

        Suggestions(String setting) {
            this.setting = setting;
        }
    }

    /**
     * How far a search for suggestions goes unless it is told otherwise.
     * Without a limit, one search of a language with long words can take
     * hundreds of megabytes, more than a phone may give a keyboard.
     */
    public static final int DEFAULT_SEARCH_BUDGET = 30_000;

    private final PipelineHandle suggesting;
    private final PipelineHandle checking;

    /**
     * Starts the speller of a bundle, with suggestions for the words that are
     * not correct, searched for within {@link #DEFAULT_SEARCH_BUDGET}.
     *
     * @param bundle a bundle loaded with its {@code speller} pipeline, which
     *     may then be closed
     * @throws DivvunRuntimeException if the pipeline does not start
     * @throws IllegalStateException if the bundle is closed
     */
    public Speller(Bundle bundle) {
        this(bundle, Suggestions.INCORRECT);
    }

    /**
     * Starts the speller of a bundle, with suggestions searched for within
     * {@link #DEFAULT_SEARCH_BUDGET}.
     *
     * @param bundle a bundle loaded with its {@code speller} pipeline, which
     *     may then be closed
     * @param suggestions which words {@link #check(String)} and
     *     {@link #checkLatest(String)} suggest corrections of
     * @throws DivvunRuntimeException if the pipeline does not start
     * @throws IllegalStateException if the bundle is closed
     */
    public Speller(Bundle bundle, Suggestions suggestions) {
        this(bundle, suggestions, DEFAULT_SEARCH_BUDGET);
    }

    /**
     * Starts the speller of a bundle.
     *
     * @param bundle a bundle loaded with its {@code speller} pipeline, which
     *     may then be closed
     * @param suggestions which words {@link #check(String)} and
     *     {@link #checkLatest(String)} suggest corrections of
     * @param searchBudget the most steps the search for one word's
     *     suggestions takes before it settles for those it has found; more
     *     steps find more of the suggestions far from the word, and take more
     *     memory and time
     * @throws DivvunRuntimeException if the pipeline does not start
     * @throws IllegalStateException if the bundle is closed
     */
    public Speller(Bundle bundle, Suggestions suggestions, int searchBudget) {
        Objects.requireNonNull(bundle, "bundle");
        Objects.requireNonNull(suggestions, "suggestions");
        // The two share the models the bundle has loaded.
        suggesting = bundle.create(config(suggestions, searchBudget));
        try {
            checking = bundle.create(config(Suggestions.NONE, searchBudget));
        } catch (RuntimeException e) {
            suggesting.close();
            throw e;
        }
    }

    /**
     * The configuration of the pipeline's one command, by its name. One
     * search at a time bounds the memory they take together: a text that a
     * later one replaces while it waits its turn is never searched for.
     */
    static Map<String, ?> config(Suggestions suggestions, int searchBudget) {
        Map<String, Object> settings = new HashMap<>();
        settings.put("suggestions", suggestions.setting);
        settings.put("search_budget", searchBudget);
        settings.put("max_concurrent_searches", 1);
        return Collections.singletonMap("speller", settings);
    }

    /**
     * Checks each word of {@code text}, and suggests corrections.
     *
     * @param text the text, or a single word
     * @return the words, in order; punctuation and spaces are not words, so a
     *     text of nothing else gives none
     * @throws DivvunRuntimeException if the speller fails, or the text is
     *     cancelled
     * @throws IllegalStateException if the speller is closed, or closing
     */
    public List<SpelledWord> check(String text) {
        Objects.requireNonNull(text, "text");
        return SpelledWord.parse(suggesting.forward(text));
    }

    /**
     * Checks {@code text} as {@link #check(String)} does, in place of every
     * text given to either before it: those still being checked are
     * cancelled. This is for the word being typed, which each letter makes a
     * new word of. Call it from any thread, with the text as it is.
     *
     * @param text the text, or a single word
     * @return the words, or nothing if a later call took this one's place, or
     *     {@link #cancel()} or {@link #close()} cancelled it
     * @throws DivvunRuntimeException if the speller fails
     * @throws IllegalStateException if the speller is closed, or closing
     */
    public Optional<List<SpelledWord>> checkLatest(String text) {
        Objects.requireNonNull(text, "text");
        return suggesting.forwardLatest(text).map(SpelledWord::parse);
    }

    /**
     * Whether the speller accepts every word of {@code text}, without looking
     * for suggestions.
     *
     * @param text a single word, or a text
     * @return true if no word of it is misspelt, as when it has none
     * @throws DivvunRuntimeException if the speller fails
     * @throws IllegalStateException if the speller is closed, or closing
     */
    public boolean isCorrect(String text) {
        Objects.requireNonNull(text, "text");
        for (SpelledWord word : SpelledWord.parse(checking.forward(text))) {
            if (!word.isCorrect()) {
                return false;
            }
        }
        return true;
    }

    /**
     * Cancels every text being checked, so that each {@link #check(String)}
     * still waiting throws, and each {@link #checkLatest(String)} returns
     * nothing. The speller stays ready for the next, and
     * {@link #isCorrect(String)} is left alone.
     *
     * @throws IllegalStateException if the speller is closed
     */
    public void cancel() {
        suggesting.cancel();
    }

    /**
     * Cancels every text being checked, then stops the speller and frees its
     * models, unless another pipeline of the bundle or the bundle itself
     * still holds them. Closing it again does nothing.
     */
    @Override
    public void close() {
        suggesting.close();
        checking.close();
    }

    /**
     * Whether {@link #close()} has been called.
     *
     * @return true once the speller is closed
     */
    public boolean isClosed() {
        return checking.isClosed();
    }
}
