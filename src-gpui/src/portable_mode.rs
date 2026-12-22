//! Marker-activated portable layout support:
//! `<Root>\argus.exe` (launcher), `<Root>\portable` (marker file),
//! `<Root>\Program\argus.exe` (main binary), and `<Root>\Data\` (user data).

use std::path::{Path, PathBuf};

pub(crate) const MARKER_FILE: &str = "portable";
pub(crate) const PROGRAM_DIR: &str = "Program";
pub(crate) const DATA_DIR: &str = "Data";
pub(crate) const LAUNCHER_EXE: &str = "argus.exe";

const TEST_ID_PREFIX: &str = "dev.argus.taskmanager.test.";

/// Resolves the portable root folder from an executable path when a `portable`
/// marker file exists either beside the executable or one level above a
/// `Program` subdirectory.
pub(crate) fn root_from_exe(exe: &Path) -> Option<PathBuf> {
    let exe_dir = exe.parent()?;
    if exe_dir.join(MARKER_FILE).is_file() {
        return Some(exe_dir.to_path_buf());
    }
    if exe_dir
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(PROGRAM_DIR))
    {
        let parent = exe_dir.parent()?;
        if parent.join(MARKER_FILE).is_file() {
            return Some(parent.to_path_buf());
        }
    }
    None
}

/// Resolves the portable root for the running process, mapping an elevated
/// administrator copy back to its original executable location.
pub(crate) fn root(id: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let origin = if argus_service::admin::is_copy(&exe, id) {
        argus_service::admin::source(id).unwrap_or(exe)
    } else {
        exe
    };
    root_from_exe(&origin)
}

/// Maps a portable root and application identifier to its user data folder.
/// The default identifier stores all user files directly inside `<Root>\Data`.
pub(crate) fn data_dir_from_root(root: &Path, id: &str, default_id: &str) -> PathBuf {
    if id.eq_ignore_ascii_case(default_id) {
        root.join(DATA_DIR)
    } else {
        root.join(DATA_DIR).join("profiles").join(id)
    }
}

/// Returns the portable `Data` directory for `id` when marker-activated
/// portable mode is active. Test identities stay isolated.
pub(crate) fn data_dir(id: &str) -> Option<PathBuf> {
    if id.starts_with(TEST_ID_PREFIX) {
        return None;
    }
    root(id).map(|root| data_dir_from_root(&root, id, &crate::default_identifier()))
}

/// Returns `<Root>\argus.exe` when portable mode is active and the root
/// launcher file exists.
pub(crate) fn launcher_exe(id: &str) -> Option<PathBuf> {
    if id.starts_with(TEST_ID_PREFIX) {
        return None;
    }
    let root = root(id)?;
    let candidate = root.join(LAUNCHER_EXE);
    candidate.is_file().then_some(candidate)
}

#[cfg(test)]
mod tests {
    use super::{DATA_DIR, MARKER_FILE, PROGRAM_DIR, data_dir_from_root, root_from_exe};
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn temp_root(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "argus-portable-mode-{name}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_marker_above_program_directory() {
        let root = temp_root("program");
        let program = root.join(PROGRAM_DIR);
        fs::create_dir_all(&program).unwrap();
        fs::write(root.join(MARKER_FILE), b"").unwrap();
        let exe = program.join("argus.exe");

        assert_eq!(root_from_exe(&exe), Some(root.clone()));

        let lower = root.join("program").join("argus.exe");
        assert_eq!(root_from_exe(&lower), Some(root.clone()));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_marker_beside_executable() {
        let root = temp_root("beside");
        fs::write(root.join(MARKER_FILE), b"").unwrap();
        assert_eq!(root_from_exe(&root.join("argus.exe")), Some(root.clone()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn ignores_missing_marker_directory_marker_and_other_subdirs() {
        let root = temp_root("missing");
        let program = root.join(PROGRAM_DIR);
        let other = root.join("Other");
        fs::create_dir_all(&program).unwrap();
        fs::create_dir_all(&other).unwrap();

        assert_eq!(root_from_exe(&program.join("argus.exe")), None);

        fs::create_dir_all(root.join(MARKER_FILE)).unwrap();
        assert_eq!(root_from_exe(&program.join("argus.exe")), None);
        assert_eq!(root_from_exe(&root.join("argus.exe")), None);

        let _ = fs::remove_dir_all(root.join(MARKER_FILE));
        fs::write(root.join(MARKER_FILE), b"").unwrap();
        assert_eq!(root_from_exe(&other.join("argus.exe")), None);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn maps_default_and_custom_identifiers_under_data() {
        let root = PathBuf::from(r"D:\Portable\Argus");
        let default_id = "dev.argus.taskmanager";

        assert_eq!(
            data_dir_from_root(&root, default_id, default_id),
            root.join(DATA_DIR)
        );
        assert_eq!(
            data_dir_from_root(&root, "DEV.ARGUS.TASKMANAGER", default_id),
            root.join(DATA_DIR)
        );
        assert_eq!(
            data_dir_from_root(&root, "dev.argus.taskmanager.custom", default_id),
            root.join(DATA_DIR)
                .join("profiles")
                .join("dev.argus.taskmanager.custom")
        );
    }
}
