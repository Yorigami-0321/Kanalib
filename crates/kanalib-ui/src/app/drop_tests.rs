use super::{DropPathKind, classify_drop_path, path_within};
use std::path::{Path, PathBuf};

fn roots() -> Vec<PathBuf> {
    vec![PathBuf::from(r"C:\Library")]
}

#[test]
fn path_within_respects_separator_and_case() {
    let root = Path::new(r"C:\Library");
    assert!(path_within(root, Path::new(r"c:\library\2026\a.png")));
    assert!(!path_within(root, Path::new(r"C:\Library2\a.png")));
    assert!(!path_within(root, Path::new(r"C:\Library")));
    assert!(!path_within(root, Path::new(r"D:\Library\a.png")));
}

#[test]
fn folders_are_sources_or_already_known() {
    assert_eq!(
        classify_drop_path(Path::new(r"C:\New Pics"), true, false, &roots()),
        DropPathKind::NewSource
    );
    assert_eq!(
        classify_drop_path(Path::new(r"c:\library\sub"), true, false, &roots()),
        DropPathKind::ExistingSource
    );
    assert_eq!(
        classify_drop_path(Path::new(r"C:\Library"), true, false, &roots()),
        DropPathKind::ExistingSource
    );
}

#[test]
fn images_locate_inside_and_ask_parent_outside() {
    assert_eq!(
        classify_drop_path(Path::new(r"C:\Library\a.png"), false, true, &roots()),
        DropPathKind::Locate
    );
    assert_eq!(
        classify_drop_path(Path::new(r"D:\Elsewhere\a.png"), false, true, &roots()),
        DropPathKind::AskParent
    );
    assert_eq!(
        classify_drop_path(Path::new(r"C:\Library\notes.txt"), false, false, &roots()),
        DropPathKind::Unsupported
    );
}
