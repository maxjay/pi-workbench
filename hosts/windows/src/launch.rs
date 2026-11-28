use std::process::Command;

pub fn command() -> Result<Command, String> {
    use crate::wsl;

    // A login shell, so wbd gets the PATH your terminal has, with pi,
    // claude and dova on it.
    match std::env::var("WBD") {
        Ok(path) => Ok(wsl::command(["sh", "-lc", r#"exec "$0""#, &path])),
        Err(_) => {
            wsl::install()?;
            Ok(wsl::command([
                "sh",
                "-lc",
                r#"exec "$HOME/.local/bin/wbd""#,
            ]))
        }
    }
}
