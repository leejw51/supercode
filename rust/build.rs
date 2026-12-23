use std::{env, fs, path::Path};
fn main() {
    println!("cargo:rerun-if-changed=event.capnp");
    capnpc::CompilerCommand::new()
        .file("event.capnp")
        .run()
        .unwrap();
    println!("cargo:rerun-if-changed=web/fonts");
    let mut files = fs::read_dir("web/fonts")
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    files.sort();
    let mut code = String::from("match name.as_str() {");
    for path in files {
        let mime = match path.extension().and_then(|s| s.to_str()) {
            Some("ttf") => "font/ttf",
            Some("woff") => "font/woff",
            Some("woff2") => "font/woff2",
            Some("txt") => "text/plain; charset=utf-8",
            _ => continue,
        };
        let name = path.file_name().unwrap().to_str().unwrap();
        code.push_str(&format!(
            "{name:?} => Some(({mime:?},include_bytes!({:?}).as_slice())),",
            path.canonicalize().unwrap()
        ));
    }
    code.push_str("_=>None }");
    fs::write(
        Path::new(&env::var("OUT_DIR").unwrap()).join("fonts.rs"),
        code,
    )
    .unwrap();
}
