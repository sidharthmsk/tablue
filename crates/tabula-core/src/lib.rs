mod api;
mod apps;
mod auth;
mod color;
mod config;
mod consistency;
mod db;
mod ddl;
mod error;
mod events;
pub mod files;
mod icon;
mod ids;
mod json_only;
mod mcp;
mod meta;
mod naming;
mod query;
mod records;
mod request_id;
mod router;
mod search;
mod spa;
mod state;
mod templates;
mod users;

pub use config::{AuthMode, CoreConfig, Meili, OidcConfig};
pub use consistency::check as check_schema;
pub use events::triggers::install_all as install_triggers;
pub use events::{ChangeEvent, Events, RecordOp};
pub use router::router;
pub use state::AppState;

/// `tabula-server copy-files`: copies every attachment from `from` to `to`,
/// skipping files `to` already has.
pub async fn copy_files(
    database_url: &str,
    from: files::StorageConfig,
    to: files::StorageConfig,
) -> anyhow::Result<files::copy::CopyReport> {
    let pool = db::connect(database_url).await?;
    db::migrate(&pool).await?;
    let (from, to) = (files::Storage::new(from)?, files::Storage::new(to)?);
    tracing::info!(
        "copying attachments from the {} to the {}",
        from.describe(),
        to.describe()
    );
    files::copy::copy_all(&pool, &from, &to).await
}

/// Connects to Postgres (retrying while it is unreachable), applies
/// migrations, and returns the app router.
pub async fn start(config: CoreConfig) -> anyhow::Result<axum::Router> {
    let pool = db::connect(&config.database_url).await?;
    db::migrate(&pool).await?;
    consistency::check(&pool).await?;
    events::triggers::install_all(&pool).await?;
    let files = files::Files::new(config.files)?;
    tracing::info!("attachments are stored in the {}", files.storage.describe());
    Ok(router(
        AppState::new(pool, config.auth, config.trust_proxy)
            .with_oidc(config.oidc)
            .with_meili(config.meili)
            .with_mcp_delete(config.mcp_allow_delete)
            .with_public_url(config.public_url.as_deref())
            .with_files(files),
    ))
}
