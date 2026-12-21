package no.divvun.runtime.internal;

import com.sun.jna.Memory;
import com.sun.jna.Pointer;
import com.sun.jna.Structure;

import java.nio.charset.StandardCharsets;

/**
 * The C ABI's {@code rust_slice_t}, passed and returned by value: a pointer
 * to bytes and their length. JNA creates the ones the library returns, so
 * the class is public, but it is not part of the binding's API.
 */
@Structure.FieldOrder({"data", "len"})
public class RustSlice extends Structure implements Structure.ByValue {
    /** The first byte, or null. */
    public Pointer data;

    /** How many bytes there are. */
    public SizeT len;

    /** An empty slice whose data is null, which JNA fills in. */
    public RustSlice() {
        len = new SizeT();
    }

    // [spec:drt:req:java.memory+1]
    /**
     * A slice of a copy of {@code text} as UTF-8, in memory that lives as
     * long as the slice. Its data is never null, even when the text is
     * empty: the library reads null as no string at all.
     *
     * @param text the text
     * @return the slice
     */
    public static RustSlice of(String text) {
        byte[] bytes = text.getBytes(StandardCharsets.UTF_8);
        Memory memory = new Memory(Math.max(bytes.length, 1));
        memory.write(0, bytes, 0, bytes.length);
        RustSlice slice = new RustSlice();
        slice.data = memory;
        slice.len = new SizeT(bytes.length);
        return slice;
    }

    // [spec:drt:req:java.memory+1]
    /**
     * A slice whose data is null, which a parameter the library declares
     * optional reads as none.
     *
     * @return the slice
     */
    public static RustSlice none() {
        return new RustSlice();
    }

    /**
     * A copy of the bytes.
     *
     * @return the bytes, empty when the data is null
     */
    public byte[] toByteArray() {
        long length = len.longValue();
        if (data == null || length == 0) {
            return new byte[0];
        }
        return data.getByteArray(0, Math.toIntExact(length));
    }
}
