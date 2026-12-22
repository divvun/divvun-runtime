// [spec:drt:req:swift.c-module+2]
internal import CDivvunRuntime
import Foundation

// [spec:drt:def:swift+2]
// [spec:drt:def:swift.bundle+2]
// [spec:drt:req:swift.names]
/// A loaded pipeline bundle: a pipeline definition and the models and other
/// files its commands use.
///
/// A bundle is either a `.drb` archive, as `divvun-runtime bundle` writes
/// one, loaded with ``fromBundle(_:)``, or a directory holding
/// `pipeline.json` and an `assets` directory of the files it names, loaded
/// with ``fromPath(_:)``. Either way the bundle's default pipeline is the
/// one loaded. ``fromBundle(_:pipeline:)`` loads another pipeline of an
/// archive instead, and ``fromBundle(_:member:pipeline:)`` reads an archive
/// where it lies inside another, such as a package's box.
/// ``create(config:)`` starts the pipeline, and ``run(_:config:)`` runs one
/// input through it.
///
/// The bundle is freed, and its files are closed and unmapped, when the last
/// reference to it and to each pipeline started from it goes. To load a new
/// version of a bundle, load it beside the old one, and let go of the old.
/// Any number of threads may use a bundle at once.
public final class PipelineBundle: @unchecked Sendable {
    private let handle: UnsafeMutableRawPointer

    private init(handle: UnsafeMutableRawPointer) {
        self.handle = handle
    }

    // [spec:drt:req:swift.lifetime+2]
    deinit {
        DRT_Bundle_drop(handle)
    }

    /// Loads the default pipeline of the bundle archive (`.drb`) at `path`.
    ///
    /// - Parameter path: The archive's path.
    /// - Returns: The loaded bundle.
    /// - Throws: ``DivvunRuntimeError`` if the archive does not open, or its
    ///   pipeline does not load.
    public static func fromBundle(_ path: String) throws -> PipelineBundle {
        try load(path, DRT_Bundle_fromBundle)
    }

    /// Loads the pipeline `pipeline` of the bundle archive (`.drb`) at
    /// `path`, and no other: the default pipeline and its models are left
    /// alone.
    ///
    /// - Parameters:
    ///   - path: The archive's path.
    ///   - pipeline: The pipeline's name, such as `speller`.
    /// - Returns: The loaded bundle.
    /// - Throws: ``DivvunRuntimeError`` if the archive does not open, has no
    ///   such pipeline, or the pipeline does not load.
    public static func fromBundle(_ path: String, pipeline: String) throws -> PipelineBundle {
        try load(path, member: nil, pipeline: pipeline)
    }

    /// Loads one pipeline of a bundle archive (`.drb`) that lies inside
    /// another box archive, such as the box of an installed package.
    ///
    /// The bundle is read where it lies, its models memory-mapped from the
    /// box: nothing is extracted. The box must hold it uncompressed.
    ///
    /// - Parameters:
    ///   - path: The path of the box.
    ///   - member: The bundle's path in the box, such as
    ///     `share/divvun/proofing/se.drb`.
    ///   - pipeline: The pipeline's name, such as `speller`, or nil for the
    ///     bundle's default one. No other pipeline is loaded.
    /// - Returns: The loaded bundle.
    /// - Throws: ``DivvunRuntimeError`` if the box does not open, holds no
    ///   uncompressed bundle at `member`, or the bundle has no such pipeline
    ///   or it does not load.
    public static func fromBundle(
        _ path: String, member: String, pipeline: String? = nil
    ) throws -> PipelineBundle {
        try load(path, member: member, pipeline: pipeline)
    }

    /// Loads the default pipeline of an unpacked bundle: a directory holding
    /// `pipeline.json` and an `assets` directory of the files it names, or a
    /// file in that directory.
    ///
    /// - Parameter path: The directory's path, or a file's in it.
    /// - Returns: The loaded bundle.
    /// - Throws: ``DivvunRuntimeError`` if the pipeline does not load.
    public static func fromPath(_ path: String) throws -> PipelineBundle {
        try load(path, DRT_Bundle_fromPath)
    }

    private static func load(_ path: String, member: String?, pipeline: String?) throws -> PipelineBundle {
        try withOptionalSlice(member) { member in
            try withOptionalSlice(pipeline) { pipeline in
                try load(path) { path, error, context in
                    DRT_Bundle_fromArchive(path, member, pipeline, error, context)
                }
            }
        }
    }

    // [spec:drt:req:swift.errors+1]
    private static func load(
        _ path: String,
        _ open: (rust_slice_t, error_callback_t, UnsafeMutableRawPointer) -> bundle_handle_t?
    ) throws -> PipelineBundle {
        let handle = try withSlice(path) { path in
            try call { error, context in open(path, error, context) }
        }
        guard let handle = handle else {
            throw DivvunRuntimeError(message: "the library returned no bundle, and no error")
        }
        return PipelineBundle(handle: handle)
    }

