#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Lightweight root launcher placed at `<Root>\argus.exe` in portable packages.
//! It forwards invocations to `<Root>\Program\argus.exe` without linking the
//! main application or UI stack.

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const PROGRAM_DIR: &str = "Program";
const TARGET_EXE: &str = "argus.exe";

fn target_exe_from_self(self_exe: &Path) -> Option<PathBuf> {
    let root = self_exe.parent()?;
    Some(root.join(PROGRAM_DIR).join(TARGET_EXE))
}

fn should_wait_for_child(args: &[OsString]) -> bool {
    args.iter().any(|arg| {
        let Some(text) = arg.to_str() else {
            return false;
        };
        text == "--mcp" || text == "--probe-hwnd-presentation" || text.starts_with("--argus-")
    })
}

fn is_same_file(first: &Path, second: &Path) -> bool {
    match (fs::canonicalize(first), fs::canonicalize(second)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(windows)]
fn show_error(message: &str) {
    use windows::{
        Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
        core::PCWSTR,
    };

    let title: Vec<u16> = "Argus".encode_utf16().chain(Some(0)).collect();
    let body: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(body.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_error(message: &str) {
    eprintln!("Argus: {message}");
}

fn main() {
    let self_exe = match std::env::current_exe() {
        Ok(path) => path,
        Err(error) => {
            show_error(&format!("Failed to locate launcher executable: {error}"));
            std::process::exit(1);
        }
    };
    let Some(target) = target_exe_from_self(&self_exe) else {
        show_error("Failed to determine portable root directory.");
        std::process::exit(2);
    };
    if !target.is_file() || is_same_file(&self_exe, &target) {
        show_error(&format!(
            "Could not find {} next to the launcher.",
            target.display()
        ));
        std::process::exit(2);
    }

    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let mut command = Command::new(&target);
    command.args(&args);

    if should_wait_for_child(&args) {
        command
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());
        match command.status() {
            Ok(status) => std::process::exit(status.code().unwrap_or(1)),
            Err(error) => {
                show_error(&format!("Failed to run {}: {error}", target.display()));
                std::process::exit(1);
            }
        }
    } else {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Err(error) = command.spawn() {
            show_error(&format!("Failed to start {}: {error}", target.display()));
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{should_wait_for_child, target_exe_from_self};
    use std::{ffi::OsString, path::PathBuf};

    #[test]
    fn resolves_program_subdirectory_target() {
        let self_exe = PathBuf::from(r"D:\Portable\Argus\argus.exe");
        assert_eq!(
            target_exe_from_self(&self_exe),
            Some(PathBuf::from(r"D:\Portable\Argus\Program\argus.exe"))
        );
    }

    #[test]
    fn detects_synchronous_helper_arguments() {
        let to_args = |items: &[&str]| items.iter().map(OsString::from).collect::<Vec<_>>();
        assert!(should_wait_for_child(&to_args(&["--mcp"])));
        assert!(should_wait_for_child(&to_args(&["--argus-updater-check"])));
        assert!(should_wait_for_child(&to_args(&[
            "--argus-build-info",
            "--test"
        ])));
        assert!(should_wait_for_child(&to_args(&[
            "--probe-hwnd-presentation"
        ])));
        assert!(!should_wait_for_child(&to_args(&[])));
        assert!(!should_wait_for_child(&to_args(&["--hidden"])));
        assert!(!should_wait_for_child(&to_args(&["--page", "processes"])));
    }
}
