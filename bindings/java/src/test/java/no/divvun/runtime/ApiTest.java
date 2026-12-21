package no.divvun.runtime;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.File;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.net.URISyntaxException;
import java.nio.file.Paths;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeSet;

import com.sun.jna.Native;
import com.sun.jna.NativeLibrary;

import org.junit.jupiter.api.Test;

import no.divvun.runtime.internal.RustSlice;
import no.divvun.runtime.internal.SizeT;

class ApiTest {
    private static String fixture(String name) {
        try {
            return Paths.get(ApiTest.class.getResource("/" + name).toURI()).toString();
        } catch (URISyntaxException e) {
            throw new IllegalStateException(e);
        }
    }

    /** The top-level classes compiled into the package of {@code type}. */
    private static Set<Class<?>> classesBeside(Class<?> type) throws Exception {
        File dir = new File(type.getResource(type.getSimpleName() + ".class").toURI()).getParentFile();
        Set<Class<?>> classes = new java.util.HashSet<>();
        for (String name : dir.list()) {
            if (name.endsWith(".class") && !name.contains("$") && !name.startsWith("package-info")) {
                String binary = type.getPackageName() + "." + name.substring(0, name.length() - 6);
                classes.add(Class.forName(binary, false, type.getClassLoader()));
            }
        }
        return classes;
    }

    private static Set<String> publicNames(Set<Class<?>> classes) {
        Set<String> names = new TreeSet<>();
        for (Class<?> type : classes) {
            if (Modifier.isPublic(type.getModifiers())) {
                names.add(type.getSimpleName());
            }
        }
        return names;
    }

    // [spec:drt:def:java+2/test]
    @Test
    void theApiIsSevenPublicTypes() throws Exception {
        Set<Class<?>> api = classesBeside(Bundle.class);
        assertEquals(
                Set.of("Bundle", "CursorContext", "DivvunRuntimeException", "PipelineHandle",
                        "PipelineResponse", "SpelledWord", "Speller"),
                publicNames(api));
        Set<String> all = new TreeSet<>();
        api.forEach(type -> all.add(type.getSimpleName()));
        assertTrue(all.containsAll(List.of("DivvunRuntimeLibrary", "ErrorCallback", "Calls", "Fields", "Json", "Handle")), all.toString());

        assertEquals(Set.of("RustSlice", "SizeT"), publicNames(classesBeside(RustSlice.class)));
        assertTrue(com.sun.jna.Structure.ByValue.class.isAssignableFrom(RustSlice.class));
        assertEquals(Native.SIZE_T_SIZE, Native.getNativeSize(SizeT.class, new SizeT()));
    }

    private static void assertNullRefused(String argument, Runnable call) {
        NullPointerException error = assertThrows(NullPointerException.class, call::run);
        assertEquals(argument, error.getMessage());
    }

    /** Calls the static {@code method} of {@code Bundle}, as {@code loader} defines it. */
    private static Object callStatic(ClassLoader loader, String method, Object... args) throws Throwable {
        Class<?> bundle = loader.loadClass(Bundle.class.getName());
        Class<?>[] types = new Class<?>[args.length];
        java.util.Arrays.fill(types, String.class);
        Method m = bundle.getMethod(method, types);
        try {
            return m.invoke(null, args);
        } catch (InvocationTargetException e) {
            throw e.getCause();
        }
    }

    // [spec:drt:req:java.bundle.null-arguments+1/test]
    @Test
    void nullArgumentsAreRefusedBeforeTheLibrary() throws Throwable {
        WithoutJna loader = new WithoutJna();
        String[][] calls = {
            {"fromBundle", null, "path"},
            {"fromPath", null, "path"},
            {"metadataKeys", null, "path"},
        };
        String[][] named = {
            {"fromBundle", null, "speller", "path"},
            {"fromBundle", "se.drb", null, "pipeline"},
            {"fromBox", null, "se.drb", "path"},
            {"fromBox", "package.pkt.box", null, "member"},
        };
        for (String[] call : named) {
            NullPointerException error = assertThrows(NullPointerException.class,
                    () -> callStatic(loader, call[0], call[1], call[2]));
            assertEquals(call[3], error.getMessage(), call[0]);
        }
        NullPointerException pipeline = assertThrows(NullPointerException.class,
                () -> callStatic(loader, "fromBox", "package.pkt.box", "se.drb", null));
        assertEquals("pipeline", pipeline.getMessage());
        assertNullRefused("before", () -> CursorContext.at(null, ""));
        assertNullRefused("after", () -> CursorContext.at("", null));
        for (String[] call : calls) {
            NullPointerException error = assertThrows(NullPointerException.class,
                    () -> callStatic(loader, call[0], (Object) call[1]));
            assertEquals(call[2], error.getMessage(), call[0]);
        }
        NullPointerException path = assertThrows(NullPointerException.class,
                () -> callStatic(loader, "metadata", null, "name"));
        assertEquals("path", path.getMessage());
        NullPointerException key = assertThrows(NullPointerException.class,
                () -> callStatic(loader, "metadata", "bundle.drb", null));
        assertEquals("key", key.getMessage());
        assertFalse(loader.defined.contains(Calls.class.getName()), "Calls was loaded");

        try (Bundle bundle = Bundle.fromPath(fixture("cg3"))) {
            assertNullRefused("input", () -> bundle.run(null));
            assertNullRefused("input", () -> bundle.run(null, Map.of()));
            assertNullRefused("locales", () -> bundle.errorPreferences(null));
            assertNullRefused("word", () -> bundle.isCorrect(null));
            assertTrue(bundle.run("\"<a>\"\n\t\"a\" N\n", null).string().contains("\"a\" N"));
        }
    }

    // [spec:drt:req:java.library/test]
    @Test
    void libraryLoadsByBareNameWhenFirstUsed() throws Throwable {
        WithoutJna loader = new WithoutJna();
        Class<?> bundle = loader.loadClass(Bundle.class.getName());
        Class.forName(bundle.getName(), true, loader);
        assertFalse(loader.defined.contains(DivvunRuntimeLibrary.class.getName()), "loaded with Bundle");

        try (Bundle used = Bundle.fromPath(fixture("cg3"))) {
            assertFalse(used.isClosed());
            File file = NativeLibrary.getInstance("divvun_runtime").getFile();
            assertEquals(System.mapLibraryName("divvun_runtime"), file.getName());
            File dir = new File(System.getProperty("jna.library.path"));
            assertEquals(dir.getCanonicalFile(), file.getParentFile().getCanonicalFile());
        }
    }
}
