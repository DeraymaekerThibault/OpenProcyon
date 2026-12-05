//! Invite links (#833 phase B): `openprocyon://join/<code>` opens the game on the game list, joining that internet game
//! (`cli::from_link` turns the link into `--invite <code>`; a link's run takes no other argument).
//!
//! For a browser or a chat program to open such a link, the operating system must know the scheme. On Windows the game registers it
//! for the current user only (`HKEY_CURRENT_USER\Software\Classes\openprocyon`, no administrator rights), with the `reg` tool that
//! ships with Windows, when an interactive run starts and the scheme is not registered yet, or names a program that is gone, or
//! names a development build (under a `target` folder) while this one is not. A registration that names another program that still
//! exists is left alone. Each change is logged. Other systems: not yet (a Linux `.desktop` file with
//! `MimeType=x-scheme-handler/openprocyon` is a follow-up), so a link there does nothing and players paste the code instead.
use std::path::{Path, PathBuf};

/// The registry key of the scheme, under the current user.
#[cfg(windows)]
const KEY: &str = r"HKCU\Software\Classes\openprocyon";

/// The command a registered link runs: this program, given the link as its one argument.
pub fn command(program: &Path) -> String {
    format!("\"{}\" \"%1\"", program.display())
}

/// The program a registered command (`command`) starts.
pub fn program_of(command: &str) -> Option<PathBuf> {
    command.trim().strip_prefix('"')?.split_once('"').map(|(program, _)| PathBuf::from(program))
}

/// A development build: a program inside a Cargo `target` folder. The folder names are split on both separators, not by
/// `Path::components`, so a registered Windows path reads the same on every system (and in the tests on Linux).
fn development(program: &Path) -> bool {
    program.to_string_lossy().split(['/', '\\']).any(|c| c.eq_ignore_ascii_case("target"))
}

/// Whether this program (`program`) should register the scheme, given the command registered now (none: not registered).
pub fn should_register(program: &Path, registered: Option<&str>, exists: impl Fn(&Path) -> bool) -> bool {
    let Some(theirs) = registered.and_then(program_of) else { return true };
    if theirs == program {
        return false;
    }
    !exists(&theirs) || (development(&theirs) && !development(program))
}

/// Registers the scheme for this program when `should_register` says so, on a thread (the `reg` tool takes a moment). Windows only.
pub fn register_in_background() {
    #[cfg(windows)]
    {
        let Ok(program) = std::env::current_exe() else { return };
        let _ = std::thread::Builder::new().name("invite-links".into()).spawn(move || {
            let registered = query();
            if !should_register(&program, registered.as_deref(), Path::exists) {
                return;
            }
            match register(&program) {
                Ok(()) => bevy::log::info!("invite links: openprocyon:// links now open {}", program.display()),
                Err(why) => bevy::log::warn!("invite links: could not register openprocyon:// links ({why}); players paste the game code instead"),
            }
        });
    }
}

/// The command registered for the scheme now, if any.
#[cfg(windows)]
fn query() -> Option<String> {
    let out = reg(&["query", &format!(r"{KEY}\shell\open\command"), "/ve"]).ok()?;
    // `    (Default)    REG_SZ    "C:\...\openprocyon.exe" "%1"` (the value's name is in the system's language, the type is not).
    out.lines().find_map(|l| l.split_once("REG_SZ").map(|(_, v)| v.trim().to_string()))
}

#[cfg(windows)]
fn register(program: &Path) -> Result<(), String> {
    let open = format!(r"{KEY}\shell\open\command");
    reg(&["add", KEY, "/ve", "/d", "URL:OpenProcyon invite link", "/f"])?;
    reg(&["add", KEY, "/v", "URL Protocol", "/d", "", "/f"])?;
    reg(&["add", &open, "/ve", "/d", &command(program), "/f"])?;
    Ok(())
}

/// Runs the `reg` tool of Windows with `args`, without a console window: its output, or why it failed.
#[cfg(windows)]
fn reg(args: &[&str]) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("reg").args(args).creation_flags(CREATE_NO_WINDOW).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registered_command_names_its_program() {
        let program = Path::new(r"C:\Games\OpenProcyon\openprocyon.exe");
        assert_eq!(command(program), r#""C:\Games\OpenProcyon\openprocyon.exe" "%1""#);
        assert_eq!(program_of(&command(program)).as_deref(), Some(program));
        assert_eq!(program_of(r"C:\Games\openprocyon %1"), None);
    }

    #[test]
    fn the_scheme_is_taken_only_when_free_gone_or_a_development_build() {
        let release = Path::new(r"C:\Games\OpenProcyon\openprocyon.exe");
        let dev = Path::new(r"C:\src\OpenProcyon\game\target\fast\openprocyon.exe");
        let all = |_: &Path| true;
        assert!(should_register(release, None, all), "not registered yet");
        assert!(!should_register(release, Some(&command(release)), all), "already this program");
        assert!(should_register(release, Some(&command(dev)), all), "a release takes it from a development build");
        assert!(!should_register(dev, Some(&command(release)), all), "a development build leaves a release's alone");
        let other = Path::new(r"D:\Other\openprocyon.exe");
        assert!(!should_register(release, Some(&command(other)), all), "another install that still exists keeps it");
        assert!(should_register(release, Some(&command(other)), |_| false), "one that is gone does not");
        assert!(should_register(release, Some("garbage"), all), "an unreadable registration is replaced");
    }
}
