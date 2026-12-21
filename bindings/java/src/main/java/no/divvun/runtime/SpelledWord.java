package no.divvun.runtime;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Objects;

// [spec:drt:def:java.speller]
/** What a {@link Speller} found of one word of a text. */
public final class SpelledWord {
    private final int index;
    private final String word;
    private final boolean correct;
    private final List<Suggestion> suggestions;

    private SpelledWord(Fields fields) {
        index = fields.get("index").integer();
        word = fields.get("word").string();
        correct = fields.get("is_correct").bool();
        List<Suggestion> found = new ArrayList<>();
        for (Fields suggestion : fields.get("suggestions").list()) {
            found.add(new Suggestion(suggestion));
        }
        suggestions = Collections.unmodifiableList(found);
    }

    static List<SpelledWord> parse(PipelineResponse response) {
        List<SpelledWord> words = new ArrayList<>();
        for (Fields word : response.fields().list()) {
            words.add(new SpelledWord(word));
        }
        return words;
    }

    /**
     * Where the word starts in the text, in bytes of UTF-8.
     * {@link #startIn(String)} gives its place in a Java string.
     *
     * @return the byte the word starts at
     */
    public int index() {
        return index;
    }

    /**
     * The word, in the case the text has it in.
     *
     * @return the word
     */
    public String word() {
        return word;
    }

    /**
     * Whether the speller accepts the word.
     *
     * @return true if it does
     */
    public boolean isCorrect() {
        return correct;
    }

    /**
     * What the speller suggests in place of the word, best first. There are
     * none for a word the speller was not asked for suggestions of.
     *
     * @return the suggestions, which cannot be changed
     */
    public List<Suggestion> suggestions() {
        return suggestions;
    }

    /**
     * Where the word starts in the text the speller was given, as
     * {@link String#substring(int, int)} counts: the word is the
     * {@code word().length()} characters from there.
     *
     * @param text that text
     * @return the index of the word's first character in it, or -1 if
     *     {@code text} does not hold the word there, and so is another text
     */
    public int startIn(String text) {
        Objects.requireNonNull(text, "text");
        int bytes = 0;
        int start = 0;
        while (bytes < index && start < text.length()) {
            int next = text.offsetByCodePoints(start, 1);
            bytes += text.substring(start, next).getBytes(StandardCharsets.UTF_8).length;
            start = next;
        }
        return bytes == index && text.startsWith(word, start) ? start : -1;
    }

    /**
     * The word, whether it is correct, and its suggestions, for a log.
     *
     * @return the word as text
     */
    @Override
    public String toString() {
        return word + (correct ? " (correct) " : " (not correct) ") + suggestions;
    }

    /** A correction the speller suggests. */
    public static final class Suggestion {
        private final String value;
        private final float weight;

        private Suggestion(Fields fields) {
            value = fields.get("value").string();
            weight = fields.get("weight").number();
        }

        /**
         * The suggested word.
         *
         * @return the word
         */
        public String value() {
            return value;
        }

        /**
         * How far the suggestion is from the word, and how rare it is.
         *
         * @return the weight: lower is better
         */
        public float weight() {
            return weight;
        }

        /**
         * The suggested word and its weight, for a log.
         *
         * @return the suggestion as text
         */
        @Override
        public String toString() {
            return value + " " + weight;
        }
    }
}
