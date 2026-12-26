// The compiler as WebAssembly: requests and answers are JSON in the module's memory (site/wasm/src/lib.rs).
const module = await WebAssembly.compileStreaming(fetch("/play/hypra.wasm"));
let compiler = await WebAssembly.instantiate(module);

export function call(fn, request) {
  const bytes = new TextEncoder().encode(JSON.stringify(request));
  try {
    // `input` can grow the memory, so the buffer is looked up after it
    const ptr = compiler.exports.input(bytes.length);
    new Uint8Array(compiler.exports.memory.buffer, ptr, bytes.length).set(bytes);
    const len = compiler.exports[fn]();
    return JSON.parse(new TextDecoder().decode(new Uint8Array(compiler.exports.memory.buffer, compiler.exports.output(), len)));
  } catch (error) {
    // a crash leaves the module unusable: start a new one for the next try
    compiler = new WebAssembly.Instance(module);
    return { ok: false, crashed: String(error), diagnostics: [] };
  }
}

