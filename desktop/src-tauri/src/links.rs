//! The project links of the About screen, opened in the system browser.
//!
//! The window never navigates and the webview cannot ask for an arbitrary URL: it names one
//! of two fixed targets and this module maps it to a constant.

use std::process::{Command, Stdio};

pub const SITE: &str = "https://diegocancela.cc";
pub const REPO: &str = env!("CARGO_PKG_REPOSITORY");

fn url(target: &str) -> Option<&'static str> {
    match target {
        "site" => Some(SITE),
        "repo" => Some(REPO),
        _ => None,
    }
}

fn opener(url: &str) -> Command {
    #[cfg(target_os = "linux")]
    {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    }
    #[cfg(target_os = "macos")]
    {
        let mut c = Command::new("open");
        c.arg(url);
        c
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c.creation_flags(CREATE_NO_WINDOW);
        c
    }
}

/// Opens `target` ("site" or "repo") with the system's default handler. No shell is involved.
pub fn open(target: &str) -> Result<(), String> {
    let url = url(target).ok_or_else(|| format!("unknown link: {target}"))?;
    let mut child = opener(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    // Reap the helper so it does not stay a zombie.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_two_known_targets_resolve() {
        assert_eq!(url("site"), Some(SITE));
        assert_eq!(url("repo"), Some(REPO));
        assert_eq!(url("https://example.com"), None);
        assert_eq!(url(""), None);
    }

    #[test]
    fn links_are_https_and_without_whitespace() {
        for u in [SITE, REPO] {
            assert!(u.starts_with("https://"), "{u}");
            assert!(!u.contains(char::is_whitespace), "{u}");
        }
    }
}
