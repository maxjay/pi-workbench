use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let dist = Path::new("../../app/ui/dist");
    println!("cargo:rerun-if-changed={}", dist.display());
    assert!(
        dist.join("index.html").is_file(),
        "build the UI with npm run build in app/ui first"
    );
    let mut assets =
        String::from("fn asset(path: &str) -> Option<(&'static str, u16)> { Some(match path {\n");
    let mut resources = String::new();
    let mut next_id = 2000u16;
    index_assets(dist, dist, &mut assets, &mut resources, &mut next_id);
    assets.push_str("_ => return None,\n}) }");
    fs::write(out.join("assets.rs"), assets).unwrap();

    println!("cargo:rerun-if-env-changed=WBD_BUNDLE");
    let daemon =
        PathBuf::from(env::var_os("WBD_BUNDLE").expect("set WBD_BUNDLE to the release Linux wbd"));
    println!("cargo:rerun-if-changed={}", daemon.display());
    let daemon = fs::read(daemon).expect("WBD_BUNDLE should name the Linux wbd");
    let digest = Sha256::digest(&daemon);
    let hash = digest
        .iter()
        .map(|byte| format!("0x{byte:02x}"))
        .collect::<Vec<_>>()
        .join(", ");
    let version = env!("CARGO_PKG_VERSION");
    fs::write(out.join("wbd.rs"), format!(
        "const WBD_LEN: usize = {};\nconst WBD_SHA256: [u8; 32] = [{hash}];\nconst WBD_URL: &str = \"https://github.com/maxjay/pi-workbench/releases/download/v{version}/wbd\";\n",
        daemon.len()
    )).unwrap();
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=workbench.rc");
    let numeric = format!(
        "{},{},{},0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    let mut rc = fs::read_to_string("workbench.rc")
        .unwrap()
        .replace("@VERSION@", version)
        .replace("@NUMERIC@", &numeric)
        .replace(
            "@ICON@",
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("icons/icon.ico")
                .display()
                .to_string()
                .replace('\\', "/"),
        );
    rc.push_str(&resources);
    let file = out.join("workbench.rc");
    fs::write(&file, rc).unwrap();
    embed_resource::compile(file, embed_resource::NONE)
        .manifest_required()
        .unwrap();
}

fn index_assets(
    dir: &Path,
    base: &Path,
    table: &mut String,
    resources: &mut String,
    next_id: &mut u16,
) {
    let mut files: Vec<_> = dir.read_dir().unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    for file in files {
        if file.is_dir() {
            index_assets(&file, base, table, resources, next_id);
            continue;
        }
        let path = file
            .strip_prefix(base)
            .unwrap()
            .to_str()
            .unwrap()
            .replace('\\', "/");
        let mime = match file.extension().and_then(|ext| ext.to_str()) {
            Some("html") => "text/html; charset=utf-8",
            Some("js") => "text/javascript; charset=utf-8",
            Some("css") => "text/css; charset=utf-8",
            Some("woff2") => "font/woff2",
            Some("svg") => "image/svg+xml",
            Some("png") => "image/png",
            Some("ico") => "image/x-icon",
            _ => "application/octet-stream",
        };
        let id = *next_id;
        *next_id = next_id.checked_add(1).expect("too many UI assets");
        table.push_str(&format!("{path:?} => ({mime:?}, {id}),\n"));
        let absolute = fs::canonicalize(&file)
            .unwrap()
            .display()
            .to_string()
            .replace('\\', "/");
        resources.push_str(&format!("\n{id} RCDATA \"{absolute}\""));
    }
}
