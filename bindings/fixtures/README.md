# Binding test fixtures

The bundles the Java (`bindings/java`) and Swift (`bindings/swift`) tests
load.

- `cg3/`: an unpacked bundle, `pipeline.json` and the `assets/` it names,
  whose one pipeline runs a CG-3 grammar that keeps only the `N` readings
  of a cohort.
- `cg3.drb`: the same bundle as an archive, with the metadata attributes
  `divvun-runtime bundle` sets. `cargo run --example binding_fixtures`
  writes it from `cg3/`.
- `trickle/`: a pipeline whose first output for an input comes after ten
  seconds, for testing cancellation.
