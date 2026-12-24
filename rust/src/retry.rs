// Rust port of opencode c16e89ba4d packages/core/src/model-retry.ts
// and session/runner/retry.ts. MIT, see web/OPENCODE-LICENSE.txt.
// Only the provider request is replayed. Bash is outside the retry boundary.
use crate::{activity, audit};
use anyhow::{Context, Result};
use reqwest::{RequestBuilder, Response};
use std::time::Duration;

const MAX_RETRIES: u32 = 10;
const MAX_TIMEOUT_RETRIES: u32 = 3;

fn delay(attempt: u32, retry_after: Option<u64>) -> Duration {
    let base = (2000u64 << attempt.min(3)).min(10_000);
    let jittered =
        rand::Rng::gen_range(&mut rand::thread_rng(), (base * 8 / 10)..=(base * 12 / 10));
    Duration::from_millis(jittered).max(Duration::from_secs(retry_after.unwrap_or(0).min(900)))
}

pub async fn send(req: RequestBuilder, model: Option<&str>) -> Result<Response> {
    let mut timeouts = 0;
    for attempt in 0..=MAX_RETRIES {
        crate::journal::reserve(model)?;
        let mut event = audit::Event::start("inference");
        let res = req
            .try_clone()
            .context("cannot clone model request")?
            .send()
            .await;
        let minimum = match res {
            Ok(response) => {
                let code = response.status().as_u16();
                event.status(code.into());
                if attempt == MAX_RETRIES || !matches!(code, 408 | 429 | 500 | 502 | 503 | 504) {
                    return Ok(response);
                }
                response
                    .headers()
                    .get("retry-after")
                    .and_then(|s| s.to_str().ok()?.parse().ok())
            }
            Err(error) => {
                if error.is_timeout() {
                    timeouts += 1;
                }
                // Avoid retrying invalid credentials, TLS errors and malformed requests.
                let transient = error.is_timeout()
                    || std::iter::successors(std::error::Error::source(&error), |e| e.source())
                        .any(|e| {
                            use std::io::ErrorKind::*;
                            e.downcast_ref::<std::io::Error>().is_some_and(|e| {
                                matches!(
                                    e.kind(),
                                    ConnectionReset
                                        | ConnectionAborted
                                        | BrokenPipe
                                        | NetworkUnreachable
                                        | HostUnreachable
                                )
                            })
                        });
                if !transient || timeouts > MAX_TIMEOUT_RETRIES || attempt == MAX_RETRIES {
                    return Err(error.into());
                }
                None
            }
        };
        drop(event);
        let wait = delay(attempt, minimum);
        crate::journal::record(
            "retry",
            serde_json::json!({"attempt":attempt+1,"wait_ms":wait.as_millis()}),
        )?;
        activity::show(format!(
            "Provider retry {}/{MAX_RETRIES} in {}s",
            attempt + 1,
            wait.as_secs_f32().ceil()
        ));
        tokio::time::sleep(wait).await;
    }
    unreachable!()
}

#[test]
fn bounded_provider_retry() {
    assert_eq!(delay(2, Some(u64::MAX)), Duration::from_secs(900));
    assert!((1600..=2400).contains(&delay(0, None).as_millis()));
    assert!((8000..=12000).contains(&delay(9, None).as_millis()));
}
