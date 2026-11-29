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
    let mut assets = String::from(
        "fn asset(path: &str) -> Option<(&'static str, &'static [u8])> { Some(match path {\n",
    );
    pack(dist, dist, &out, &mut assets);
    assets.push_str("_ => return None,\n}) }");
    fs::write(out.join("assets.rs"), assets).unwrap();

    println!("cargo:rerun-if-env-changed=WBD_BUNDLE");
    let daemon = out.join("wbd");
    if let Some(path) = env::var_os("WBD_BUNDLE").map(PathBuf::from) {
        println!("cargo:rerun-if-changed={}", path.display());
        // Carried as it is: a binary unpacked at startup is what a packed dropper looks like.
        fs::copy(path, daemon).expect("WBD_BUNDLE should name the Linux wbd");
    } else {
        fs::write(daemon, []).unwrap();
    }
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=workbench.rc");
    let version = env!("CARGO_PKG_VERSION");
    let numeric = format!(
        "{},{},{},0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    let rc = fs::read_to_string("workbench.rc")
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
    let file = out.join("workbench.rc");
    fs::write(&file, rc).unwrap();
    embed_resource::compile(file, embed_resource::NONE)
        .manifest_required()
        .unwrap();
}

fn pack(dir: &Path, base: &Path, out: &Path, table: &mut String) {
    let mut files: Vec<_> = dir.read_dir().unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    for file in files {
        if file.is_dir() {
            pack(&file, base, out, table);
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
        let packed = out.join("ui").join(&path);
        fs::create_dir_all(packed.parent().unwrap()).unwrap();
        fs::write(
            packed,
            miniz_oxide::deflate::compress_to_vec(&fs::read(file).unwrap(), 9),
        )
        .unwrap();
        table.push_str(&format!("{path:?} => ({mime:?}, include_bytes!(concat!(env!(\"OUT_DIR\"), \"/ui/\", {path:?}))),\n"));
    }
}
