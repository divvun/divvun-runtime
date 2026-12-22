fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").expect("CARGO_CFG_TARGET_OS not defined");

    // The exported-symbol demands are only satisfiable when the ffi feature
    // compiles the C-ABI surface into the library, and only in the executable,
    // whose main keeps it linked; a test binary drops it.
    let ffi = std::env::var_os("CARGO_FEATURE_FFI").is_some();
    if ffi && target_os == "macos" {
        const EXPORT: &[&str] = &[
            "_DRT_Bundle_fromBundle",
            "_DRT_Bundle_drop",
            "_DRT_Bundle_fromPath",
            "_DRT_Bundle_fromArchive",
            "_DRT_Bundle_create",
            "_DRT_PipelineHandle_drop",
            "_DRT_Vec_drop",
            "_DRT_PipelineHandle_forward",
            "_DRT_PipelineHandle_forwardLatest",
            "_DRT_PipelineHandle_cancel",
            "_DRT_Bundle_runPipeline",
            "_DRT_Bundle_metadataAttr",
            "_DRT_Bundle_metadataKeys",
            "_DRT_Bundle_errorPreferences",
            "_DRT_Bundle_messageLocales",
            "_DRT_Bundle_isCorrect",
            "_DRT_cursorContext",
        ];

        for exp in EXPORT {
            println!("cargo:rustc-link-arg-bins=-Wl,-exported_symbol,{exp}");
        }
    }
}
