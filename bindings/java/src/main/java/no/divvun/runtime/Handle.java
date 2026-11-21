package no.divvun.runtime;

import com.sun.jna.Pointer;

import java.util.concurrent.locks.Lock;
import java.util.concurrent.locks.ReentrantReadWriteLock;
import java.util.function.Consumer;
import java.util.function.Function;

// [spec:drt:req:java.close]
/**
 * A pointer the library returned, and the function that frees it. Any
 * number of threads may use it at once; closing waits until none is, so
 * the pointer is never freed while a call holds it.
 */
final class Handle {
    private final ReentrantReadWriteLock lock = new ReentrantReadWriteLock();
    private final String name;
    private final Consumer<Pointer> free;
    private Pointer pointer;

    // [spec:drt:req:java.errors]
    Handle(String name, Pointer pointer, Consumer<Pointer> free) {
        if (pointer == null) {
            throw new DivvunRuntimeException("the library returned no " + name + ", and no error");
        }
        this.name = name;
        this.pointer = pointer;
        this.free = free;
    }

    // [spec:drt:req:java.close]
    <T> T use(Function<Pointer, T> body) {
        Lock read = lock.readLock();
        read.lock();
        try {
            if (pointer == null) {
                throw new IllegalStateException("the " + name + " is closed");
            }
            return body.apply(pointer);
        } finally {
            read.unlock();
        }
    }

    // [spec:drt:req:java.close]
    void close() {
        Lock write = lock.writeLock();
        write.lock();
        try {
            if (pointer != null) {
                free.accept(pointer);
                pointer = null;
            }
        } finally {
            write.unlock();
        }
    }

    boolean isClosed() {
        Lock read = lock.readLock();
        read.lock();
        try {
            return pointer == null;
        } finally {
            read.unlock();
        }
    }
}
