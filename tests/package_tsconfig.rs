#![cfg(feature = "deno")]

use std::process::Command;

// [spec:drt:req:ts-api.package.tsconfig/test]
#[test]
fn deno_checks_a_generated_package() -> Result<(), String> {
    fn step() -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        divvun_runtime::ts::generate_package(dir.path(), "1.2.3").unwrap();

        let output = Command::new("deno")
            .arg("check")
            .current_dir(dir.path())
            .output()
            .expect("deno runs");
        vec![
            output.status.success().to_string(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ]
    }
    deno_check_succeeded(step())
}

fn deno_check_succeeded(seen: Vec<String>) -> Result<(), String> {
    let [ok, stdout, stderr] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if ok == "true" {
        Ok(())
    } else {
        Err(format!(
            "deno check failed in the package:\n{stdout}{stderr}"
        ))
    }
}
