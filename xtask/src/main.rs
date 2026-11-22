//! Project build tool: `cargo xtask build [--debug]` and `cargo xtask serve [--debug] [port]`.
//! Replaces Trunk so nothing has to be installed globally. `serve` runs the
//! API server from `crates/server` in front of the built app.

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

/// The API server (`crates/server`) with the built app; the database is
/// `monkeytype.db` at the repository root.
fn serve(dist: &Path, port: u16) {
    let db = root().join("monkeytype.db");
    let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
    if let Err(e) = runtime.block_on(server::serve(dist.to_path_buf(), ([127, 0, 0, 1], port).into(), db)) {
        eprintln!("server failed: {e}");
        exit(1);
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
