// The wrapper's sink, an object with log(level, target, message),
// panic(message) and trap(message). The panic hook and the tracing subscriber
// must be Send and Sync, so they cannot hold a JavaScript object; they call
// these functions, which hold it here instead. Every thread imports its own
// copy of this module, and only the host's is given the sink, so only the
// host calls these.

let sink = null;

export function installSink(value) {
  sink = value;
}

export function sinkLog(level, target, message) {
  if (sink !== null) sink.log(level, target, message);
}

export function sinkPanic(message) {
  if (sink !== null) sink.panic(message);
}

export function sinkTrap(message) {
  if (sink !== null) sink.trap(message);
}
