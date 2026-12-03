//! Opening a panel in its own terminal window or tab (`pop news`).
//!
//! Sontara starts itself again with the panel's name (`sontara news AAPL`)
//! inside a new terminal. Which terminal depends on the system:
//!
//! - Windows: a new tab in Windows Terminal, or a new console window.
//! - Linux inside tmux: a new tmux window.
//! - Inside WezTerm: a new tab in the same window, or a split pane beside
//!   Sontara when `SONTARA_WEZTERM_SPLIT` is set (the device's kiosk setup
//!   has no tab bar, so panes are easier to see there).
//! - Linux desktop: $TERMINAL if set, then the usual terminals in turn.

use std::process::{Command, Stdio};

/// Windows only: `cmd /C start` opens a console window of its own.
const NEW_CONSOLE: &str = "cmd.exe";

/// One way to start a program in a new terminal.
#[derive(Debug, Clone, PartialEq)]
pub struct Launcher {
    pub name: &'static str,
    pub program: String,
    /// Arguments that come before Sontara's own command line.
    pub prefix: Vec<String>,
}

fn l(name: &'static str, program: &str, prefix: &[&str]) -> Launcher {
    Launcher { name, program: program.into(), prefix: prefix.iter().map(|s| s.to_string()).collect() }
}

/// The launchers to try, best first. `env` reads an environment variable,
/// so tests can pretend to be any system.
pub fn launchers(windows: bool, env: impl Fn(&str) -> Option<String>) -> Vec<Launcher> {
    let mut list = Vec::new();
    if !windows && env("TMUX").is_some() {
        list.push(l("a new tmux window", "tmux", &["new-window"]));
    }
    // Inside WezTerm (the Sontara launcher opens it), on any system.
    if env("WEZTERM_PANE").is_some() {
        if env("SONTARA_WEZTERM_SPLIT").is_some_and(|v| !v.is_empty() && v != "0") {
            list.push(l("a split pane", "wezterm", &["cli", "split-pane", "--right", "--percent", "45", "--"]));
        }
        list.push(l("a new WezTerm tab", "wezterm", &["cli", "spawn", "--"]));
    }
    if windows {
        list.extend([
            l("a new Windows Terminal tab", "wt.exe", &["-w", "0", "new-tab"]),
            l("a new window", NEW_CONSOLE, &[]),
        ]);
        return list;
    }
    if let Some(t) = env("TERMINAL").filter(|t| !t.trim().is_empty()) {
        list.push(Launcher { name: "a new terminal window", program: t, prefix: vec!["-e".into()] });
    }
    list.extend([
        l("a new terminal window", "x-terminal-emulator", &["-e"]),
        l("a new GNOME Terminal window", "gnome-terminal", &["--"]),
        l("a new Ptyxis window", "ptyxis", &["--new-window", "--"]),
        l("a new Konsole window", "konsole", &["-e"]),
        l("a new kitty window", "kitty", &[]),
        l("a new WezTerm window", "wezterm", &["start", "--"]),
        l("a new Alacritty window", "alacritty", &["-e"]),
        l("a new foot window", "foot", &[]),
        l("a new Xfce Terminal window", "xfce4-terminal", &["-x"]),
        l("a new xterm window", "xterm", &["-e"]),
    ]);
    list
}

/// Starts `sontara <args>` in a new terminal. Returns where it opened, or
/// a message saying how to do it by hand.
pub fn open(args: &[String]) -> Result<&'static str, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Couldn't find Sontara's own program: {e}"))?;
    let exe = exe.to_string_lossy().to_string();
    for launcher in launchers(cfg!(windows), |k| std::env::var(k).ok()) {
        let mut cmd = if cfg!(windows) && launcher.program == NEW_CONSOLE {
            new_console(&exe, args)
        } else {
            let mut c = Command::new(&launcher.program);
            c.args(&launcher.prefix).arg(&exe).args(args);
            c
        };
        let started = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        if started.is_ok() {
            return Ok(launcher.name);
        }
    }
    Err(format!("Couldn't open a new terminal. Open one yourself and run: sontara {}", args.join(" ")))
}

/// `cmd /C start "Sontara" "C:\...\sontara.exe" news AAPL`. `start` takes the
/// first quoted word as the window title, and cmd has its own quoting rules,
/// so this line is written out by hand.
#[cfg(windows)]
fn new_console(exe: &str, args: &[String]) -> Command {
    use std::os::windows::process::CommandExt;
    let mut c = Command::new(NEW_CONSOLE);
    c.raw_arg(format!("/C start \"Sontara\" \"{exe}\" {}", args.join(" ")));
    c
}

#[cfg(not(windows))]
fn new_console(_exe: &str, _args: &[String]) -> Command {
    Command::new(NEW_CONSOLE)
}

/// Opens a web link in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Only web links can be opened.".into());
    }
    let mut cmd = browser_command(url);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn().map(|_| ()).map_err(|e| format!("Couldn't open the browser ({e}). The link is {url}"))
}

#[cfg(windows)]
fn browser_command(url: &str) -> Command {
    use std::os::windows::process::CommandExt;
    // `start "" "url"`: the empty title keeps start from eating the link,
    // and the quotes keep cmd from splitting it at & signs.
    let mut c = Command::new("cmd.exe");
    c.raw_arg(format!("/C start \"\" \"{}\"", url.replace('"', "%22")));
    c
}

#[cfg(target_os = "macos")]
fn browser_command(url: &str) -> Command {
    let mut c = Command::new("open");
    c.arg(url);
    c
}

#[cfg(not(any(windows, target_os = "macos")))]
fn browser_command(url: &str) -> Command {
    let mut c = Command::new("xdg-open");
    c.arg(url);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_prefers_windows_terminal_tabs() {
        let list = launchers(true, |_| None);
        assert_eq!(list[0].program, "wt.exe");
        assert_eq!(list[1].program, NEW_CONSOLE);
    }

    #[test]
    fn linux_prefers_tmux_then_the_chosen_terminal() {
        let env = |k: &str| match k {
            "TMUX" => Some("/tmp/tmux-1000/default,1,0".to_string()),
            "TERMINAL" => Some("kitty".to_string()),
            _ => None,
        };
        let list = launchers(false, env);
        assert_eq!((list[0].program.as_str(), list[1].program.as_str()), ("tmux", "kitty"));
        assert!(list.iter().any(|l| l.program == "gnome-terminal"));
        assert_eq!(launchers(false, |_| None)[0].program, "x-terminal-emulator");
    }

    #[test]
    fn wezterm_opens_tabs_or_split_panes() {
        let list = launchers(false, |k| (k == "WEZTERM_PANE").then(|| "0".to_string()));
        assert_eq!(list[0].prefix[..2], ["cli", "spawn"]);
        let kiosk = |k: &str| match k {
            "WEZTERM_PANE" => Some("0".to_string()),
            "SONTARA_WEZTERM_SPLIT" => Some("1".to_string()),
            _ => None,
        };
        assert_eq!(launchers(false, kiosk)[0].prefix[..2], ["cli", "split-pane"]);
        // The Windows launcher opens WezTerm too: panes there, not Windows Terminal.
        assert_eq!(launchers(true, kiosk)[0].prefix[..2], ["cli", "split-pane"]);
        assert_eq!(launchers(true, kiosk).last().unwrap().program, NEW_CONSOLE);
    }
}
