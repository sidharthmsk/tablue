use std::{str::FromStr, time::Duration};

use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};

const MAX_ATTEMPTS: u32 = 30;

pub async fn connect(url: &str) -> anyhow::Result<PgPool> {
    // The role is named `tabula`, so the default `"$user", public` search path would
    // put sqlx's `_sqlx_migrations` table inside the `tabula` schema and re-run migrations.
    let options = PgConnectOptions::from_str(url)?
        .options([("statement_timeout", "15s"), ("search_path", "public")]);
    let mut delay = Duration::from_millis(500);
    let mut attempt = 1;
    loop {
        let pool = PgPoolOptions::new()
            .max_connections(10)
            .acquire_timeout(Duration::from_secs(3))
            .connect_with(options.clone())
            .await;
        match pool {
            Ok(pool) => return Ok(pool),
            Err(err @ (sqlx::Error::Io(_) | sqlx::Error::PoolTimedOut))
                if attempt < MAX_ATTEMPTS =>
            {
                tracing::warn!(attempt, error = %err, "Postgres is unreachable, retrying in {delay:?}");
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(5));
                attempt += 1;
            }
            Err(err) => return Err(anyhow::anyhow!("can't connect to Postgres: {err}")),
        }
    }
}

pub async fn migrate(pool: &PgPool) -> anyhow::Result<()> {
    sqlx::migrate!()
        .run(pool)
        .await
        .map_err(|err| anyhow::anyhow!("migration failed: {err}"))
}
