package no.divvun.runtime;

import com.sun.jna.Callback;
import com.sun.jna.Pointer;

import no.divvun.runtime.internal.SizeT;

/**
 * The C ABI's {@code error_callback_t}: a UTF-8 message, its length, and the
 * context the call was given, handed back untouched.
 */
interface ErrorCallback extends Callback {
    void invoke(Pointer message, SizeT length, Pointer context);
}
