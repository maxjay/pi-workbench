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
fn no_web_page_but_the_app_gets_in() {
    let wbd = wbd();
    assert!(wbd.connect(Some("https://example.com")).is_err());
    assert!(wbd.connect(Some("http://tauri.localhost")).is_ok());
    assert!(wbd.connect(None).is_ok());
}

#[test]
fn every_page_hears_it_and_what_a_page_started_outlives_it() {
    let wbd = wbd();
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
fn a_second_one_on_the_same_port_stops() {
    let wbd = wbd();
    let second = Command::new(env!("CARGO_BIN_EXE_wbd"))
        .arg("serve")
        .env("WBD_PORT", wbd.port().to_string())
        .env("WB_DATA_DIR", wbd.dir.path().join("second"))
        .output()
        .expect("wbd runs");
    assert!(!second.status.success());
    assert!(String::from_utf8_lossy(&second.stderr).contains("Is wbd running already?"));
}

#[test]
fn told_to_stop_it_stops() {
    let mut wbd = wbd();
    assert!(wbd.stop().success());
    assert!(std::net::TcpStream::connect(("127.0.0.1", wbd.port())).is_err());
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
    assert!(String::from_utf8_lossy(&output.stderr).contains("wbd serve"));
}
