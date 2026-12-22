package no.divvun.runtime;

import java.util.Objects;
import java.util.Optional;

import no.divvun.runtime.internal.RustSlice;

// [spec:drt:def:java.cursor-context]
/**
 * The word at the cursor in a text, and the two nearest words on each side of
 * it. Punctuation and spaces are not words.
 */
public final class CursorContext {
    private final String current;
    private final Optional<String> firstBefore;
    private final Optional<String> secondBefore;
    private final Optional<String> firstAfter;
    private final Optional<String> secondAfter;

    private CursorContext(Fields fields) {
        current = fields.get("current").string();
        firstBefore = fields.get("first_before").optionalString();
        secondBefore = fields.get("second_before").optionalString();
        firstAfter = fields.get("first_after").optionalString();
        secondAfter = fields.get("second_after").optionalString();
    }

    // [spec:drt:req:java.bundle.null-arguments+1]
    /**
     * Finds the words at a cursor, such as from an {@code InputConnection}'s
     * {@code getTextBeforeCursor} and {@code getTextAfterCursor}.
     *
     * @param before the text before the cursor
     * @param after the text after the cursor
     * @return the words
     * @throws DivvunRuntimeException if the runtime fails
     */
    public static CursorContext at(String before, String after) {
        Objects.requireNonNull(before, "before");
        Objects.requireNonNull(after, "after");
        return new CursorContext(Fields.of(Calls.call(() -> Calls.take(
            Calls.LIB.DRT_cursorContext(RustSlice.of(before), RustSlice.of(after), Calls.ERROR, Calls.NO_CONTEXT)))));
    }

    /**
     * The word the cursor is in or beside, its parts before and after the
     * cursor joined.
     *
     * @return the word, or an empty string if the cursor is at no word
     */
    public String current() {
        return current;
    }

    /**
     * The nearest word before {@link #current()}.
     *
     * @return the word, or nothing if there is none
     */
    public Optional<String> firstBefore() {
        return firstBefore;
    }

    /**
     * The word before {@link #firstBefore()}.
     *
     * @return the word, or nothing if there is none
     */
    public Optional<String> secondBefore() {
        return secondBefore;
    }

    /**
     * The nearest word after {@link #current()}.
     *
     * @return the word, or nothing if there is none
     */
    public Optional<String> firstAfter() {
        return firstAfter;
    }

    /**
     * The word after {@link #firstAfter()}.
     *
     * @return the word, or nothing if there is none
     */
    public Optional<String> secondAfter() {
        return secondAfter;
    }
}
