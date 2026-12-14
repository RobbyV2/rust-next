//! Writes the OpenAPI contract to the given path (or stdout) without starting a server.
//! `just src gen-api` runs this, then generates `app/lib/api.gen.d.ts` from the file.

fn main() -> std::io::Result<()> {
    let json = rust_next_api::openapi::spec_json();
    match std::env::args_os().nth(1) {
        Some(path) => std::fs::write(path, json),
        None => {
            print!("{json}");
            Ok(())
        }
    }
}
