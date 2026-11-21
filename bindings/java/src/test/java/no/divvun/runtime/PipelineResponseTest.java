package no.divvun.runtime;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;

import java.io.IOException;
import java.io.InputStream;
import java.lang.reflect.Constructor;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

import org.junit.jupiter.api.Test;

class PipelineResponseTest {
    /**
     * Defines the binding's classes afresh, so that none is initialised yet,
     * and has no JNA: a class that would load the native library cannot be
     * linked.
     */
    private static final class WithoutJna extends ClassLoader {
        final Set<String> defined = ConcurrentHashMap.newKeySet();

        WithoutJna() {
            super(PipelineResponseTest.class.getClassLoader());
        }

        @Override
        protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
            if (name.startsWith("com.sun.jna.")) {
                throw new ClassNotFoundException(name);
            }
            if (!name.startsWith("no.divvun.runtime.")) {
                return super.loadClass(name, resolve);
            }
            synchronized (getClassLoadingLock(name)) {
                Class<?> loaded = findLoadedClass(name);
                if (loaded == null) {
                    byte[] bytes;
                    try (InputStream in = getParent().getResourceAsStream(name.replace('.', '/') + ".class")) {
                        if (in == null) {
                            throw new ClassNotFoundException(name);
                        }
                        bytes = in.readAllBytes();
                    } catch (IOException e) {
                        throw new ClassNotFoundException(name, e);
                    }
                    loaded = defineClass(name, bytes, 0, bytes.length);
                    defined.add(name);
                }
                if (resolve) {
                    resolveClass(loaded);
                }
                return loaded;
            }
        }
    }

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
