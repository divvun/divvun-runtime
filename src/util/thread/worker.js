// One thread of a module built with shared memory. The host, which started
// this worker, posts the glue's URL, the compiled module, the shared memory,
// the address of the closure to run and the number it gave this worker. This worker posts back at most once:
// `{ failed }` when it could not join the module, so the closure never ran,
// or `{ trapped }` when the closure trapped. A trap in an async handler
// would only reject its promise, which a browser never reports to the host.
self.onmessage = async (event) => {
  const [glueUrl, module, memory, job, number] = event.data;
  let glue, instance;
  try {
    glue = await import(glueUrl);
    instance = await glue.default({ module_or_path: module, memory });
  } catch (e) {
    self.postMessage({ failed: String(e?.stack ?? e) });
    self.close();
    return;
  }
  try {
    glue.__divvun_runtime_thread_start(job, number);
  } catch (e) {
    self.postMessage({ trapped: String(e?.message ?? e) });
    self.close();
    return;
  }
  instance.__wbindgen_thread_destroy?.();
  self.close();
};
