package no.divvun.runtime;

import java.io.IOException;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

// [spec:drt:req:java.errors+1]
/**
 * The JSON the library returns, read into the binding's types: a parsed
 * value, and typed reads of it that throw a {@link DivvunRuntimeException}
 * for one of another shape.
 */
final class Fields {
    private final Object value;

    private Fields(Object value) {
        this.value = value;
    }

    static Fields of(byte[] json) {
        try {
            return new Fields(Json.read(json, Object.class));
        } catch (IOException e) {
            throw new DivvunRuntimeException("the library returned JSON this binding cannot read: " + e.getMessage(), e);
        }
    }

    private <T> T as(Class<T> type) {
        if (!type.isInstance(value)) {
            throw new DivvunRuntimeException("the library returned JSON this binding cannot read: not a "
                + type.getSimpleName() + ": " + value);
        }
        return type.cast(value);
    }

    /** The member {@code name} of an object, null if it has none. */
    Fields get(String name) {
        return new Fields(as(Map.class).get(name));
    }

    String string() {
        return as(String.class);
    }

    Optional<String> optionalString() {
        return value == null ? Optional.empty() : Optional.of(string());
    }

    boolean bool() {
        return as(Boolean.class);
    }

    int integer() {
        return as(Number.class).intValue();
    }

    float number() {
        return as(Number.class).floatValue();
    }

    List<Fields> list() {
        List<Fields> items = new ArrayList<>();
        for (Object item : as(List.class)) {
            items.add(new Fields(item));
        }
        return items;
    }

    List<String> strings() {
        List<String> strings = new ArrayList<>();
        for (Fields item : list()) {
            strings.add(item.string());
        }
        return strings;
    }

    /** An object of strings, in its order. */
    Map<String, String> stringsByName() {
        Map<String, String> strings = new LinkedHashMap<>();
        for (Object name : as(Map.class).keySet()) {
            strings.put((String) name, get((String) name).string());
        }
        return strings;
    }
}
