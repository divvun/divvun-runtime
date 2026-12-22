# Binding test fixtures

The bundles the Java (`bindings/java`) and Swift (`bindings/swift`) tests
load.

- `cg3/`: an unpacked bundle, `pipeline.json` and the `assets/` it names,
  whose one pipeline runs a CG-3 grammar that keeps only the `N` readings
  of a cohort.
- `cg3.drb`: the same bundle as an archive, with the metadata attributes
  `divvun-runtime bundle` sets. `cargo run --example binding_fixtures`
  writes it from `cg3/`.
- `proofing/pipeline.json`: the pipelines of a bundle shaped as a language's
  proofing bundle is. Its default pipeline, `grammar`, cannot load, as it
  names a grammar the bundle does not have; `nouns` runs `cg3/`'s; `speller`
  is a `spell.suggest` whose lexicon has the one word `viessu`; and `echo`
  gives its input back, so a test can forward what a speller would give.
- `proofing.pkt.box`: a package's box holding that bundle at
  `share/divvun/proofing/se.drb`, uncompressed, with a file after it. The
  same example writes it, and the speller's models.
- `trickle/`: a pipeline whose first output for an input comes after ten
  seconds, for testing cancellation.
