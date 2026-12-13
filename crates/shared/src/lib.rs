use serde::{Deserialize, Serialize};

/// Agnostic validation trait shared across the Rust API server and browser WASM.
pub trait Validate {
    fn validate(&self) -> Result<(), String>;
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CreatePayload {
    #[cfg_attr(feature = "openapi", schema(min_length = 1, max_length = 128))]
    pub name: String,
}

impl Validate for CreatePayload {
    fn validate(&self) -> Result<(), String> {
        let trimmed = self.name.trim();
        if trimmed.is_empty() {
            return Err("Name must not be empty".into());
        }
        if trimmed.chars().count() > 128 {
            return Err("Name must be at most 128 characters".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SearchParams {
    #[cfg_attr(feature = "openapi", schema(min_length = 1, max_length = 256))]
    pub q: Option<String>,
}

impl Validate for SearchParams {
    fn validate(&self) -> Result<(), String> {
        let Some(q) = self.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
            return Err("Missing or empty query parameter 'q'".into());
        };
        if q.chars().count() > 256 {
            return Err("Query must be at most 256 characters".into());
        }
        Ok(())
    }
}

/// Shared business logic runnable identically on server and in browser WASM.
pub fn format_greeting(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        "Hello, World!".into()
    } else {
        format!("Hello, {trimmed}!")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_payload_validation_works() {
        assert!(CreatePayload { name: "   ".into() }.validate().is_err());
        assert!(
            CreatePayload {
                name: "Alice".into()
            }
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn search_params_validation_works() {
        assert!(SearchParams { q: None }.validate().is_err());
        assert!(
            SearchParams {
                q: Some("  ".into())
            }
            .validate()
            .is_err()
        );
        assert!(
            SearchParams {
                q: Some("rust".into())
            }
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn greeting_handles_blank_and_trimmed_names() {
        assert_eq!(format_greeting("  "), "Hello, World!");
        assert_eq!(format_greeting(" Rust "), "Hello, Rust!");
    }
}
