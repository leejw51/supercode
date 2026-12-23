use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{fs::File, io::Read, path::Path};

pub const LIMIT: usize = 8 * 1024 * 1024;
pub type Images = Vec<Vec<u8>>;

pub(crate) fn mime(data: &[u8]) -> Result<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok("image/png")
    } else if data.starts_with(&[255, 216, 255]) {
        Ok("image/jpeg")
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Ok("image/webp")
    } else {
        bail!("expected PNG, JPEG or WebP image")
    }
}
pub fn validate(images: &Images) -> Result<()> {
    ensure!(
        images.len() <= 4 && images.iter().map(Vec::len).sum::<usize>() <= LIMIT,
        "attach at most 4 images, 8 MiB total"
    );
    for image in images {
        mime(image)?;
    }
    Ok(())
}
pub fn read(path: &Path) -> Result<Vec<u8>> {
    let mut data = vec![];
    File::open(path)
        .with_context(|| path.display().to_string())?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut data)?;
    mime(&data)?;
    Ok(data)
}
pub fn clipboard() -> Result<Vec<u8>> {
    let img = arboard::Clipboard::new()?
        .get_image()
        .context("copy an image to the clipboard first")?;
    let mut out = vec![];
    let mut enc = png::Encoder::new(&mut out, img.width as u32, img.height as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&img.bytes)?;
    Ok(out)
}
pub fn from_web(v: &Value) -> Result<Images> {
    let mut images = vec![];
    if let Some(list) = v.as_array() {
        ensure!(list.len() <= 4, "too many images");
        for data in list {
            images.push(STANDARD.decode(data.as_str().context("invalid image")?)?);
        }
    }
    validate(&images)?;
    Ok(images)
}
pub fn content(text: &str, images: &Images) -> Result<Value> {
    if images.is_empty() {
        return Ok(json!(text));
    }
    validate(images)?;
    let mut parts = vec![json!({"type":"input_text","text":text})];
    for data in images {
        let url = format!("data:{};base64,{}", mime(data)?, STANDARD.encode(data));
        parts.push(json!({"type":"input_image","image_url":url}));
    }
    Ok(Value::Array(parts))
}

pub fn capture() -> Result<Value> {
    use std::process::{Command, Stdio};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("screen.png");
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("/usr/sbin/screencapture");
        c.args(["-x", "-m", "-t", "png"]);
        c
    } else if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        Command::new("grim")
    } else {
        let mut c = Command::new("gnome-screenshot");
        c.arg("-f");
        c
    };
    let ok = cmd
        .arg(&path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::null())
        .status();
    ensure!(
        ok.is_ok_and(|s| s.success()) && path.is_file(),
        "Cannot capture the server display. Check Screen Recording permission and desktop availability."
    );
    if path.metadata()?.len() > LIMIT as u64 && cfg!(target_os = "macos") {
        let _ = Command::new("/usr/bin/sips")
            .args(["-Z", "2400"])
            .arg(&path)
            .output();
    }
    let data = read(&path)?;
    ensure!(data.len() <= LIMIT, "Screen exceeds 8 MiB");
    Ok(json!({"image":STANDARD.encode(data)}))
}
