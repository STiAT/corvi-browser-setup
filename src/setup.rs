//! Everything that changes the system: Flatpak, default browser, dock, marker.
//! Kept free of GUI code so it can be tested.

use std::io;
use std::path::{Path, PathBuf};
use tokio::process::Command;

pub const FLATHUB_URL: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";

/// System default list of pinned dock apps, as shipped by COSMIC.
pub const SYSTEM_FAVORITES: &str = "/usr/share/cosmic/com.system76.CosmicAppList/v1/favorites";

/// $XDG_CONFIG_HOME, or ~/.config
pub fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").unwrap_or_default();
            PathBuf::from(home).join(".config")
        })
}

/// Written once the user finished or skipped, so autostart stops showing it.
pub fn marker_path(config_home: &Path) -> PathBuf {
    config_home.join("corvi").join("browser-setup-done")
}

pub fn is_done(config_home: &Path) -> bool {
    marker_path(config_home).exists()
}

pub fn mark_done(config_home: &Path) -> io::Result<()> {
    let path = marker_path(config_home);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, "")
}

/// The user's own dock list (COSMIC saves it here once it differs from the default).
pub fn user_favorites_path(config_home: &Path) -> PathBuf {
    config_home
        .join("cosmic")
        .join("com.system76.CosmicAppList")
        .join("v1")
        .join("favorites")
}

/// Reads the quoted strings from a RON list like `["a", "b",]`.
pub fn parse_ron_string_list(text: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut item = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    if let Some(next) = chars.next() {
                        item.push(next);
                    }
                }
                '"' => break,
                _ => item.push(c),
            }
        }
        items.push(item);
    }
    items
}

pub fn format_ron_string_list(items: &[String]) -> String {
    let mut out = String::from("[\n");
    for item in items {
        let escaped = item.replace('\\', "\\\\").replace('"', "\\\"");
        out.push_str(&format!("    \"{escaped}\",\n"));
    }
    out.push(']');
    out
}

/// Puts `ids` at the front of `current`, keeping their order and skipping duplicates.
pub fn pin_first(current: &[String], ids: &[&str]) -> Vec<String> {
    let mut result: Vec<String> = ids.iter().map(|s| (*s).to_string()).collect();
    for item in current {
        if !result.contains(item) {
            result.push(item.clone());
        }
    }
    result
}

/// Pins the given apps at the start of the user's dock.
pub fn pin_to_dock(config_home: &Path, system_favorites: &Path, ids: &[&str]) -> io::Result<()> {
    let user = user_favorites_path(config_home);
    let current = std::fs::read_to_string(&user)
        .or_else(|_| std::fs::read_to_string(system_favorites))
        .map(|t| parse_ron_string_list(&t))
        .unwrap_or_default();
    let updated = pin_first(&current, ids);
    if let Some(dir) = user.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(user, format_ron_string_list(&updated))
}

/// Command lines run for an installation, in order.
pub fn install_commands(ids: &[&str]) -> Vec<Vec<String>> {
    let mut install = vec![
        "flatpak".to_string(),
        "install".into(),
        "--user".into(),
        "--noninteractive".into(),
        "-y".into(),
        "flathub".into(),
    ];
    install.extend(ids.iter().map(|s| (*s).to_string()));
    vec![
        vec![
            "flatpak".into(),
            "remote-add".into(),
            "--user".into(),
            "--if-not-exists".into(),
            "flathub".into(),
            FLATHUB_URL.into(),
        ],
        install,
    ]
}

/// Makes `id` the default for web links and HTML files.
pub fn default_browser_command(id: &str) -> Vec<String> {
    vec![
        "xdg-mime".into(),
        "default".into(),
        format!("{id}.desktop"),
        "x-scheme-handler/http".into(),
        "x-scheme-handler/https".into(),
        "text/html".into(),
    ]
}

