import { getBasePath } from './basePath'

export type WasmModule = typeof import('./wasm.gen')

type WasmFnName = {
  [K in keyof WasmModule]: K extends 'default' | 'initSync' | 'init_panic_hook'
    ? never
    : WasmModule[K] extends (...args: never[]) => unknown
      ? K
      : never
}[keyof WasmModule]

type WasmFn<K extends WasmFnName> = WasmModule[K] extends (...args: infer A) => infer R
  ? (...args: A) => Promise<Awaited<R>>
  : never

export type WasmWorkerClient = {
  [K in WasmFnName]: WasmFn<K>
} & {
  terminate: () => void
}

let wasmPromise: Promise<WasmModule> | null = null

/**
 * Loads the Rust WASM module on the main thread (cached singleton).
 */
export function loadWasm(): Promise<WasmModule> {
  if (!wasmPromise) {
    wasmPromise = (async () => {
      const basePath = getBasePath()
      const wasmModule = (await import(
        /* webpackIgnore: true */ `${basePath}/wasm/rust_next_wasm.js`
      )) as WasmModule
      await wasmModule.default({
        module_or_path: `${basePath}/wasm/rust_next_wasm_bg.wasm`,
      })
      return wasmModule
    })().catch(err => {
      wasmPromise = null
      throw err
    })
  }
  return wasmPromise
}

/**
 * Creates a typed Web Worker proxy that runs Rust WASM exports off the main thread.
 * Call `worker.terminate()` when done.
 */
export function createWasmWorker(): WasmWorkerClient {
  const worker = new Worker(new URL('./wasm.worker.mjs', import.meta.url), { type: 'module' })
  const basePath = getBasePath()
  let nextId = 1
  const pending = new Map<
    number,
    { resolve: (value: unknown) => void; reject: (err: Error) => void }
  >()

  worker.addEventListener('message', (event: MessageEvent) => {
    const data = event.data as
      { id: number; ok: true; result: unknown } | { id: number; ok: false; error: string }
    const entry = pending.get(data.id)
    if (!entry) return
    pending.delete(data.id)
    if (data.ok) {
      entry.resolve(data.result)
    } else {
      entry.reject(new Error(data.error))
    }
  })

  return new Proxy({} as WasmWorkerClient, {
    get(_target, prop: string) {
      if (prop === 'terminate') {
        return () => {
          worker.terminate()
          for (const entry of pending.values()) {
            entry.reject(new Error('WASM worker terminated'))
          }
          pending.clear()
        }
      }
      return (...args: unknown[]) =>
        new Promise((resolve, reject) => {
          const id = nextId++
          pending.set(id, { resolve, reject })
          worker.postMessage({ id, basePath, fn: prop, args })
        })
    },
  })
}