    /// The value of the metadata attribute `key` of the bundle archive at
    /// `path`.
    ///
    /// It reads only the archive's metadata, without loading the pipeline,
    /// so it is cheap enough to scan every installed bundle.
    /// `divvun-runtime bundle` sets `drb.type`, `drb.name`, `drb.version`
    /// and `drb.locales` (comma-separated BCP 47 tags) when it is given
    /// them.
    ///
    /// - Parameters:
    ///   - path: The archive's path.
    ///   - key: The attribute.
    /// - Returns: The attribute's value, or nil if the archive has none or
    ///   an empty one.
    /// - Throws: ``DivvunRuntimeError`` if the archive does not open.
    public static func metadata(ofBundleAt path: String, key: String) throws -> String? {
        let value = try withSlice(path) { path in
            try withSlice(key) { key in
                try call { error, context in take(DRT_Bundle_metadataAttr(path, key, error, context)) }
            }
        }
        return value.isEmpty ? nil : String(decoding: value, as: UTF8.self)
    }

    /// The keys of the metadata attributes of the bundle archive at `path`,
    /// read as ``metadata(ofBundleAt:key:)`` reads them.
    ///
    /// - Parameter path: The archive's path.
    /// - Returns: The keys.
    /// - Throws: ``DivvunRuntimeError`` if the archive does not open.
    public static func metadataKeys(ofBundleAt path: String) throws -> [String] {
        let keys = try withSlice(path) { path in
            try call { error, context in take(DRT_Bundle_metadataKeys(path, error, context)) }
        }
        return try decode([String].self, from: keys)
    }

    // [spec:drt:req:swift.errors+1]
    /// Starts the bundle's pipeline.
    ///
    /// `config` configures the pipeline's commands: each key names a command
    /// of the pipeline, and its value is that command's configuration, as
    /// the command documents it. It must be something `JSONSerialization`
    /// can write.
    ///
    /// - Parameter config: Each command's configuration.
    /// - Returns: The running pipeline.
    /// - Throws: ``DivvunRuntimeError`` if `config` is not JSON, or the
    ///   pipeline does not start.
    public func create(config: [String: Any] = [:]) throws -> PipelineHandle {
        let pipeline = try withConfig(config) { config in
            try call { error, context in DRT_Bundle_create(handle, config, error, context) }
        }
        guard let pipeline = pipeline else {
            throw DivvunRuntimeError(message: "the library returned no pipeline, and no error")
        }
        return PipelineHandle(handle: pipeline)
    }

    /// Starts the bundle's pipeline with `config`, as ``create(config:)``
    /// takes it, runs `input` through it as ``PipelineHandle/forward(_:)``
    /// does, and stops it.
    ///
    /// To run more than one input, start the pipeline once with
    /// ``create(config:)``.
    ///
    /// - Parameters:
    ///   - input: The text to run through the pipeline.
    ///   - config: Each command's configuration.
    /// - Returns: The pipeline's output.
    /// - Throws: ``DivvunRuntimeError`` if `config` is not JSON, or the
    ///   pipeline does not start or fails on the input.
    public func run(_ input: String, config: [String: Any] = [:]) throws -> PipelineResponse {
        let data = try withSlice(input) { input in
            try withConfig(config) { config in
                try call { error, context in take(DRT_Bundle_runPipeline(handle, input, config, error, context)) }
            }
        }
        return PipelineResponse(data: data)
    }

    /// The errors the bundle's grammar checker reports, each with its title
    /// in the first of `locales` that has one.
    ///
    /// An app shows these so its user can choose which errors to see.
    ///
    /// - Parameter locales: BCP 47 tags, most preferred first.
    /// - Returns: Each error's title, by the error's id.
    /// - Throws: ``DivvunRuntimeError`` if the bundle has no grammar checker
    ///   (a `suggest` command).
    public func errorPreferences(locales: [String]) throws -> [String: String] {
        let titles = try withSlice(try json(locales)) { locales in
            try call { error, context in take(DRT_Bundle_errorPreferences(handle, locales, error, context)) }
        }
        return try decode([String: String].self, from: titles)
    }

    /// The locales the bundle's grammar checker has messages in.
    ///
    /// - Returns: BCP 47 tags, sorted.
    /// - Throws: ``DivvunRuntimeError`` if the bundle has no grammar checker
    ///   (a `suggest` command).
    public func messageLocales() throws -> [String] {
        let locales = try call { error, context in take(DRT_Bundle_messageLocales(handle, error, context)) }
        return try decode([String].self, from: locales)
    }

    /// Whether the bundle's speller accepts `word`, looked up directly
    /// rather than by running the pipeline.
    ///
    /// A string with a space in it is accepted only as a multi-word entry;
    /// any other whitespace is never accepted. A string with no letter in
    /// it, such as a number or punctuation, is accepted, as the speller
    /// checks words alone.
    ///
    /// - Parameter word: The word.
    /// - Returns: Whether the speller accepts it.
    /// - Throws: ``DivvunRuntimeError`` if `word` is empty, or if the bundle
    ///   has no speller (a `cgspell` command).
    public func isCorrect(_ word: String) throws -> Bool {
        try withSlice(word) { word in
            try call { error, context in DRT_Bundle_isCorrect(handle, word, error, context) }
        }
    }
}
