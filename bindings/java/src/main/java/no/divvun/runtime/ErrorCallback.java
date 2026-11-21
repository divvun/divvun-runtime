package no.divvun.runtime;

import com.sun.jna.Callback;
import com.sun.jna.Pointer;

import no.divvun.runtime.internal.SizeT;

/** The C ABI's {@code error_callback_t}: a UTF-8 message and its length. */
interface ErrorCallback extends Callback {
    void invoke(Pointer message, SizeT length);
}
