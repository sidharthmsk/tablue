//! One Postgres connection per process LISTENs on `tabula_changes` and
//! feeds [`Events`]. Notifications sent while it's disconnected are lost,
//! so every reconnect tells the streams to resync.

use std::sync::Arc;

use sqlx::{
    ConnectOptions, PgPool,
    postgres::{PgConnectOptions, PgListener},
};
use tokio::time::{Duration, timeout};

use crate::events::{CHANNEL, ChangeEvent, Events};

const MIN_DELAY: Duration = Duration::from_millis(500);
const MAX_DELAY: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

pub async fn run(pool: PgPool, events: Arc<Events>) {
    let closed = pool.close_event();
    tokio::pin!(closed);
    let connect_options = pool.connect_options().clone();
    let mut delay = MIN_DELAY;
    let mut connected_before = false;
    loop {
        let connecting = timeout(CONNECT_TIMEOUT, connect(connect_options.as_ref()));
        let mut listener = tokio::select! {
            () = &mut closed => return,
            result = connecting => match result {
                Ok(Ok(listener)) => listener,
                Ok(Err(sqlx::Error::PoolClosed)) => return,
                Ok(Err(err)) => {
                    tracing::warn!(error = %err, "can't listen for changes, retrying in {delay:?}");
                    tokio::select! {
                        () = &mut closed => return,
                        () = tokio::time::sleep(delay) => {}
                    }
                    delay = (delay * 2).min(MAX_DELAY);
                    continue;
                }
                Err(_) => {
                    tracing::warn!("can't listen for changes, retrying in {delay:?}");
                    tokio::select! {
                        () = &mut closed => return,
                        () = tokio::time::sleep(delay) => {}
                    }
                    delay = (delay * 2).min(MAX_DELAY);
                    continue;
                }
            },
        };
        delay = MIN_DELAY;
        // Totals may have changed while no one was listening.
        events.totals.clear();
        if connected_before {
            events.publish(ChangeEvent::Resync);
        }
        connected_before = true;
        events.set_ready();
        loop {
            tokio::select! {
                () = &mut closed => return,
                result = listener.try_recv() => match result {
                    Ok(Some(n)) => match serde_json::from_str::<ChangeEvent>(n.payload()) {
                        Ok(event) => events.publish(event),
                        Err(err) => {
                            tracing::warn!(error = %err, "ignoring a malformed change notification")
                        }
                    },
                    Err(sqlx::Error::PoolClosed) => return,
                    // sqlx only listens again on the next call, so resyncing now
                    // would race the gap. Reconnect here and resync after LISTEN.
                    Ok(None) => {
                        tracing::warn!("lost the change listener's connection");
                        break;
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "lost the change listener's connection");
                        break;
                    }
                }
            }
        }
    }
}

async fn connect(options: &PgConnectOptions) -> sqlx::Result<PgListener> {
    // Keep LISTEN off the request pool. A stale connection after laptop sleep
    // must not consume one of the ten slots requests and extraction need.
    let url = options.to_url_lossy();
    let mut listener = PgListener::connect(url.as_str()).await?;
    listener.listen(CHANNEL).await?;
    Ok(listener)
}
