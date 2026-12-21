package no.divvun.runtime;

import android.util.JsonReader;
import android.util.JsonWriter;
import android.util.MalformedJsonException;

import java.io.IOException;
import java.io.StringReader;
import java.io.StringWriter;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

// [spec:drt:req:java.json]
// [spec:drt:req:java.response-pure]
/**
 * JSON as the Android package reads and writes it, with Android's own
 * classes. The desktop package has a {@code Json} of its own with the same
 * methods, on Jackson ({@code bindings/java/src/jackson}).
 */
final class Json {
    private Json() {}

    /**
     * Writes {@code value}, which a failure calls {@code what}: a
     * {@code Map}, {@code Iterable}, {@code String}, {@code Number},
     * {@code Boolean}, or null.
     *
     * @throws IllegalArgumentException if it holds anything else
     */
    static String write(String what, Object value) {
        StringWriter text = new StringWriter();
        try (JsonWriter writer = new JsonWriter(text)) {
            // Any value may stand alone, which only a lenient writer allows.
            writer.setLenient(true);
            write(writer, value);
        } catch (IOException | IllegalArgumentException e) {
            throw new IllegalArgumentException("the " + what + " cannot be written as JSON: " + e.getMessage(), e);
        }
        return text.toString();
    }

    private static void write(JsonWriter writer, Object value) throws IOException {
        if (value == null) {
            writer.nullValue();
        } else if (value instanceof Map) {
            writer.beginObject();
            for (Map.Entry<?, ?> member : ((Map<?, ?>) value).entrySet()) {
                writer.name(String.valueOf(member.getKey()));
                write(writer, member.getValue());
            }
            writer.endObject();
        } else if (value instanceof Iterable) {
            writer.beginArray();
            for (Object item : (Iterable<?>) value) {
                write(writer, item);
            }
            writer.endArray();
        } else if (value instanceof Boolean) {
            writer.value((Boolean) value);
        } else if (value instanceof Number) {
            double number = ((Number) value).doubleValue();
            if (Double.isNaN(number) || Double.isInfinite(number)) {
                throw new IllegalArgumentException(value + " is not a number JSON has");
            }
            writer.value((Number) value);
        } else if (value instanceof CharSequence) {
            writer.value(value.toString());
        } else {
            throw new IllegalArgumentException("it holds a " + value.getClass().getName());
        }
    }

    /**
     * Reads {@code json} as a {@code type}, which must be a class whose
     * instances JSON is read into: {@code Map}, {@code List},
     * {@code String}, {@code Number}, {@code Boolean}, or {@code Object} for
     * whichever it is.
     *
     * @throws IOException if it is not JSON, or is no {@code type}
     */
    static <T> T read(byte[] json, Class<T> type) throws IOException {
        // The reader takes only an object or an array on its own, so the
        // text is read as the one item of an array.
        String text = "[" + new String(json, StandardCharsets.UTF_8) + "\n]";
        Object value;
        try (JsonReader reader = new JsonReader(new StringReader(text))) {
            reader.beginArray();
            value = read(reader);
            reader.endArray();
        } catch (IllegalStateException | NumberFormatException e) {
            throw new MalformedJsonException(e.getMessage());
        }
        if (value != null && !type.isInstance(value)) {
            throw new IOException("a " + value.getClass().getSimpleName() + " is no " + type.getSimpleName());
        }
        return type.cast(value);
    }

    private static Object read(JsonReader reader) throws IOException {
        switch (reader.peek()) {
            case BEGIN_OBJECT:
                Map<String, Object> members = new LinkedHashMap<>();
                reader.beginObject();
                while (reader.hasNext()) {
                    members.put(reader.nextName(), read(reader));
                }
                reader.endObject();
                return members;
            case BEGIN_ARRAY:
                List<Object> items = new ArrayList<>();
                reader.beginArray();
                while (reader.hasNext()) {
                    items.add(read(reader));
                }
                reader.endArray();
                return items;
            case STRING:
                return reader.nextString();
            case NUMBER:
                return number(reader.nextString());
            case BOOLEAN:
                return reader.nextBoolean();
            case NULL:
                reader.nextNull();
                return null;
            default:
                throw new MalformedJsonException("a value, not " + reader.peek());
        }
    }

    /** An {@code Integer} if it is a whole number that fits, else a {@code Long}, else a {@code Double}. */
    private static Number number(String digits) {
        if (digits.matches("-?\\d{1,18}")) {
            long whole = Long.parseLong(digits);
            if (whole == (int) whole) {
                return (int) whole;
            }
            return whole;
        }
        return Double.valueOf(digits);
    }
}
