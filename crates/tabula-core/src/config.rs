pub use crate::search::settings::Meili;

#[derive(Clone, Debug)]
pub struct CoreConfig {
    pub database_url: String,
    pub auth: AuthMode,
    /// When true, the client IP is the right-most `X-Forwarded-For` entry,
    /// i.e. the one added by the proxy directly in front of the server.
    pub trust_proxy: bool,
    /// Sign-in through an OpenID Connect provider, next to (or instead of)
    /// passwords.
    pub oidc: Option<OidcConfig>,
    /// A Meilisearch server set by the environment. Settings then shows it
    /// read-only, and its key is never written to the database.
    pub meili: Option<Meili>,
    /// Lets MCP clients delete rows. Off by default.
    pub mcp_allow_delete: bool,
    /// `PUBLIC_URL`. Its origin goes in the app frame's CSP; without it the
    /// request's `Host` is used.
    pub public_url: Option<String>,
    /// Where attachments go: `FILES_DIR` on disk, or an S3 bucket.
    pub files: crate::files::FilesConfig,
}

#[derive(Clone, Debug)]
pub enum AuthMode {
    /// Server version: logins, invites and password resets.
    Accounts { secure_cookies: bool },
}

#[derive(Clone, Debug)]
pub struct OidcConfig {
    /// e.g. `https://id.example.com`. Must be https, except on localhost.
    pub issuer: String,
    pub client_id: String,
    /// None for a public client, which relies on PKCE alone.
    pub client_secret: Option<String>,
    /// `<PUBLIC_URL>/api/auth/oidc/callback`, registered with the provider.
    pub redirect_url: String,
    /// The provider's name on the "Continue with …" button.
    pub name: String,
    /// Turns off password login, password setup, invites and reset links.
    pub only: bool,
}
