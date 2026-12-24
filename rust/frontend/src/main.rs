#![recursion_limit = "512"]
mod views;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;

fn main() {
    mount_to_body(views::Console);
}

#[wasm_bindgen]
pub async fn request(payload: String) -> Result<JsValue, JsValue> {
    let options = web_sys::RequestInit::new();
    options.set_method("POST");
    options.set_body(&payload.into());
    let headers = web_sys::Headers::new()?;
    headers.set("content-type", "application/json")?;
    options.set_headers(&headers);
    let response = window().fetch_with_str_and_init("api", &options);
    wasm_bindgen_futures::JsFuture::from(response).await
}

#[derive(Clone, serde::Deserialize)]
struct Session {
    id: i64,
    title: String,
    busy: bool,
}

#[derive(Clone, serde::Deserialize)]
struct EventRow {
    time: String,
    event: String,
    status: i32,
    ms: u64,
    ok: bool,
}

// One Leptos owner per WebView. Browser adapters feed backend snapshots here.
thread_local! {
    static SESSIONS: RwSignal<(i64, Vec<Session>)> = RwSignal::new((0, Vec::new()));
    static EVENTS: RwSignal<Vec<EventRow>> = RwSignal::new(Vec::new());
    static PAGE: RwSignal<String> = RwSignal::new("chat".into());
}

#[wasm_bindgen]
pub fn sessions(active: i32, rows: JsValue) -> Result<(), JsValue> {
    let rows = serde_wasm_bindgen::from_value(rows)?;
    SESSIONS.with(|s| s.set((active.into(), rows)));
    Ok(())
}

#[wasm_bindgen]
pub fn events(rows: JsValue) -> Result<(), JsValue> {
    let rows = serde_wasm_bindgen::from_value(rows)?;
    EVENTS.with(|s| s.set(rows));
    Ok(())
}

#[wasm_bindgen]
pub fn navigate(page: String) {
    PAGE.with(|s| s.set(page));
}

fn selected(name: &str) -> bool {
    PAGE.with(|s| s.with(|page| page == name))
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=window,js_name=switchSession)]
    fn switch_session(id: f64);
}
