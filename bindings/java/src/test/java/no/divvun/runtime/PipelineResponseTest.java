package no.divvun.runtime;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;

import java.lang.reflect.Constructor;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;

import org.junit.jupiter.api.Test;

class PipelineResponseTest {
    // [spec:drt:req:java.response-pure/test]
    @Test
    void readingAResponseNeverLoadsTheLibrary() throws Exception {
        WithoutJna loader = new WithoutJna();
        Class<?> type = loader.loadClass(PipelineResponse.class.getName());
        Constructor<?> constructor = type.getDeclaredConstructor(byte[].class);
        constructor.setAccessible(true);
        byte[] bytes = "{\"errors\":[1]}".getBytes(StandardCharsets.UTF_8);
        Object response = constructor.newInstance(bytes);

        assertArrayEquals(bytes, (byte[]) type.getMethod("bytes").invoke(response));
        assertEquals("{\"errors\":[1]}", type.getMethod("string").invoke(response));
        assertEquals(Map.of("errors", List.of(1)), type.getMethod("json").invoke(response));
        assertEquals(Map.of("errors", List.of(1)), type.getMethod("json", Class.class).invoke(response, Map.class));
        assertFalse(loader.defined.contains(Calls.class.getName()), "Calls was loaded");
        assertFalse(loader.defined.contains(DivvunRuntimeLibrary.class.getName()), "the library's interface was loaded");
    }
}
