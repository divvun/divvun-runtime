package no.divvun.runtime;

import java.io.IOException;
import java.io.InputStream;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Defines the binding's classes afresh, so that none is initialised yet,
 * and has no JNA: a class that would load the native library cannot be
 * linked.
 */
final class WithoutJna extends ClassLoader {
    final Set<String> defined = ConcurrentHashMap.newKeySet();

    WithoutJna() {
        super(WithoutJna.class.getClassLoader());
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
