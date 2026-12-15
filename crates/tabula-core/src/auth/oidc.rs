//! OpenID Connect sign-in: the authorization code flow with PKCE.
//!
//! The ID token comes straight from the token endpoint over TLS, so its
//! claims are trusted without checking the signature (OIDC Core 3.1.3.7,
//! step 6). That is why the issuer must be https outside localhost.

use std::time::{SystemTime, UNIX_EPOCH};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::OnceCell;

use crate::{auth::token::new_token, config::OidcConfig};

/// Clock skew allowed between us and the provider.
const LEEWAY_SECS: i64 = 60;

pub struct Oidc {
    pub config: OidcConfig,
    http: reqwest::Client,
    /// Fetched on first use, so a provider that is down doesn't stop the
    /// server from starting. A failed fetch is retried next time.
    discovery: OnceCell<Discovery>,
}

#[derive(Deserialize)]
struct Discovery {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
}

/// The secrets of one sign-in attempt, kept in a short-lived cookie between
/// the redirect to the provider and the callback.
pub struct Flow {
    pub state: String,
    pub nonce: String,
    pub verifier: String,
}

impl Flow {
    pub fn new() -> Self {
        Self {
            state: new_token(),
            nonce: new_token(),
            verifier: new_token(),
        }
    }

    /// Tokens are base64url, so `.` never appears inside one.
    pub fn encode(&self) -> String {
        format!("{}.{}.{}", self.state, self.nonce, self.verifier)
    }

    pub fn decode(s: &str) -> Option<Self> {
        let mut parts = s.split('.');
        let flow = Self {
            state: parts.next()?.to_owned(),
            nonce: parts.next()?.to_owned(),
            verifier: parts.next()?.to_owned(),
        };
        parts.next().is_none().then_some(flow)
    }
}

/// Who the provider says signed in.
#[derive(Debug, PartialEq)]
pub struct Identity {
    pub issuer: String,
    pub subject: String,
    pub email: Option<String>,
    pub email_verified: bool,
    pub name: Option<String>,
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    sub: String,
    aud: Audience,
    azp: Option<String>,
    exp: i64,
    nonce: Option<String>,
    email: Option<String>,
    /// Some providers send `"true"` instead of `true`.
    email_verified: Option<Value>,
    name: Option<String>,
    preferred_username: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

impl Audience {
    fn contains(&self, client_id: &str) -> bool {
        match self {
            Self::One(aud) => aud == client_id,
            Self::Many(auds) => auds.iter().any(|a| a == client_id),
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::One(_) => 1,
            Self::Many(auds) => auds.len(),
        }
    }
}

impl Oidc {
    pub fn new(mut config: OidcConfig) -> Self {
        config.issuer = config.issuer.trim_end_matches('/').to_owned();
        Self {
            config,
            http: reqwest::Client::new(),
            discovery: OnceCell::new(),
        }
    }

    async fn discovery(&self) -> Result<&Discovery, String> {
        self.discovery
            .get_or_try_init(|| async {
                let url = format!("{}/.well-known/openid-configuration", self.config.issuer);
                let discovery: Discovery = self
                    .http
                    .get(&url)
                    .send()
                    .await
                    .and_then(|r| r.error_for_status())
                    .map_err(|e| format!("couldn't reach {url}: {e}"))?
                    .json()
                    .await
                    .map_err(|e| format!("{url} isn't an OpenID configuration: {e}"))?;
                if discovery.issuer.trim_end_matches('/') != self.config.issuer {
                    return Err(format!(
                        "{url} names issuer {}, not {}",
                        discovery.issuer, self.config.issuer
                    ));
                }
                Ok(discovery)
            })
            .await
    }

    /// Where to send the browser to sign in.
    pub async fn authorize_url(&self, flow: &Flow) -> Result<String, String> {
        let discovery = self.discovery().await?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(flow.verifier.as_bytes()));
        let url = reqwest::Url::parse_with_params(
            &discovery.authorization_endpoint,
            [
                ("response_type", "code"),
                ("client_id", &self.config.client_id),
                ("redirect_uri", &self.config.redirect_url),
                ("scope", "openid email profile"),
                ("state", &flow.state),
                ("nonce", &flow.nonce),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
            ],
        )
        .map_err(|e| format!("bad authorization endpoint: {e}"))?;
        Ok(url.into())
    }

