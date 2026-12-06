//! Loopback HTTP host for the Svelte editor. rocx-core is the sole DOCX writer.

mod editor_services;
mod formatting;
mod http;
mod insert_tools;
mod json;
mod list_tools;
mod object_tools;
mod review_tools;
mod session;

pub use http::serve;
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, ApiError>;

#[derive(Debug)]
struct ApiError(u16, &'static str);

impl ApiError {
    fn json(&self) -> Value {
        json!({"error": self.1})
    }
}
