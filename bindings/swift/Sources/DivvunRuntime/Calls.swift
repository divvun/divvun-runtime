// [spec:drt:req:swift.c-module]
@_implementationOnly import CDivvunRuntime
import Foundation

private let failureKey = "no.divvun.runtime.failure"

// [spec:drt:req:swift.errors]
/// The error callback every call passes. The library calls it on the calling
/// thread before the call returns, so the message waits in the thread's
/// dictionary for ``call(_:)`` to throw. A C function pointer captures
/// nothing, which is why the message cannot go anywhere more local.
private let reportFailure: error_callback_t = { message, length in
    let text: String
    if let message = message {
        text = String(decoding: UnsafeRawBufferPointer(start: message, count: Int(length)), as: UTF8.self)
    } else {
        text = "unknown error"
    }
    Thread.current.threadDictionary[failureKey] = text
}

// [spec:drt:req:swift.errors]
/// Runs `body` with the error callback, and throws the error the library
/// reported during it, if any.
func call<T>(_ body: (error_callback_t) throws -> T) throws -> T {
    let thread = Thread.current.threadDictionary
    thread.removeObject(forKey: failureKey)
    let result = try body(reportFailure)
    if let message = thread[failureKey] as? String {
        thread.removeObject(forKey: failureKey)
        throw DivvunRuntimeError(message: message)
    }
    return result
}

// [spec:drt:req:swift.memory]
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

// [spec:drt:req:swift.memory]
/// Runs `body` with `config` as the JSON object the library takes, or with
/// no slice when it is empty.
func withConfig<T>(_ config: [String: Any], _ body: (rust_slice_t) throws -> T) throws -> T {
    if config.isEmpty {
        return try body(rust_slice_t(data: nil, len: 0))
    }
    return try withSlice(try json(config), body)
}

// [spec:drt:req:swift.errors]
func json(_ value: Any) throws -> String {
    guard JSONSerialization.isValidJSONObject(value) else {
        throw DivvunRuntimeError(message: "the value cannot be written as JSON: \(value)")
    }
    let data = try JSONSerialization.data(withJSONObject: value, options: [])
    return String(decoding: data, as: UTF8.self)
}

// [spec:drt:req:swift.memory]
/// A copy of bytes the library returned, which it then frees.
func take(_ slice: rust_slice_t) -> Data {
    defer { DRT_Vec_drop(slice) }
    guard let data = slice.data, slice.len > 0 else {
        return Data()
    }
    return Data(bytes: data, count: Int(slice.len))
}

// [spec:drt:req:swift.errors]
/// The JSON the library returned, read as `type`.
func decode<T: Decodable>(_ type: T.Type, from data: Data) throws -> T {
    do {
        return try JSONDecoder().decode(type, from: data)
    } catch {
        throw DivvunRuntimeError(message: "the library returned JSON this binding cannot read: \(error)")
    }
}