/// The COSMIC dock reads the installed apps only when it starts, so a
/// browser pinned right after installing shows up empty (no icon, doesn't
/// start). Ending the dock process makes the panel start it again at once,
/// and the new dock sees the browser. Returns None if no dock is running.
pub fn dock_restart_command(proc_dir: &Path, uid: u32) -> Option<Vec<String>> {
    let pids = find_processes(proc_dir, "cosmic-app-list", Some(uid));
    if pids.is_empty() {
        return None;
    }
    let mut cmd = vec!["kill".to_string(), "-TERM".to_string()];
    cmd.extend(pids.iter().map(u32::to_string));
    Some(cmd)
}

fn current_uid() -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").ok().map(|m| m.uid())
}

async fn run(cmd: &[String]) -> Result<(), String> {
    let output = Command::new(&cmd[0])
        .args(&cmd[1..])
        .output()
        .await
        .map_err(|e| format!("could not run {}: {e}", cmd[0]))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let last = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        Err(format!("{} failed: {}", cmd[..2].join(" "), last.trim()))
    }
}

/// Installs the browsers, makes the first one the default and pins them all.
pub async fn install(ids: Vec<String>) -> Result<(), String> {
    install_into(&config_home(), Path::new(SYSTEM_FAVORITES), ids).await
}

pub async fn install_into(
    config_home: &Path,
    system_favorites: &Path,
    ids: Vec<String>,
) -> Result<(), String> {
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    for cmd in install_commands(&refs) {
        run(&cmd).await?;
    }
    if let Some(first) = refs.first() {
        // Not fatal: the browser works anyway, it just isn't the default.
        if let Err(e) = run(&default_browser_command(first)).await {
            eprintln!("setting the default browser failed: {e}");
        }
    }
    pin_to_dock(config_home, system_favorites, &refs)
        .map_err(|e| format!("could not pin to the dock: {e}"))?;
    // Not fatal: without it the dock entry works after the next login.
    let proc_dir = std::env::var_os("CORVI_PROC_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/proc"));
    match current_uid().and_then(|uid| dock_restart_command(&proc_dir, uid)) {
        Some(cmd) => {
            if let Err(e) = run(&cmd).await {
                eprintln!("could not restart the dock: {e}");
            }
        }
        None => eprintln!("no running dock found to restart"),
    }
    Ok(())
}

/// $XDG_DATA_HOME, or ~/.local/share
pub fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").unwrap_or_default();
            PathBuf::from(home).join(".local").join("share")
        })
}

/// Folders with the icons from Flathub's AppStream catalog: the user's copy
/// first, then the system-wide one.
pub fn appstream_icon_dirs(data_home: &Path, system_flatpak: &Path) -> Vec<PathBuf> {
    let tail = Path::new("appstream")
        .join("flathub")
        .join(std::env::consts::ARCH)
        .join("active")
        .join("icons");
    vec![
        data_home.join("flatpak").join(&tail),
        system_flatpak.join(&tail),
    ]
}

