//! `sontara setup`: a Sontara icon that opens WezTerm straight into
//! Sontara, fullscreen. No need to open WezTerm first and type `sontara`.
//!
//! It writes, next to Sontara's settings:
//! - `wezterm.lua`, a copy of `device/wezterm.lua` that knows where this
//!   sontara program is, and
//! - `sontara.ico` / `sontara.png`, the icon.
//!
//! Then it adds the icon where people look for programs:
//! - Windows: a "Sontara" shortcut on the desktop and in the Start menu.
//! - Linux: a "Sontara" entry in the app list, and with `--kiosk` (the
//!   device) one that starts Sontara when the device logs in.
//! - macOS: prints the command to run.
//!
//! On Windows, double-clicking sontara.exe does all of this by itself the
//! first time (see [`double_clicked`]), then opens in WezTerm.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

const WEZTERM_LUA: &str = include_str!("../device/wezterm.lua");
const ICON_ICO: &[u8] = include_bytes!("../device/icons/sontara.ico");
const ICON_PNG: &[u8] = include_bytes!("../device/icons/sontara.png");

/// What `setup` made, for the message afterwards.
pub struct Done {
    pub wezterm: PathBuf,
    pub config: PathBuf,
    pub shortcuts: Vec<PathBuf>,
}

/// The WezTerm config with this computer's Sontara path filled in.
pub fn config_text(sontara: &Path, kiosk: bool) -> String {
    let path = sontara.to_string_lossy();
    WEZTERM_LUA
        .replace("local SONTARA = nil", &format!("local SONTARA = [==[{path}]==]"))
        .replace("local KIOSK = true", &format!("local KIOSK = {kiosk}"))
}

/// Where the launcher's files go: next to config.toml.
fn files_dir() -> Result<PathBuf> {
    let config = crate::config::Config::path().context("couldn't find where Sontara keeps its settings")?;
    Ok(config.parent().map(Path::to_path_buf).unwrap_or_default())
}

/// Finds WezTerm's window program: `wezterm-gui.exe` on Windows (so no
/// console window flashes up), `wezterm` elsewhere.
pub fn find_wezterm(env: impl Fn(&str) -> Option<String>, exists: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let windows = cfg!(windows);
    let name = if windows { "wezterm-gui.exe" } else { "wezterm" };
    let sep = if windows { ';' } else { ':' };
    let mut places: Vec<PathBuf> = env("PATH")
        .unwrap_or_default()
        .split(sep)
        .filter(|d| !d.is_empty())
        .map(|d| PathBuf::from(d).join(name))
        .collect();
    if windows {
        for (var, rest) in [
            ("ProgramFiles", r"WezTerm\wezterm-gui.exe"),
            ("LOCALAPPDATA", r"Programs\WezTerm\wezterm-gui.exe"),
            ("USERPROFILE", r"scoop\apps\wezterm\current\wezterm-gui.exe"),
        ] {
            if let Some(base) = env(var) {
                places.push(PathBuf::from(base).join(rest));
            }
        }
    } else {
        places.extend(
            ["/usr/bin/wezterm", "/usr/local/bin/wezterm", "/Applications/WezTerm.app/Contents/MacOS/wezterm"]
                .map(PathBuf::from),
        );
    }
    places.into_iter().find(|p| exists(p))
}

/// The arguments that open WezTerm with Sontara's config.
pub fn wezterm_args(config: &Path) -> Vec<String> {
    vec![
        "--config-file".into(),
        config.to_string_lossy().into_owned(),
        "start".into(),
        "--class".into(),
        "Sontara".into(),
    ]
}

/// Does the whole setup. `kiosk`: restart Sontara if it quits, and on
/// Linux start it at login.
pub fn run(kiosk: bool) -> Result<Done> {
    let sontara = std::env::current_exe().context("couldn't find Sontara's own program")?;
    let Some(wezterm) = find_wezterm(|k| std::env::var(k).ok(), |p| p.is_file()) else {
        bail!(
            "WezTerm isn't installed (or Sontara can't find it).\n\
             Install it from https://wezterm.org/install/ {}and run this again.",
            if cfg!(windows) { "(or type: winget install wez.wezterm) " } else { "" }
        );
    };
    let dir = files_dir()?;
    std::fs::create_dir_all(&dir).with_context(|| format!("couldn't create {}", dir.display()))?;
    let config = dir.join("wezterm.lua");
    std::fs::write(&config, config_text(&sontara, kiosk))
        .with_context(|| format!("couldn't write {}", config.display()))?;
    let ico = dir.join("sontara.ico");
    let png = dir.join("sontara.png");
    std::fs::write(&ico, ICON_ICO)?;
    std::fs::write(&png, ICON_PNG)?;

    let shortcuts = shortcuts(&wezterm, &config, &ico, &png, kiosk)?;
    Ok(Done { wezterm, config, shortcuts })
}

/// Opens WezTerm with Sontara's config, as the shortcut does.
pub fn open_in_wezterm(done: &Done) -> Result<()> {
    Command::new(&done.wezterm)
        .args(wezterm_args(&done.config))
        .spawn()
        .with_context(|| format!("couldn't start {}", done.wezterm.display()))?;
    Ok(())
}

