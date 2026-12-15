//! `GET /api/events`: every change, as server-sent events.

use std::{convert::Infallible, time::Duration};

use axum::{
    extract::State,
    http::{HeaderName, HeaderValue},
    response::{
        IntoResponse,
        sse::{Event, KeepAlive, Sse},
    },
};
use futures_util::stream;
use tokio::sync::broadcast::error::RecvError;

use crate::{auth::session::CurrentUser, events::ChangeEvent, state::AppState};

const HEARTBEAT: Duration = Duration::from_secs(25);

pub async fn stream(State(state): State<AppState>, _: CurrentUser) -> impl IntoResponse {
    let rx = state.events.subscribe();
    let events = stream::unfold(rx, |mut rx| async move {
        let event = match rx.recv().await {
            Ok(event) => event,
            Err(RecvError::Lagged(_)) => ChangeEvent::Resync,
            Err(RecvError::Closed) => return None,
        };
        let data = serde_json::to_string(&event).expect("change events serialize");
        Some((Ok::<_, Infallible>(Event::default().data(data)), rx))
    });
    // nginx would otherwise buffer the stream.
    (
        [(
            HeaderName::from_static("x-accel-buffering"),
            HeaderValue::from_static("no"),
        )],
        Sse::new(events).keep_alive(KeepAlive::new().interval(HEARTBEAT)),
    )
}
