/* global self */

let wasmPromise = null

function getWasm(basePath) {
  if (!wasmPromise) {
    wasmPromise = (async () => {
      const mod = await import(/* webpackIgnore: true */ `${basePath}/wasm/rust_next_wasm.js`)
      await mod.default({
        module_or_path: `${basePath}/wasm/rust_next_wasm_bg.wasm`,
      })
      return mod
    })().catch(err => {
      wasmPromise = null
      throw err
    })
  }
  return wasmPromise
}

self.addEventListener('message', async event => {
  const { id, basePath, fn, args } = event.data
  try {
    const mod = await getWasm(basePath)
    const target = mod[fn]
    if (typeof target !== 'function') {
      throw new Error(`Unknown WASM export: ${fn}`)
    }
    const result = await target(...args)
    self.postMessage({ id, ok: true, result })
  } catch (err) {
    self.postMessage({
      id,
      ok: false,
      error: err instanceof Error ? err.message : String(err),
    })
  }
})
