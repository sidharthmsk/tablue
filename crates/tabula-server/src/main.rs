use std::{net::SocketAddr, time::Duration};

use std::path::PathBuf;

use tabula_core::{
    AuthMode, CoreConfig, Meili, OidcConfig,
    files::{FilesConfig, StorageConfig},
};
use tracing_subscriber::EnvFilter;

const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let database_url =
        std::env::var("DATABASE_URL").map_err(|_| anyhow::anyhow!("DATABASE_URL is not set"))?;
    let files = FilesConfig::from_env(|name| std::env::var(name).ok())?;

    if std::env::args().nth(1).as_deref() == Some("copy-files") {
        return copy_files(&database_url, files).await;
    }
    let port: u16 = match std::env::var("PORT") {
        Ok(port) => port
            .parse()
            .map_err(|_| anyhow::anyhow!("PORT must be a number"))?,
        Err(_) => 8787,
    };
    // The address to listen on: every interface unless BIND_ADDR narrows it.
    let host: std::net::IpAddr = match std::env::var("BIND_ADDR") {
        Ok(host) if !host.trim().is_empty() => host.trim().parse().map_err(|_| {
            anyhow::anyhow!("BIND_ADDR must be an IP address, such as 0.0.0.0 or 127.0.0.1")
        })?,
        _ => std::net::IpAddr::from([0, 0, 0, 0]),
    };
    let public_url = std::env::var("PUBLIC_URL").ok();
    let secure_cookies = public_url
        .as_deref()
        .is_some_and(|url| url.starts_with("https://"));

    let trust_proxy = std::env::var("TRUST_PROXY").is_ok_and(|v| v == "1" || v == "true");

    let app = tabula_core::start(CoreConfig {
        database_url,
        auth: AuthMode::Accounts { secure_cookies },
        trust_proxy,
        oidc: oidc_config(public_url.as_deref())?,
        meili: meili_config()?,
        mcp_allow_delete: std::env::var("MCP_ALLOW_DELETE").is_ok_and(|v| v == "1" || v == "true"),
        public_url: public_url.clone(),
        files,
    })
    .await?;

    let addr = SocketAddr::new(host, port);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("listening on http://{addr}");
    let (stop, stopped) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        shutdown_signal().await;
        let _ = stop.send(true);
    });
    let mut graceful = stopped.clone();
    let server = async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = graceful.wait_for(|s| *s).await;
        })
        .await
    };
    let mut deadline = stopped;
    tokio::select! {
        res = server => res?,
        () = async move {
            let _ = deadline.wait_for(|s| *s).await;
            tokio::time::sleep(SHUTDOWN_GRACE).await;
        } => tracing::info!("closed open event streams after {SHUTDOWN_GRACE:?}"),
    }
    Ok(())
}

/// `tabula-server copy-files`: copies the attachments in `FILES_DIR` (or
/// `data/files`) into the S3 bucket the `S3_*` variables describe. Run it
/// before starting the server with S3 turned on; running it again skips
/// files the bucket already has.
async fn copy_files(database_url: &str, files: FilesConfig) -> anyhow::Result<()> {
    let StorageConfig::S3(_) = files.storage else {
        anyhow::bail!("copy-files copies into S3: set S3_BUCKET and the other S3_ variables");
    };
    let dir = std::env::var("FILES_DIR")
        .ok()
        .filter(|d| !d.trim().is_empty())
        .map_or_else(|| PathBuf::from("data/files"), PathBuf::from);
    let report =
        tabula_core::copy_files(database_url, StorageConfig::Local { dir }, files.storage).await?;
    tracing::info!(
        "copied {} files, skipped {} already in the bucket",
        report.copied,
        report.skipped
    );
    if !report.missing.is_empty() {
        anyhow::bail!(
            "{} files weren't in FILES_DIR: {}",
            report.missing.len(),
            report.missing.join(", ")
        );
    }
    Ok(())
}

/// Meilisearch comes from the environment when `MEILI_URL` is set. The key is
/// `MEILI_KEY`, or the `MEILI_MASTER_KEY` the Meilisearch container uses.
fn meili_config() -> anyhow::Result<Option<Meili>> {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let Some(url) = var("MEILI_URL") else {
        return Ok(None);
    };
    let meili = Meili {
        url: url.trim().to_owned(),
        key: var("MEILI_KEY").or_else(|| var("MEILI_MASTER_KEY")),
        index: var("MEILI_INDEX").unwrap_or_else(|| Meili::DEFAULT_INDEX.to_owned()),
    };
    if let Some((_, message)) = meili.problem() {
        anyhow::bail!("MEILI_URL or MEILI_INDEX: {message}");
    }
    Ok(Some(meili))
}

/// OIDC is on when `OIDC_ISSUER` is set.
fn oidc_config(public_url: Option<&str>) -> anyhow::Result<Option<OidcConfig>> {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let Some(issuer) = var("OIDC_ISSUER") else {
        return Ok(None);
    };
    let local = ["http://localhost", "http://127.0.0.1"]
        .iter()
        .any(|p| issuer.starts_with(p));
    // The ID token's signature isn't checked, which is only safe over TLS.
    if !issuer.starts_with("https://") && !local {
        anyhow::bail!("OIDC_ISSUER must be an https:// URL");
    }
    let public_url =
        public_url.ok_or_else(|| anyhow::anyhow!("OIDC_ISSUER needs PUBLIC_URL to be set"))?;
    Ok(Some(OidcConfig {
        issuer,
        client_id: var("OIDC_CLIENT_ID")
            .ok_or_else(|| anyhow::anyhow!("OIDC_ISSUER needs OIDC_CLIENT_ID to be set"))?,
        client_secret: var("OIDC_CLIENT_SECRET"),
        redirect_url: format!(
            "{}/api/auth/oidc/callback",
            public_url.trim_end_matches('/')
        ),
        name: var("OIDC_NAME").unwrap_or_else(|| "single sign-on".to_owned()),
        only: var("OIDC_ONLY").is_some_and(|v| v == "1" || v == "true"),
    }))
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.ok();
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}
