// Per-turn snapshots bound memory even when a tab is suspended. The channel
// never holds a run alive and subscribers cannot dispatch model actions.
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tokio::sync::watch;

type Snapshot = BTreeMap<String, Arc<Value>>;
pub type Feed = watch::Sender<Snapshot>;
tokio::task_local! {pub static NODE: (Feed,String);}

pub fn publish(phase: &str, chars: usize, text: &str) {
    let update = |feed: &Feed, id: &str| {
        feed.send_modify(|map| {
            let seq = map.get(id).and_then(|v| v["seq"].as_u64()).unwrap_or(0) + 1;
            let item = json!({"phase":phase,"chars":chars,"text":text,"seq":seq});
            map.insert(id.to_owned(), Arc::new(item));
        });
    };
    if NODE.try_with(|(feed, id)| update(feed, id)).is_err() {
        let _ = crate::activity::CURRENT.try_with(|run| update(&run.live, "coding"));
    }
}

pub fn response(
    run: &crate::activity::Run,
    auth: Arc<std::sync::Mutex<crate::auth::Auth>>,
    token: String,
) -> axum::response::Response {
    use axum::{body::Body, response::IntoResponse};
    let mut rx = run.live.subscribe();
    rx.mark_changed();
    // Publish immediately. A slow subscriber automatically catches up to the latest snapshot.
    let state = (rx, auth, token, Snapshot::new());
    let stream =
        futures_util::stream::unfold(state, |(mut rx, auth, token, previous)| async move {
            let heartbeat = tokio::select! {
                _=crate::STOP.cancelled()=>return None,
                result=rx.changed()=>{result.ok()?;false},
                _=tokio::time::sleep(Duration::from_secs(5))=>true,
            };
            if !auth.lock().ok()?.valid(&token) {
                return None;
            }
            let (mut line, snapshot) = if heartbeat {
                (Vec::new(), previous)
            } else {
                let current = rx.borrow_and_update().clone();
                let changes: BTreeMap<_, _> = current
                    .iter()
                    .filter(|(key, v)| previous.get(*key).is_none_or(|old| !Arc::ptr_eq(old, v)))
                    .map(|(key, v)| (key, v.as_ref()))
                    .collect();
                (serde_json::to_vec(&changes).ok()?, current)
            };
            line.push(b'\n');
            Some((
                Ok::<_, std::convert::Infallible>(line),
                (rx, auth, token, snapshot),
            ))
        });
    (
        [
            ("content-type", "application/x-ndjson"),
            ("x-accel-buffering", "no"),
        ],
        Body::from_stream(stream),
    )
        .into_response()
}
