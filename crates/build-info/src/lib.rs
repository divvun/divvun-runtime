//! What divvun-runtime's build script tells the compiler about the build, for
//! `divvun_runtime::BUILD_INFO`.

use std::io::Write;

use vergen_gitcl::{Build, Cargo, Emitter, Gitcl, Rustc};

/// Writes to `out`, which a build script has as its standard output, the
/// instructions that set the `VERGEN_*` variables of its crate: when and with
/// what it is built, from which commit, and with which dependencies. A warning
/// takes the place of each that cannot be told.
///
/// The script must have no other thread that reads the environment, as this
/// takes `CARGO_ENCODED_RUSTFLAGS` out of it.
pub fn emit(out: &mut impl Write) -> Result<(), Box<dyn std::error::Error>> {
    // The dependencies come from `cargo metadata`, which runs the host's rustc
    // with the flags this variable holds. Cargo gives a build script its
    // target's flags there, and the host's rustc refuses some that a
    // cross-compile needs, such as the linker flavour cargo-xwin sets.
    // SAFETY: no other thread reads the environment, as documented.
    unsafe { std::env::remove_var("CARGO_ENCODED_RUSTFLAGS") };

    Emitter::default()
        .add_instructions(&Build::all_build())?
        .add_instructions(&Cargo::all_cargo())?
        .add_instructions(&Rustc::all_rustc())?
        .add_instructions(&Gitcl::all_git())?
        .emit_to(out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::emit;

    fn everything_is_told(instructions: String) -> Result<(), String> {
        let dependencies = (instructions.lines())
            .find_map(|line| line.strip_prefix("cargo:rustc-env=VERGEN_CARGO_DEPENDENCIES="));
        let told = dependencies.is_some_and(|names| names.contains("vergen-gitcl"));
        if told && !instructions.contains("cargo:warning") {
            Ok(())
        } else {
            Err(format!("the instructions were\n{instructions}"))
        }
    }

    // The crate has this one test, so that nothing else reads the environment it
    // changes.
    #[test]
    fn a_flag_only_the_target_takes_is_harmless() -> Result<(), String> {
        fn step() -> String {
            for (name, value) in [
                ("CARGO_ENCODED_RUSTFLAGS", "-Clinker-flavor=lld-link"),
                ("TARGET", "x86_64-pc-windows-msvc"),
                ("OPT_LEVEL", "3"),
                ("DEBUG", "false"),
            ] {
                // SAFETY: no other thread reads the environment.
                unsafe { std::env::set_var(name, value) };
            }
            let mut instructions = Vec::new();
            emit(&mut instructions).expect("the instructions are written");
            String::from_utf8(instructions).expect("the instructions are UTF-8")
        }
        everything_is_told(step())
    }
}
