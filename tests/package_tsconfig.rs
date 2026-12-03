#![cfg(feature = "deno")]

use std::process::Command;

// [spec:drt:req:ts-api.package.tsconfig/test]
#[test]
fn deno_checks_a_generated_package() {
    let dir = tempfile::tempdir().unwrap();
    divvun_runtime::ts::generate_package(dir.path(), "1.2.3").unwrap();

    let output = Command::new("deno")
        .arg("check")
        .current_dir(dir.path())
        .output()
        .expect("deno runs");
    assert!(
        output.status.success(),
        "deno check failed in the package:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
