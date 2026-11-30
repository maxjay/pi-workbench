//! The real wbd as a daemon, spoken to by pages.

mod common;

use std::path::Path;
use std::process::Command;

use common::Wbd;
use serde_json::{Value, json};

/// A daemon that finds no pi, claude or dova: what's installed here must not change the test.
fn wbd() -> Wbd {
    Wbd::start(&[
        ("WB_PI", Path::new("/nowhere/pi")),
        ("WB_CLAUDE", Path::new("/nowhere/claude")),
        ("WB_DOVA", Path::new("/nowhere/dova")),
        ("WSL_DISTRO_NAME", Path::new("Ubuntu")),
    ])
}

#[test]
fn a_page_hears_first_that_wbd_is_ready_then_its_terminals() {
    let wbd = wbd();
    assert_eq!(wbd.address["version"], env!("CARGO_PKG_VERSION"));
    let mut page = wbd.page();
    assert_eq!(
        page.next(),
        json!({
            "jsonrpc": "2.0",
            "method": "event",
            "params": { "event": "ready", "version": env!("CARGO_PKG_VERSION") },
        })
    );
    assert_eq!(
        page.next()["params"],
        json!({ "event": "terminals", "list": [] })
    );
}

#[test]
fn answers_health() {
    let wbd = wbd();
    let mut page = wbd.page();
    page.send(json!({ "jsonrpc": "2.0", "id": 1, "method": "health" }));
    assert_eq!(
        page.until(|line| line["id"] == 1),
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "kind": "health",
                "version": env!("CARGO_PKG_VERSION"),
                "distro": "Ubuntu",
                "pi": null,
                "claude": null,
                "dova": null,
            },
        })
    );
}

#[test]
fn refuses_what_it_cannot_read_and_keeps_going() {
    let wbd = wbd();
    let mut page = wbd.page();
    page.send_text("not json");
    page.send(json!({ "jsonrpc": "2.0", "id": 7, "method": "nope" }));
    page.send(json!({ "jsonrpc": "2.0", "id": 8, "method": "health" }));
    let mut said = Vec::new();
    while !said.iter().any(|line: &Value| line["id"] == 8) {
        said.push(page.next());
    }
    // An event has no id at all, so it is never the answer to a line without one.
    let by_id = |id: Value| {
        said.iter()
            .find(|line| line.get("id") == Some(&id))
            .expect("an answer")
    };
    assert_eq!(by_id(Value::Null)["error"]["data"]["kind"], "badRequest");
    assert_eq!(by_id(json!(7))["error"]["code"], -32600);
    assert_eq!(by_id(json!(8))["result"]["kind"], "health");
}

#[test]
fn only_a_page_with_the_token_from_the_app_gets_in() {
    let wbd = wbd();
    assert!(wbd.connect("/", None).is_err());
    assert!(wbd.connect("/?token=guess", None).is_err());
    let token = wbd.address["token"].as_str().unwrap();
    let path = format!("/?token={token}");
    assert!(wbd.connect(&path, Some("https://example.com")).is_err());
    assert!(wbd.connect(&path, Some("http://tauri.localhost")).is_ok());
}

#[test]
fn one_daemon_runs_for_every_start_and_every_page_hears_it() {
    let wbd = wbd();
    assert_eq!(wbd.started(), wbd.address, "the one that runs is reused");

    let (mut one, mut two) = (wbd.page(), wbd.page());
    let cwd = wbd.dir.path().display().to_string();
    one.send(json!({
        "jsonrpc": "2.0", "id": 1, "method": "terminal.open",
        "params": { "cwd": cwd, "cols": 80, "rows": 24 },
    }));
    let opened = one.until(|line| line["id"] == 1)["result"]["id"].clone();
    // The other page hears of it, and doesn't get the answer.
    let heard = two.until(|line| {
        line["params"]["event"] == "terminals" && line["params"]["list"] != json!([])
    });
    assert_eq!(heard["params"]["list"][0]["id"], opened);

    // A page that hangs up leaves the terminal running, and the next one is told of it.
    drop(one);
    drop(two);
    let mut three = wbd.page();
    three.next();
    assert_eq!(three.next()["params"]["list"][0]["id"], opened);
}

#[test]
fn stop_ends_it_and_start_starts_another() {
    let wbd = wbd();
    assert!(wbd.command("stop").status().unwrap().success());
    assert!(std::net::TcpStream::connect(("127.0.0.1", wbd.port())).is_err());
    assert!(!wbd.dir.path().join("data/wbd.json").exists());
    let again = wbd.started();
    assert_ne!(again["token"], wbd.address["token"]);
}

#[test]
fn prints_its_version_and_how_it_is_used() {
    let output = Command::new(env!("CARGO_BIN_EXE_wbd"))
        .arg("--version")
        .output()
        .expect("wbd runs");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        env!("CARGO_PKG_VERSION")
    );
    let output = Command::new(env!("CARGO_BIN_EXE_wbd"))
        .output()
        .expect("wbd runs");
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("wbd start"));
}
