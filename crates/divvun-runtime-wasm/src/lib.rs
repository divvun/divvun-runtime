//! The wasm-bindgen glue behind `@divvun/runtime`.
//!
//! These exports are not a public API. The TypeScript wrapper under
//! `js/runtime/` is, and every call reaches the glue through it. The names
//! here are chosen for that wrapper, not for end users.
//!
//! The module has threads, so it needs shared memory, and `js/build.mjs`
//! builds it with them. The thread that starts it, the host, must be a Web
//! Worker and must never block: it starts every other thread. The runtime
//! runs on a thread of its own, where each call the host makes does its
//! work, and every call that waits for that work returns a promise.

// [spec:drt:def:wasm+1]
#[cfg(all(target_family = "wasm", not(target_feature = "atomics")))]
compile_error!(
    "divvun-runtime-wasm is the threaded module, and needs shared memory: build it with js/build.mjs"
);

use wasm_bindgen::prelude::wasm_bindgen;

// Only the error's codes and conversions, and the panics the sink holds, are
// tested natively; the rest of the module needs a Web Worker.
#[cfg(any(test, target_family = "wasm"))]
mod error;
#[cfg(any(test, target_family = "wasm"))]
mod panics;

#[cfg(target_family = "wasm")]
mod bundle;
#[cfg(any(test, all(target_family = "wasm", feature = "test-hooks")))]
mod meeting;
#[cfg(target_family = "wasm")]
mod pipeline;
#[cfg(target_family = "wasm")]
mod runtime;
#[cfg(target_family = "wasm")]
mod sink;
#[cfg(all(target_family = "wasm", feature = "test-hooks"))]
mod test_hooks;

// [spec:drt:def:wasm+1]
/// The version of the npm package, which this crate carries as its own.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

#[cfg(test)]
mod tests {
    // [spec:drt:def:wasm+1/test]
    #[test]
    fn the_package_is_at_the_crates_version() -> Result<(), String> {
        /// What `version` gives, then the name and version package.json
        /// has.
        fn step() -> [serde_json::Value; 3] {
            let manifest = std::fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../js/runtime/package.json"
            ))
            .expect("js/runtime/package.json is in the repository");
            let manifest: serde_json::Value =
                serde_json::from_str(&manifest).expect("package.json is JSON");
            [
                super::version().into(),
                manifest["name"].clone(),
                manifest["version"].clone(),
            ]
        }
        fn assert([exported, name, version]: [serde_json::Value; 3]) -> Result<(), String> {
            let crate_version = env!("CARGO_PKG_VERSION");
            if exported == crate_version && name == "@divvun/runtime" && version == crate_version {
                Ok(())
            } else {
                Err(format!(
                    "the crate is at {crate_version}; version() gives {exported}, and package.json is {name} at {version}"
                ))
            }
        }
        assert(step())
    }
}
