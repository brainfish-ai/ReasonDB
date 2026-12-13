use std::sync::Arc;

/// Shared application state for the web UI server.
#[derive(Clone, Debug)]
pub struct AppState {
    /// Default API base URL from CLI (`--api-url`).
    pub default_api_url: Arc<String>,
    /// Optional default API key from CLI (`--api-key`).
    pub default_api_key: Arc<Option<String>>,
}

impl AppState {
    pub fn new(api_url: String, api_key: Option<String>) -> Self {
        Self {
            default_api_url: Arc::new(api_url.trim_end_matches('/').to_string()),
            default_api_key: Arc::new(api_key.filter(|k| !k.is_empty())),
        }
    }
}

/// Per-request connection settings (CLI defaults overridden by cookies).
#[derive(Clone, Debug)]
pub struct ConnectionConfig {
    pub api_url: String,
    pub api_key: Option<String>,
}

impl ConnectionConfig {
    pub fn from_state_and_cookies(
        state: &AppState,
        cookie_url: Option<String>,
        cookie_key: Option<String>,
    ) -> Self {
        let api_url = cookie_url
            .filter(|u| !u.trim().is_empty())
            .map(|u| u.trim().trim_end_matches('/').to_string())
            .unwrap_or_else(|| (*state.default_api_url).clone());

        let api_key = cookie_key
            .filter(|k| !k.is_empty())
            .or_else(|| (*state.default_api_key).clone());

        Self { api_url, api_key }
    }
}
