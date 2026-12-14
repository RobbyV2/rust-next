use rust_next_shared::{CreatePayload, Validate, format_greeting};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// `console.info`, bound directly instead of through `web-sys`/`console_log`.
    #[wasm_bindgen(js_namespace = console, js_name = info)]
    fn console_info(message: &str);
}

#[wasm_bindgen(start)]
pub fn init_panic_hook() {
    console_error_panic_hook::set_once();
    console_info("WASM module initialized");
}

#[wasm_bindgen]
pub fn greet(name: &str) -> String {
    format!("{} (from Rust WASM)", format_greeting(name))
}

#[wasm_bindgen]
pub fn add(a: i32, b: i32) -> i32 {
    a + b
}

/// Runs the exact same domain validation used by `POST /api/create` on the backend.
/// Returns `Ok(())` when valid, or an error message string when invalid.
#[wasm_bindgen]
pub fn validate_name(name: &str) -> Result<(), String> {
    CreatePayload {
        name: name.to_string(),
    }
    .validate()
}
