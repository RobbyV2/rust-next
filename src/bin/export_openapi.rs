use std::env;
use std::fs;

use rust_next::api::openapi::ApiDoc;
use utoipa::OpenApi;

fn main() -> anyhow::Result<()> {
    let json = ApiDoc::openapi().to_pretty_json()?;

    if let Some(out_path) = env::args().nth(1) {
        fs::write(&out_path, format!("{json}\n"))?;
    } else {
        println!("{json}");
    }

    Ok(())
}