    /// Trades the callback's code for an ID token and checks its claims.
    pub async fn exchange(&self, code: &str, flow: &Flow) -> Result<Identity, String> {
        #[derive(Deserialize)]
        struct TokenResponse {
            id_token: String,
        }
        let discovery = self.discovery().await?;
        let mut req = self.http.post(&discovery.token_endpoint).form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &self.config.redirect_url),
            ("code_verifier", &flow.verifier),
            ("client_id", &self.config.client_id),
        ]);
        if let Some(secret) = &self.config.client_secret {
            req = req.basic_auth(&self.config.client_id, Some(secret));
        }
        let res = req
            .send()
            .await
            .map_err(|e| format!("couldn't reach the token endpoint: {e}"))?;
        if !res.status().is_success() {
            let status = res.status();
            let body = res.text().await.unwrap_or_default();
            return Err(format!("the token endpoint answered {status}: {body}"));
        }
        let tokens: TokenResponse = res
            .json()
            .await
            .map_err(|e| format!("the token response has no ID token: {e}"))?;
        let claims = decode_claims(&tokens.id_token)?;
        validate(
            claims,
            &discovery.issuer,
            &self.config.client_id,
            &flow.nonce,
            now(),
        )
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The middle part of a JWT, without checking its signature (see the module
/// comment for why that is safe here).
fn decode_claims(id_token: &str) -> Result<Claims, String> {
    let payload = id_token
        .split('.')
        .nth(1)
        .ok_or("the ID token isn't a JWT")?;
    let bytes = URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .map_err(|_| "the ID token isn't base64url")?;
    serde_json::from_slice(&bytes).map_err(|e| format!("the ID token's claims are invalid: {e}"))
}

fn validate(
    claims: Claims,
    issuer: &str,
    client_id: &str,
    nonce: &str,
    now: i64,
) -> Result<Identity, String> {
    if claims.iss != issuer {
        return Err(format!("the ID token is from {}, not {issuer}", claims.iss));
    }
    if !claims.aud.contains(client_id) {
        return Err("the ID token is for another client".into());
    }
    if claims.aud.len() > 1 && claims.azp.as_deref() != Some(client_id) {
        return Err("the ID token was issued to another client".into());
    }
    if claims.exp + LEEWAY_SECS < now {
        return Err("the ID token has expired".into());
    }
    if claims.nonce.as_deref() != Some(nonce) {
        return Err("the ID token's nonce doesn't match".into());
    }
    if claims.sub.is_empty() {
        return Err("the ID token has no subject".into());
    }
    let email_verified = match claims.email_verified {
        Some(Value::Bool(b)) => b,
        Some(Value::String(s)) => s == "true",
        _ => false,
    };
    let nonempty = |s: Option<String>| s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    Ok(Identity {
        issuer: claims.iss,
        subject: claims.sub,
        email: nonempty(claims.email),
        email_verified,
        name: nonempty(claims.name).or_else(|| nonempty(claims.preferred_username)),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ISS: &str = "https://id.example.com";

    fn claims(overrides: Value) -> Claims {
        let mut base = json!({
            "iss": ISS, "sub": "u1", "aud": "tablue", "exp": 1_000,
            "nonce": "n", "email": "ada@example.com", "email_verified": true, "name": "Ada",
        });
        for (k, v) in overrides.as_object().unwrap() {
            base[k] = v.clone();
        }
        serde_json::from_value(base).unwrap()
    }

    fn check(overrides: Value, now: i64) -> Result<Identity, String> {
        validate(claims(overrides), ISS, "tablue", "n", now)
    }

    #[test]
    fn accepts_a_matching_token() {
        let id = check(json!({}), 1_000).unwrap();
        assert_eq!(id.subject, "u1");
        assert_eq!(id.email.as_deref(), Some("ada@example.com"));
        assert!(id.email_verified);
        assert_eq!(id.name.as_deref(), Some("Ada"));
    }

    #[test]
    fn rejects_the_wrong_issuer_audience_or_nonce() {
        assert!(check(json!({ "iss": "https://evil.example.com" }), 0).is_err());
        assert!(check(json!({ "aud": "other" }), 0).is_err());
        assert!(check(json!({ "nonce": "m" }), 0).is_err());
        assert!(check(json!({ "nonce": null }), 0).is_err());
        assert!(check(json!({ "sub": "" }), 0).is_err());
    }

    #[test]
    fn several_audiences_need_azp() {
        assert!(check(json!({ "aud": ["tablue", "other"] }), 0).is_err());
        assert!(check(json!({ "aud": ["tablue", "other"], "azp": "other" }), 0).is_err());
        assert!(check(json!({ "aud": ["tablue", "other"], "azp": "tablue" }), 0).is_ok());
    }

    #[test]
    fn expiry_allows_a_minute_of_skew() {
        assert!(check(json!({}), 1_000 + LEEWAY_SECS).is_ok());
        assert!(check(json!({}), 1_001 + LEEWAY_SECS).is_err());
    }

    #[test]
    fn email_verified_may_be_a_string_and_defaults_to_false() {
        assert!(
            check(json!({ "email_verified": "true" }), 0)
                .unwrap()
                .email_verified
        );
        assert!(
            !check(json!({ "email_verified": null }), 0)
                .unwrap()
                .email_verified
        );
    }

    #[test]
    fn name_falls_back_to_preferred_username() {
        let id = check(json!({ "name": " ", "preferred_username": "ada" }), 0).unwrap();
        assert_eq!(id.name.as_deref(), Some("ada"));
    }

    #[test]
    fn flow_round_trips_through_the_cookie() {
        let flow = Flow::new();
        let back = Flow::decode(&flow.encode()).unwrap();
        assert_eq!(
            (back.state, back.nonce, back.verifier),
            (flow.state, flow.nonce, flow.verifier)
        );
        assert!(Flow::decode("a.b").is_none());
        assert!(Flow::decode("a.b.c.d").is_none());
    }
}
