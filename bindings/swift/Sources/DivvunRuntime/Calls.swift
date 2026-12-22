// [spec:drt:req:swift.c-module+2]
internal import CDivvunRuntime
import Foundation

// [spec:drt:req:swift.errors+1]
/// Where the error callback leaves the message of a call that failed.
private final class Failure {
    var message: String?
}

// [spec:drt:req:swift.errors+1]
/// The error callback every call passes, with the call's ``Failure`` as its
/// context. The library hands the context back untouched, which is how this
/// function, a C function pointer that captures nothing, finds where to leave
/// the message.
private let reportFailure: error_callback_t = { message, length, context in
    guard let context = context else {
        return
    }
    let failure = Unmanaged<Failure>.fromOpaque(context).takeUnretainedValue()
    if let message = message {
        failure.message = String(decoding: UnsafeBufferPointer(start: message, count: Int(length)), as: UTF8.self)
    } else {
        failure.message = "unknown error"
    }
}

// [spec:drt:req:swift.errors+1]
/// Runs `body` with the error callback and the context to pass with it, and
/// throws the error the library reported during it, if any.
func call<T>(_ body: (error_callback_t, UnsafeMutableRawPointer) throws -> T) throws -> T {
    let failure = Failure()
    let result = try withExtendedLifetime(failure) {
        try body(reportFailure, Unmanaged.passUnretained(failure).toOpaque())
    }
    if let message = failure.message {
        throw DivvunRuntimeError(message: message)
    }
    return result
}

// [spec:drt:req:swift.memory+1]
/// Runs `body` with `string` as a slice of UTF-8 that lives for the call.
/// Its data is never null, even for an empty string: the library reads null
/// as no string at all.
func withSlice<T>(_ string: String, _ body: (rust_slice_t) throws -> T) rethrows -> T {
    var bytes = Array(string.utf8)
    let length = bytes.count
    if bytes.isEmpty {
        bytes.append(0)
    }
    return try bytes.withUnsafeMutableBytes { buffer in
        try body(rust_slice_t(data: buffer.baseAddress, len: rust_usize_t(length)))
    }
}

// [spec:drt:req:swift.memory+1]
/// As ``withSlice(_:_:)``, for an argument the library lets be absent: nil
/// crosses with null data, which an empty string never has.
func withOptionalSlice<T>(_ string: String?, _ body: (rust_slice_t) throws -> T) rethrows -> T {
    guard let string = string else {
        return try body(rust_slice_t(data: nil, len: 0))
    }
    return try withSlice(string, body)
}

// [spec:drt:req:swift.memory+1]
/// Runs `body` with `config` as the JSON object the library takes, or with
/// no slice when it is empty.
func withConfig<T>(_ config: [String: Any], _ body: (rust_slice_t) throws -> T) throws -> T {
    try withOptionalSlice(config.isEmpty ? nil : try json(config), body)
}

// [spec:drt:req:swift.errors+1]
func json(_ value: Any) throws -> String {
    guard JSONSerialization.isValidJSONObject(value) else {
        throw DivvunRuntimeError(message: "the value cannot be written as JSON: \(value)")
    }
    let data = try JSONSerialization.data(withJSONObject: value, options: [])
    return String(decoding: data, as: UTF8.self)
}

// [spec:drt:req:swift.memory+1]
/// A copy of bytes the library returned, which it then frees.
func take(_ slice: rust_slice_t) -> Data {
    defer { DRT_Vec_drop(slice) }
    guard let data = slice.data, slice.len > 0 else {
        return Data()
    }
    return Data(bytes: data, count: Int(slice.len))
}

// [spec:drt:req:swift.errors+1]
/// The JSON the library returned, read as `type`.
func decode<T: Decodable>(_ type: T.Type, from data: Data) throws -> T {
    do {
        return try JSONDecoder().decode(type, from: data)
    } catch {
        throw DivvunRuntimeError(message: "the library returned JSON this binding cannot read: \(error)")
    }
}
