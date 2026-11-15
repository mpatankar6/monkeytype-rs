//! Project build tool: `cargo xtask build [--debug]` and `cargo xtask serve [--debug] [port]`.
//! Replaces Trunk so nothing has to be installed globally.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{exit, Command},
};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

fn build(release: bool) -> PathBuf {
    let root = root();
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut cmd = Command::new(cargo);
    cmd.current_dir(&root)
        .args(["build", "--package", "web", "--target", "wasm32-unknown-unknown"]);
    if release {
        cmd.arg("--release");
    }
    if !cmd.status().expect("failed to run cargo").success() {
        exit(1);
    }

    let profile = if release { "release" } else { "debug" };
    let wasm = root.join(format!("target/wasm32-unknown-unknown/{profile}/web.wasm"));
    let dist = root.join("dist");
    let _ = fs::remove_dir_all(&dist);
    fs::create_dir_all(&dist).unwrap();

    wasm_bindgen_cli_support::Bindgen::new()
        .input_path(&wasm)
        .web(true)
        .unwrap()
        .debug(!release)
        .generate(&dist)
        .unwrap_or_else(|e| {
            eprintln!("wasm-bindgen failed: {e}");
            exit(1)
        });

    fs::copy(root.join("web/index.html"), dist.join("index.html")).unwrap();
    copy_dir(&root.join("web/static"), &dist);
    println!("built {}", dist.display());
    dist
}

fn serve(dist: &Path, port: u16) {
    let server = tiny_http::Server::http(("127.0.0.1", port)).expect("could not bind port");
    println!("serving on http://127.0.0.1:{port}");
    for req in server.incoming_requests() {
        let url = req.url().split('?').next().unwrap_or("/").trim_start_matches('/');
        let rel = if url.is_empty() { "index.html" } else { url };
        let mut path = dist.join(rel);
        // Unknown paths fall back to index.html so client-side routes work.
        if rel.contains("..") || !path.is_file() {
            path = dist.join("index.html");
        }
        let mime = match path.extension().and_then(|e| e.to_str()) {
            Some("html") => "text/html; charset=utf-8",
            Some("js") => "text/javascript",
            Some("wasm") => "application/wasm",
            Some("css") => "text/css",
            Some("json") => "application/json",
            Some("svg") => "image/svg+xml",
            Some("png") => "image/png",
            Some("woff2") => "font/woff2",
            Some("wav") => "audio/wav",
            _ => "application/octet-stream",
        };
        let body = fs::read(&path).unwrap_or_default();
        let header = tiny_http::Header::from_bytes("Content-Type", mime).unwrap();
        let _ = req.respond(tiny_http::Response::from_data(body).with_header(header));
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let release = !args.iter().any(|a| a == "--debug");
    match args.first().map(String::as_str) {
        Some("build") => {
            build(release);
        }
        Some("serve") => {
            let port = args.iter().find_map(|a| a.parse().ok()).unwrap_or(8080);
            let dist = build(release);
            serve(&dist, port);
        }
        _ => {
            eprintln!("usage: cargo xtask build [--debug] | cargo xtask serve [--debug] [port]");
            exit(2);
        }
    }
}
