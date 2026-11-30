use std::process::Command;

/// `wbd start --hold` in WSL: the wbd on your PATH, or the one `WBD` names (a path inside WSL).
pub fn command() -> Command {
    let wbd = std::env::var("WBD").unwrap_or_else(|_| "wbd".into());
    // A login shell, so wbd gets the PATH your terminal has, with pi,
    // claude and dova on it.
    crate::wsl::command(["sh", "-lc", r#"exec "$0" start --hold"#, &wbd])
}