#[cfg(windows)]
fn shortcuts(wezterm: &Path, config: &Path, ico: &Path, _png: &Path, _kiosk: bool) -> Result<Vec<PathBuf>> {
    // PowerShell's WScript.Shell makes .lnk files; single quotes inside
    // PowerShell strings are doubled.
    let q = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let args = format!("--config-file \"{}\" start --class Sontara", config.to_string_lossy()).replace('\'', "''");
    let home = std::env::var("USERPROFILE").unwrap_or_default().replace('\'', "''");
    let script = format!(
        "$s = New-Object -ComObject WScript.Shell; \
         foreach ($dir in @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs'))) {{ \
           $l = $s.CreateShortcut((Join-Path $dir 'Sontara.lnk')); \
           $l.TargetPath = '{}'; $l.Arguments = '{args}'; $l.IconLocation = '{},0'; \
           $l.WorkingDirectory = '{home}'; $l.Description = 'Sontara market terminal'; $l.Save(); \
           Write-Output (Join-Path $dir 'Sontara.lnk') }}",
        q(wezterm),
        q(ico),
    );
    // Sent encoded (UTF-16, base64), so no quoting rules get in the way.
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let encoded = crate::graphics::base64(&utf16);
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &encoded])
        .output()
        .context("couldn't run PowerShell to make the shortcuts")?;
    if !out.status.success() {
        bail!("couldn't make the shortcuts: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn shortcuts(wezterm: &Path, config: &Path, _ico: &Path, png: &Path, kiosk: bool) -> Result<Vec<PathBuf>> {
    let base = directories::BaseDirs::new().context("couldn't find your home folder")?;
    let entry = desktop_entry(wezterm, config, png);
    let mut made = Vec::new();
    let apps = base.data_dir().join("applications");
    std::fs::create_dir_all(&apps)?;
    let file = apps.join("sontara.desktop");
    std::fs::write(&file, &entry)?;
    made.push(file);
    if kiosk {
        let autostart = base.config_dir().join("autostart");
        std::fs::create_dir_all(&autostart)?;
        let file = autostart.join("sontara.desktop");
        std::fs::write(&file, &entry)?;
        made.push(file);
    }
    Ok(made)
}

#[cfg(target_os = "macos")]
fn shortcuts(_: &Path, _: &Path, _: &Path, _: &Path, _: bool) -> Result<Vec<PathBuf>> {
    Ok(Vec::new())
}

/// A Linux app-list entry. `StartupWMClass` matches WezTerm's `--class`,
/// so the running window shows the Sontara icon in the dock.
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
pub fn desktop_entry(wezterm: &Path, config: &Path, png: &Path) -> String {
    let quote = |p: &Path| format!("\"{}\"", p.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\""));
    format!(
        "[Desktop Entry]\nType=Application\nName=Sontara\nComment=Market terminal\n\
         Exec={} --config-file {} start --class Sontara\nIcon={}\nTerminal=false\n\
         Categories=Office;Finance;\nStartupWMClass=Sontara\n",
        quote(wezterm),
        quote(config),
        png.to_string_lossy(),
    )
}

/// Plain-language result of `sontara setup`.
pub fn report(done: &Done) -> String {
    let mut s = String::from("Sontara is set up to open in WezTerm.\n\n");
    if done.shortcuts.is_empty() {
        s += &format!(
            "Start it with:\n  \"{}\" {}\n",
            done.wezterm.display(),
            wezterm_args(&done.config)
                .iter()
                .map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() })
                .collect::<Vec<_>>()
                .join(" ")
        );
    } else {
        s += "Open it from the Sontara icon:\n";
        for p in &done.shortcuts {
            s += &format!("  {}\n", p.display());
        }
        if cfg!(windows) {
            s += "\nTo keep it on the taskbar, right-click the Sontara icon in the Start menu and choose \"Pin to taskbar\".\n";
        }
    }
    s += &format!(
        "\nWezTerm settings for Sontara: {}\nF11 leaves fullscreen. Run `sontara setup` again after moving sontara to another folder.\n",
        done.config.display()
    );
    s
}

/// Windows: true when sontara.exe was double-clicked, so it got a console
/// window of its own rather than being typed into a terminal. Such a
/// console is only ever shared with Sontara itself.
#[cfg(windows)]
pub fn double_clicked() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
    }
    let mut ids = [0u32; 4];
    // SAFETY: the buffer is valid for 4 entries, and that's the count given.
    let n = unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) };
    n == 1
}

#[cfg(not(windows))]
pub fn double_clicked() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_knows_where_sontara_is() {
        let text = config_text(Path::new(r"C:\Apps\Sontara\sontara.exe"), false);
        assert!(text.contains(r"local SONTARA = [==[C:\Apps\Sontara\sontara.exe]==]"));
        assert!(text.contains("local KIOSK = false"));
        assert!(!text.contains("local SONTARA = nil"));
        let kiosk = config_text(Path::new("/usr/local/bin/sontara"), true);
        assert!(kiosk.contains("local KIOSK = true"));
        // The palette's cyan slot (the 7th ANSI colour) is a pale signal blue.
        assert!(text.contains("'#a57cf2', '#c4ceff'"));
    }

    #[test]
    fn finds_wezterm_on_the_path_first() {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let name = if cfg!(windows) { "wezterm-gui.exe" } else { "wezterm" };
        let env = |k: &str| (k == "PATH").then(|| format!("/nope{sep}/opt/wez"));
        let want = PathBuf::from("/opt/wez").join(name);
        assert_eq!(find_wezterm(env, |p| p == want), Some(want.clone()));
        assert_eq!(find_wezterm(|_| None, |_| false), None);
    }

    #[test]
    fn linux_entry_opens_wezterm_with_sontara() {
        let e = desktop_entry(
            Path::new("/usr/bin/wezterm"),
            Path::new("/home/a b/.config/sontara/wezterm.lua"),
            Path::new("/x/sontara.png"),
        );
        assert!(e.contains(
            "Exec=\"/usr/bin/wezterm\" --config-file \"/home/a b/.config/sontara/wezterm.lua\" start --class Sontara"
        ));
        assert!(e.contains("StartupWMClass=Sontara") && e.contains("Icon=/x/sontara.png"));
    }
}
