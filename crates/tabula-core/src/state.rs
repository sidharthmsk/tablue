use std::{sync::Arc, time::Duration};

use sqlx::PgPool;

use crate::{
    auth::{oidc::Oidc, rate_limit::RateLimiter},
    config::{AuthMode, Meili, OidcConfig},
    error::ApiError,
    events::Events,
    files::{Files, FilesConfig},
    search::Search,
};

const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);
const FORM_WINDOW: Duration = Duration::from_secs(60);
const MCP_WINDOW: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub auth: AuthMode,
    pub trust_proxy: bool,
    pub login_ip_limiter: Arc<RateLimiter>,
    pub login_email_limiter: Arc<RateLimiter>,
    /// Public form submissions per IP.
    pub form_ip_limiter: Arc<RateLimiter>,
    /// MCP requests per access token.
    pub mcp_limiter: Arc<RateLimiter>,
    /// `MCP_ALLOW_DELETE`: offer the delete_rows tool.
    pub mcp_allow_delete: bool,
    pub events: Arc<Events>,
    pub search: Arc<Search>,
    pub oidc: Option<Arc<Oidc>>,
    /// The workspace's origin (`https://tabula.example.com`), from `PUBLIC_URL`.
    pub public_origin: Option<String>,
    /// Where attachments are stored.
    pub files: Arc<Files>,
}

impl AppState {
    pub fn new(pool: PgPool, auth: AuthMode, trust_proxy: bool) -> Self {
        Self {
            pool,
            auth,
            trust_proxy,
            login_ip_limiter: Arc::new(RateLimiter::new(50, LOGIN_WINDOW)),
            login_email_limiter: Arc::new(RateLimiter::new(10, LOGIN_WINDOW)),
            form_ip_limiter: Arc::new(RateLimiter::new(10, FORM_WINDOW)),
            mcp_limiter: Arc::new(RateLimiter::new(300, MCP_WINDOW)),
            mcp_allow_delete: false,
            events: Arc::new(Events::new()),
            search: Arc::new(Search::new()),
            oidc: None,
            public_origin: None,
            files: Arc::new(
                Files::new(FilesConfig::default()).expect("a local directory is always valid"),
            ),
        }
    }

    pub fn with_oidc(mut self, config: Option<OidcConfig>) -> Self {
        self.oidc = config.map(|c| Arc::new(Oidc::new(c)));
        self
    }

    pub fn with_meili(mut self, meili: Option<Meili>) -> Self {
        self.search = Arc::new(Search::with_env_meili(meili));
        self
    }

    pub fn with_public_url(mut self, url: Option<&str>) -> Self {
        self.public_origin = url.map(origin_of);
        self
    }

    pub fn with_files(mut self, files: Files) -> Self {
        self.files = Arc::new(files);
        self
    }

    pub fn with_mcp_delete(mut self, allow: bool) -> Self {
        self.mcp_allow_delete = allow;
        self
    }

    /// Errors when `OIDC_ONLY` has turned passwords off.
    pub fn require_passwords(&self) -> Result<(), ApiError> {
        match &self.oidc {
            Some(oidc) if oidc.config.only => Err(ApiError::forbidden(format!(
                "Passwords are turned off. Continue with {} instead.",
                oidc.config.name
            ))),
            _ => Ok(()),
        }
    }

    pub fn secure_cookies(&self) -> bool {
        match self.auth {
            AuthMode::Accounts { secure_cookies } => secure_cookies,
        }
    }
}

/// Scheme, host and port of a URL: everything before the path.
fn origin_of(url: &str) -> String {
    let url = url.trim();
    let after = url.find("://").map_or(0, |i| i + 3);
    match url[after..].find(['/', '?', '#']) {
        Some(end) => url[..after + end].to_owned(),
        None => url.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn origin_drops_the_path() {
        assert_eq!(
            super::origin_of("https://t.example.com/base/"),
            "https://t.example.com"
        );
        assert_eq!(
            super::origin_of("http://127.0.0.1:8787"),
            "http://127.0.0.1:8787"
        );
    }
}
