// Invoked by the CLI. Never print response bodies or credentials.
use crate::{Api, Provider, images};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{io::Write, path::Path};

pub fn supported(p: Provider) -> bool {
    matches!(p, Provider::Openai | Provider::Gemini | Provider::Grok)
        && std::env::var("SUPERCODE_IMAGES").as_deref() != Ok("0")
}

fn request(provider: Provider, prompt: &str) -> Result<(&'static str, Value)> {
    ensure!(
        !prompt.trim().is_empty() && prompt.len() <= 8000,
        "invalid image prompt"
    );
    Ok(match provider {
        Provider::Openai => (
            "https://api.openai.com/v1/images/generations",
            json!({"model":"gpt-image-2.5-flare","prompt":prompt,"n":1,"output_format":"png"}),
        ),
        Provider::Grok => (
            "https://api.x.ai/v1/images/generations",
            json!({"model":"grok-imagine-image-2.0","prompt":prompt,"response_format":"b64_json","n":1}),
        ),
        Provider::Gemini => (
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.1-flash-image:generateContent",
            json!({"contents":[{"parts":[{"text":prompt}]}],"generationConfig":{"responseModalities":["IMAGE"]}}),
        ),
        _ => anyhow::bail!("Image generation unavailable"),
    })
}

pub(crate) fn save(dir: &Path, body: &Value) -> Result<String> {
    let encoded = body["data"][0]["b64_json"]
        .as_str()
        .or_else(|| {
            body["candidates"][0]["content"]["parts"]
                .as_array()?
                .iter()
                .find_map(|part| part["inlineData"]["data"].as_str())
        })
        .context("No image returned")?;
    ensure!(
        encoded.len() <= images::LIMIT.div_ceil(3) * 4,
        "Image too large"
    );
    let data = STANDARD.decode(encoded)?;
    ensure!(data.len() <= images::LIMIT, "Image too large");
    let ext = match images::mime(&data)? {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        _ => "webp",
    };
    let name = format!("generated-{:016x}.{ext}", rand::random::<u64>());
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&data)?;
    file.persist_noclobber(dir.join(&name))
        .map_err(|e| e.error)?;
    Ok(name)
}

pub async fn generate(api: &Api, cwd: &str, prompt: &str) -> Result<String> {
    let (url, body) = request(api.provider, prompt)?;
    let key = api.key.as_ref().context("Missing provider key")?;
    crate::privacy::check(&body, Some(key))?;
    let req = api.client.post(url).json(&body);
    let req = if api.provider == Provider::Gemini {
        req.header("x-goog-api-key", key)
    } else {
        req.bearer_auth(key)
    };
    let mut response = req.send().await.context("Image request failed")?;
    ensure!(
        response.status().is_success(),
        "Image provider returned HTTP {}",
        response.status().as_u16()
    );
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            bytes.len() + chunk.len() <= images::LIMIT * 2,
            "Image response too large"
        );
        bytes.extend_from_slice(&chunk);
    }
    let data = serde_json::from_slice(&bytes)?;
    crate::usage::report(&data, None, None)?;
    save(Path::new(cwd), &data)
}
