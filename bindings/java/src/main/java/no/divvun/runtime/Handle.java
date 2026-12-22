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
 * the pointer is never freed while a call holds it. A call that begins once
 * closing has begun throws at once.
 */
final class Handle {
    private final ReentrantReadWriteLock lock = new ReentrantReadWriteLock();
    private final String name;
    private final Consumer<Pointer> free;
    private Pointer pointer;
    private volatile boolean closing;

    // [spec:drt:req:java.errors+1]
    Handle(String name, Pointer pointer, Consumer<Pointer> free) {
        if (pointer == null) {
            throw new DivvunRuntimeException("the library returned no " + name + ", and no error");
        }
        this.name = name;
        this.pointer = pointer;
        this.free = free;
    }

    IllegalStateException closed() {
        return new IllegalStateException("the " + name + " is closed");
    }

    // [spec:drt:req:java.close]
    <T> T use(Function<Pointer, T> body) {
        if (closing) {
            throw closed();
        }
        Lock read = lock.readLock();
        read.lock();
        try {
            if (closing || pointer == null) {
                throw closed();
            }
            return body.apply(pointer);
        } finally {
            read.unlock();
        }
    }

    // [spec:drt:req:java.close-cancels]
    /**
     * Runs {@code body} with the pointer, even while the handle is closing,
     * unless that means waiting: once the pointer is being freed, or is
     * freed, it does nothing.
     *
     * @return whether {@code body} ran
     */
    boolean tryUse(Consumer<Pointer> body) {
        Lock read = lock.readLock();
        if (!read.tryLock()) {
            return false;
        }
        try {
            if (pointer == null) {
                return false;
            }
            body.accept(pointer);
            return true;
        } finally {
            read.unlock();
        }
    }

    // [spec:drt:req:java.close]
    void close() {
        close(pointer -> { });
    }

    // [spec:drt:req:java.close]
    // [spec:drt:req:java.close-unmaps]
    // [spec:drt:req:java.close-cancels]
    /**
     * Frees the pointer once no call holds it, running {@code interrupt}
     * with it every 10 ms until then, so that the calls in progress end.
     */
    void close(Consumer<Pointer> interrupt) {
        closing = true;
        Lock write = lock.writeLock();
        boolean interrupted = false;
        // Polled for, so that a call that got past the closing check just
        // before it was set, and reached the library after the last
        // interrupt, is interrupted too.
        while (!write.tryLock()) {
            tryUse(interrupt);
            try {
                Thread.sleep(10);
            } catch (InterruptedException e) {
                interrupted = true;
            }
        }
        try {
            if (pointer != null) {
                free.accept(pointer);
                pointer = null;
            }
        } finally {
            write.unlock();
            if (interrupted) {
                Thread.currentThread().interrupt();
            }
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
