package no.divvun.runtime.internal;

import com.sun.jna.IntegerType;
import com.sun.jna.Native;

/**
 * C's {@code size_t}, Rust's {@code usize}: as wide as a pointer, which is
 * 32 bits on 32-bit Android. JNA creates the ones it reads, so the class is
 * public, but it is not part of the binding's API.
 */
public final class SizeT extends IntegerType {
    private static final long serialVersionUID = 1L;

    /** Zero. */
    public SizeT() {
        this(0);
    }

    /**
     * {@code value}, unsigned.
     *
     * @param value the value
     */
    public SizeT(long value) {
        super(Native.SIZE_T_SIZE, value, true);
    }
}
