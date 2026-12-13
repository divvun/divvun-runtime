// The end-to-end scenario under Deno, in a Web Worker of its own, against
// the test build that `node js/build.mjs --test` writes to target/js-test.
//
//   cd js && deno test --allow-read

const testBuild = new URL("../../target/js-test/", import.meta.url);

interface StepResult {
  name: string;
  ok: boolean;
  detail?: string;
}

type Report = { results: StepResult[] } | { error: string };

// [spec:drt:req:wasm.host+1/test]
// [spec:drt:req:wasm.host.worker/test]
// [spec:drt:req:wasm.host.pool/test]
// [spec:drt:req:wasm.sleep/test]
// [spec:drt:req:wasm.runtime-thread/test]
// [spec:drt:def:wasm.errors/test]
// [spec:drt:sem:wasm.output/test]
// [spec:drt:req:wasm.sink+1/test]
// [spec:drt:req:wasm.sink.panics/test]
// [spec:drt:def:wasm.package/test]
// [spec:drt:req:wasm.package.init/test]
// [spec:drt:def:wasm.package.errors/test]
// [spec:drt:req:wasm.package.poison+1/test]
// [spec:drt:req:wasm.package.free+1/test]
// [spec:drt:sem:wasm.package.forward/test]
// [spec:drt:req:wasm.package.logging/test]
Deno.test({
  name: "the module runs the scenario in a Web Worker",
  // The worker's threads outlive the test, as a user's would outlive its page.
  sanitizeOps: false,
  sanitizeResources: false,
  async fn() {
    const worker = new Worker(new URL("./runner.mjs", import.meta.url), { type: "module" });
    const report = await new Promise<Report>((resolve) => {
      worker.onmessage = (event: MessageEvent<Report>) => resolve(event.data);
      worker.postMessage({
        dist: new URL("dist/", testBuild).href,
        fixtures: new URL("fixtures/", testBuild).href,
      });
    });
    worker.terminate();
    if ("error" in report) throw new Error(`the scenario did not run: ${report.error}`);
    const failed = report.results.filter((step) => !step.ok);
    for (const step of report.results) console.log(`${step.ok ? "ok  " : "FAIL"} ${step.name}`);
    if (failed.length > 0) {
      throw new Error(failed.map((step) => `${step.name}:\n${step.detail}`).join("\n\n"));
    }
  },
});