/// The largest catalog icon for `id`, if the catalog has been downloaded.
pub fn find_icon(dirs: &[PathBuf], id: &str) -> Option<PathBuf> {
    let file = format!("{id}.png");
    for size in ["128x128", "64x64"] {
        for dir in dirs {
            let path = dir.join(size).join(&file);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

/// Browser icons downloaded from Flathub during the image build
/// (see the browser-setup stage in the Containerfile): `<app-id>.png`.
pub const BUNDLED_ICONS: &str = "/usr/share/corvi-browser-setup/icons";

/// The icon for `id`: the one from the image first, then Flathub's catalog.
pub fn find_icon_with_bundled(bundled: &Path, dirs: &[PathBuf], id: &str) -> Option<PathBuf> {
    let path = bundled.join(format!("{id}.png"));
    if path.is_file() {
        return Some(path);
    }
    find_icon(dirs, id)
}

/// Icons for the given apps, as far as they are available.
pub fn find_icons(ids: &[&'static str]) -> Vec<(&'static str, PathBuf)> {
    let dirs = appstream_icon_dirs(&data_home(), Path::new("/var/lib/flatpak"));
    ids.iter()
        .filter_map(|id| {
            find_icon_with_bundled(Path::new(BUNDLED_ICONS), &dirs, id).map(|path| (*id, path))
        })
        .collect()
}

/// Downloads Flathub's catalog (names, icons) for the user, so the icons
/// are available before anything is installed.
pub async fn refresh_appstream() -> Result<(), String> {
    run(&install_commands(&[])[0]).await?;
    run(&[
        "flatpak".into(),
        "update".into(),
        "--user".into(),
        "--appstream".into(),
        "flathub".into(),
    ])
    .await
}

/// COSMIC's first-run wizard. If it's installed and not finished yet, the
/// browser setup waits for it on login, so the two don't open at once.
pub const INITIAL_SETUP_BIN: &str = "/usr/bin/cosmic-initial-setup";

/// The file cosmic-initial-setup creates when the user finishes (or skips) it.
/// It uses ~/.config, not $XDG_CONFIG_HOME.
pub fn initial_setup_marker(home: &Path) -> PathBuf {
    home.join(".config").join("cosmic-initial-setup-done")
}

/// PIDs of processes whose program name (argv[0] without its folder) is
/// exactly `name`, optionally only those of user `uid`. Unlike `pkill`, this
/// isn't cut off at 15 characters, so similar names never match.
pub fn find_processes(proc_dir: &Path, name: &str, uid: Option<u32>) -> Vec<u32> {
    use std::os::unix::fs::MetadataExt;
    let Ok(entries) = std::fs::read_dir(proc_dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            if let Some(uid) = uid
                && entry.metadata().ok()?.uid() != uid
            {
                return None;
            }
            let cmdline = std::fs::read(entry.path().join("cmdline")).ok()?;
            let argv0 = cmdline.split(|b| *b == 0).next()?;
            let argv0 = String::from_utf8_lossy(argv0);
            (Path::new(&*argv0).file_name()? == name).then_some(pid)
        })
        .collect()
}

/// Whether a cosmic-initial-setup process is running (looks through /proc).
pub fn initial_setup_running(proc_dir: &Path) -> bool {
    !find_processes(proc_dir, "cosmic-initial-setup", None).is_empty()
}

/// How long to keep waiting when the wizard isn't finished but also isn't
/// running (it may still be starting up right after login).
pub const INITIAL_SETUP_GRACE_SECS: u64 = 60;

#[derive(Debug, PartialEq, Eq)]
pub enum WaitStep {
    /// Open the browser setup now.
    Show,
    /// Check again in a moment.
    Wait,
    /// The wizard was closed without finishing; it comes back on the next
    /// login, so try again then.
    GiveUp,
}

/// Decides whether to open now, keep waiting for the wizard, or give up.
/// `idle_secs` is how long the wizard has been unfinished and not running.
pub fn next_wait_step(installed: bool, done: bool, running: bool, idle_secs: u64) -> WaitStep {
    if !installed || done {
        WaitStep::Show
    } else if running || idle_secs < INITIAL_SETUP_GRACE_SECS {
        WaitStep::Wait
    } else {
        WaitStep::GiveUp
    }
}

/// Whether a Flatpak app is already installed for this user. System-wide
/// Flatpaks don't count: browsers are always installed per user.
pub fn is_installed(id: &str) -> bool {
    std::process::Command::new("flatpak")
        .args(["info", "--user", id])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UPSTREAM: &str = r#"[
    "firefox",
    "com.system76.CosmicFiles",
    "com.system76.CosmicEdit",
]"#;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cbs-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_and_formats_round_trip() {
        let items = parse_ron_string_list(UPSTREAM);
        assert_eq!(
            items,
            [
                "firefox",
                "com.system76.CosmicFiles",
                "com.system76.CosmicEdit"
            ]
        );
        assert_eq!(
            parse_ron_string_list(&format_ron_string_list(&items)),
            items
        );
        assert_eq!(parse_ron_string_list("[]"), Vec::<String>::new());
        assert_eq!(parse_ron_string_list(r#"["a\"b"]"#), ["a\"b"]);
    }

    #[test]
    fn pins_first_without_duplicates() {
        let current: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        assert_eq!(pin_first(&current, &["x", "b"]), ["x", "b", "a", "c"]);
        assert_eq!(pin_first(&[], &["x"]), ["x"]);
    }

    #[test]
    fn pin_to_dock_uses_system_default_then_user_list() {
        let dir = tmp("dock");
        let system = dir.join("system-favorites");
        std::fs::write(&system, UPSTREAM).unwrap();
        let config = dir.join("config");

        pin_to_dock(&config, &system, &["org.mozilla.firefox"]).unwrap();
        let user = std::fs::read_to_string(user_favorites_path(&config)).unwrap();
        assert_eq!(
            parse_ron_string_list(&user),
            [
                "org.mozilla.firefox",
                "firefox",
                "com.system76.CosmicFiles",
                "com.system76.CosmicEdit"
            ]
        );

        // Second run builds on the user's list, not the system default
        pin_to_dock(&config, &system, &["com.brave.Browser"]).unwrap();
        let user = std::fs::read_to_string(user_favorites_path(&config)).unwrap();
        assert_eq!(
            parse_ron_string_list(&user)[..2],
            ["com.brave.Browser", "org.mozilla.firefox"]
        );
    }

    #[test]
    fn marker() {
        let dir = tmp("marker");
        assert!(!is_done(&dir));
        mark_done(&dir).unwrap();
        assert!(is_done(&dir));
    }

    /// Puts fake `flatpak` / `xdg-mime` scripts first in PATH that log their arguments.
    fn fake_tools(dir: &Path, flatpak_install_exit: i32) {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = dir.join("calls.log");
        for (name, body) in [
            (
                "flatpak",
                format!(
                    "echo \"flatpak $*\" >> {log}\n[ \"$1\" = install ] && {{ echo 'error: Unable to connect' >&2; exit {flatpak_install_exit}; }}\n[ \"$1\" = info ] && {{ for a; do last=$a; done; grep -qxF \"$last\" {installed} 2>/dev/null; exit $?; }}\nexit 0",
                    log = log.display(),
                    installed = dir.join("installed").display()
                ),
            ),
            (
                "xdg-mime",
                format!("echo \"xdg-mime $*\" >> {}", log.display()),
            ),
            ("kill", format!("echo \"kill $*\" >> {}", log.display())),
        ] {
            let path = bin.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn with_path<T>(dir: &Path, f: impl FnOnce() -> T) -> T {
        let old = std::env::var_os("PATH").unwrap_or_default();
        let mut new = std::ffi::OsString::from(dir.join("bin"));
        new.push(":");
        new.push(&old);
        // SAFETY: the install tests are the only ones that touch PATH, and
        // they run in one test function one after the other.
        unsafe { std::env::set_var("PATH", &new) };
        let out = f();
        unsafe { std::env::set_var("PATH", old) };
        out
    }

    #[test]
    fn install_end_to_end_with_fake_tools() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        // 1. Success: remote-add, install, default browser, dock
        let dir = tmp("install-ok");
        fake_tools(&dir, 0);
        let system = dir.join("system-favorites");
        std::fs::write(&system, UPSTREAM).unwrap();
        let config = dir.join("config");
        let ids = vec![
            "com.brave.Browser".to_string(),
            "org.mozilla.firefox".to_string(),
        ];
        // a fake /proc with this user's dock as PID 4242
        let proc_dir = dir.join("proc");
        std::fs::create_dir_all(proc_dir.join("4242")).unwrap();
        std::fs::write(proc_dir.join("4242/cmdline"), b"cosmic-app-list\0").unwrap();
        // SAFETY: see with_path
        unsafe { std::env::set_var("CORVI_PROC_DIR", &proc_dir) };
        let result = with_path(&dir, || rt.block_on(install_into(&config, &system, ids)));
        unsafe { std::env::remove_var("CORVI_PROC_DIR") };
        assert_eq!(result, Ok(()));
        let calls = std::fs::read_to_string(dir.join("calls.log")).unwrap();
        let calls: Vec<&str> = calls.lines().collect();
        assert_eq!(calls.len(), 4, "{calls:?}");
        assert!(calls[0].starts_with("flatpak remote-add --user --if-not-exists flathub"));
        assert_eq!(
            calls[1],
            "flatpak install --user --noninteractive -y flathub com.brave.Browser org.mozilla.firefox"
        );
        assert!(calls[2].starts_with("xdg-mime default com.brave.Browser.desktop"));
        // the dock is restarted last, after pinning, only for this user
        assert_eq!(calls[3], "kill -TERM 4242");
        let dock = std::fs::read_to_string(user_favorites_path(&config)).unwrap();
        assert_eq!(
            parse_ron_string_list(&dock)[..2],
            ["com.brave.Browser", "org.mozilla.firefox"]
        );

        // Catalog refresh and the installed check are per user as well
        with_path(&dir, || {
            rt.block_on(refresh_appstream()).unwrap();
            is_installed("org.mozilla.firefox");
        });
        let calls = std::fs::read_to_string(dir.join("calls.log")).unwrap();
        let flatpak_calls: Vec<&str> = calls
            .lines()
            .filter(|l| l.starts_with("flatpak "))
            .collect();
        assert_eq!(flatpak_calls.len(), 5, "{flatpak_calls:?}");
        for call in flatpak_calls {
            assert!(call.contains(" --user"), "not a user call: {call}");
            assert!(!call.contains("--system"), "system call: {call}");
        }

        // 2. Failure: error is reported, nothing pinned
        let dir = tmp("install-fail");
        fake_tools(&dir, 1);
        let config = dir.join("config");
        let result = with_path(&dir, || {
            rt.block_on(install_into(
                &config,
                &system,
                vec!["com.brave.Browser".to_string()],
            ))
        });
        let err = result.unwrap_err();
        assert!(
            err.contains("flatpak install failed: error: Unable to connect"),
            "{err}"
        );
        assert!(!user_favorites_path(&config).exists());

        // 3. "Already installed" only for what flatpak really reports
        //    (same test function, because PATH is shared between threads)
        let dir = tmp("is-installed");
        fake_tools(&dir, 0);
        with_path(&dir, || {
            // fresh system: nothing installed, also not Firefox
            for b in crate::browsers::BROWSERS {
                assert!(!is_installed(b.id), "{} reported as installed", b.id);
            }
            std::fs::write(dir.join("installed"), "com.brave.Browser\n").unwrap();
            assert!(is_installed("com.brave.Browser"));
            assert!(!is_installed("org.mozilla.firefox"));
        });
    }

    #[test]
    fn finds_largest_icon_user_before_system() {
        let dir = tmp("icons");
        let dirs = appstream_icon_dirs(&dir.join("data"), &dir.join("system"));
        assert!(dirs[0].ends_with(format!(
            "flatpak/appstream/flathub/{}/active/icons",
            std::env::consts::ARCH
        )));
        assert_eq!(find_icon(&dirs, "com.brave.Browser"), None);

        let put = |base: &PathBuf, size: &str| {
            let d = base.join(size);
            std::fs::create_dir_all(&d).unwrap();
            let f = d.join("com.brave.Browser.png");
            std::fs::write(&f, b"png").unwrap();
            f
        };
        let system_64 = put(&dirs[1], "64x64");
        assert_eq!(find_icon(&dirs, "com.brave.Browser"), Some(system_64));
        let user_64 = put(&dirs[0], "64x64");
        assert_eq!(find_icon(&dirs, "com.brave.Browser"), Some(user_64));
        let system_128 = put(&dirs[1], "128x128");
        assert_eq!(find_icon(&dirs, "com.brave.Browser"), Some(system_128));
    }

    #[test]
    fn bundled_icon_comes_first() {
        let dir = tmp("bundled");
        let bundled = dir.join("bundled");
        let dirs = appstream_icon_dirs(&dir.join("data"), &dir.join("system"));
        let catalog = dirs[0].join("128x128");
        std::fs::create_dir_all(&catalog).unwrap();
        std::fs::write(catalog.join("org.mozilla.firefox.png"), b"png").unwrap();
        // only the catalog has it
        assert_eq!(
            find_icon_with_bundled(&bundled, &dirs, "org.mozilla.firefox"),
            Some(catalog.join("org.mozilla.firefox.png"))
        );
        // the image's own copy wins
        std::fs::create_dir_all(&bundled).unwrap();
        std::fs::write(bundled.join("org.mozilla.firefox.png"), b"png").unwrap();
        assert_eq!(
            find_icon_with_bundled(&bundled, &dirs, "org.mozilla.firefox"),
            Some(bundled.join("org.mozilla.firefox.png"))
        );
        assert_eq!(
            find_icon_with_bundled(&bundled, &dirs, "com.brave.Browser"),
            None
        );
    }

    #[test]
    fn waits_for_cosmic_initial_setup() {
        use WaitStep::*;
        // wizard not installed, or already finished: open right away
        assert_eq!(next_wait_step(false, false, false, 0), Show);
        assert_eq!(next_wait_step(true, true, true, 0), Show);
        // wizard running: wait, however long it takes
        assert_eq!(next_wait_step(true, false, true, 0), Wait);
        assert_eq!(next_wait_step(true, false, true, 10_000), Wait);
        // not running yet right after login: wait a little
        assert_eq!(next_wait_step(true, false, false, 0), Wait);
        // closed without finishing: give up until the next login
        assert_eq!(
            next_wait_step(true, false, false, INITIAL_SETUP_GRACE_SECS),
            GiveUp
        );
    }

    #[test]
    fn detects_running_wizard_in_proc() {
        let proc_dir = tmp("proc");
        let add = |pid: &str, cmdline: &[u8]| {
            let d = proc_dir.join(pid);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("cmdline"), cmdline).unwrap();
        };
        add("100", b"/usr/bin/cosmic-panel\0");
        std::fs::create_dir_all(proc_dir.join("self")).unwrap();
        assert!(!initial_setup_running(&proc_dir));
        add("200", b"cosmic-initial-setup-helper\0");
        assert!(!initial_setup_running(&proc_dir));
        add("300", b"/usr/bin/cosmic-initial-setup\0--flag\0");
        assert!(initial_setup_running(&proc_dir));
        assert!(!initial_setup_running(&proc_dir.join("missing")));
    }

    #[test]
    fn finds_only_exact_process_names_of_this_user() {
        use std::os::unix::fs::MetadataExt;
        let proc_dir = tmp("proc-exact");
        let add = |pid: &str, cmdline: &[u8]| {
            let d = proc_dir.join(pid);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("cmdline"), cmdline).unwrap();
        };
        add("10", b"/usr/bin/cosmic-app-list\0");
        add("11", b"cosmic-app-list2\0"); // same first 15 characters
        add("12", b"cosmic-panel\0");
        add("13", b"\0"); // kernel threads have an empty cmdline
        let me = std::fs::metadata(&proc_dir).unwrap().uid();
        assert_eq!(find_processes(&proc_dir, "cosmic-app-list", Some(me)), [10]);
        assert!(find_processes(&proc_dir, "cosmic-app-list", Some(me + 1)).is_empty());
        assert_eq!(
            dock_restart_command(&proc_dir, me),
            Some(vec![
                "kill".to_string(),
                "-TERM".to_string(),
                "10".to_string()
            ])
        );
        assert_eq!(dock_restart_command(&proc_dir, me + 1), None);
    }

    #[test]
    fn initial_setup_marker_is_in_dot_config() {
        assert_eq!(
            initial_setup_marker(Path::new("/home/u")),
            Path::new("/home/u/.config/cosmic-initial-setup-done")
        );
    }

    #[test]
    fn commands() {
        let cmds = install_commands(&["org.mozilla.firefox", "com.brave.Browser"]);
        assert_eq!(cmds[0][..2], ["flatpak", "remote-add"]);
        assert!(cmds[0].contains(&"--user".to_string()));
        assert_eq!(
            cmds[1].join(" "),
            "flatpak install --user --noninteractive -y flathub org.mozilla.firefox com.brave.Browser"
        );
        assert_eq!(
            default_browser_command("org.mozilla.firefox").join(" "),
            "xdg-mime default org.mozilla.firefox.desktop x-scheme-handler/http x-scheme-handler/https text/html"
        );
    }
}
