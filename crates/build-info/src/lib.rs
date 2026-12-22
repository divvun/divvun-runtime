//! What divvun-runtime's build script tells the compiler about the build, for
//! `divvun_runtime::BUILD_INFO`.

use std::io::Write;

use vergen_gitcl::{Build, Cargo, Emitter, Gitcl, Rustc};

/// Writes to `out`, which a build script has as its standard output, the
/// instructions that set the `VERGEN_*` variables of its crate: when and with
/// what it is built, from which commit, and with which dependencies. A warning
/// takes the place of each that cannot be told.
pub fn emit(out: &mut impl Write) -> Result<(), Box<dyn std::error::Error>> {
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
    fn the_build_and_its_dependencies_are_told() -> Result<(), String> {
        fn step() -> String {
            for (name, value) in [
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
