//! Mutating actions exposed to the Flutter client.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use kanalib_core::trash::move_to_recycle_bin;

use super::library::{Runtime, action_result, runtime};
use super::types::ActionResultDto;

fn finish(rt: &Runtime, affected: usize) -> Result<ActionResultDto> {
    rt.bump_revision();
    action_result(rt, affected)
}

pub fn add_library_roots(paths: Vec<String>) -> Result<ActionResultDto> {
    let rt = runtime()?;
    let roots = paths.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    if roots.is_empty() {
        return action_result(&rt, 0);
    }
    let added = rt.state.add_roots(roots)?;
    if added > 0 {
        rt.state.start_scan();
    }
    finish(&rt, added)
}

pub fn remove_library_root(root: String) -> Result<ActionResultDto> {
    let rt = runtime()?;
    let removed = rt.state.remove_root(Path::new(&root))?;
    finish(&rt, removed)
}

pub fn trigger_scan() -> Result<()> {
    let rt = runtime()?;
    rt.state.start_scan();
    rt.bump_revision();
    Ok(())
}

pub fn set_favorite(paths: Vec<String>, favorite: bool) -> Result<ActionResultDto> {
    let rt = runtime()?;
    let paths = paths.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let affected = rt.state.set_favorite(&paths, favorite)?;
    finish(&rt, affected)
}

pub fn set_star(paths: Vec<String>, star: u8) -> Result<ActionResultDto> {
    let rt = runtime()?;
    let paths = paths.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let affected = rt.state.set_star(&paths, star)?;
    finish(&rt, affected)
}

pub fn add_tag(paths: Vec<String>, tag: String) -> Result<ActionResultDto> {
    let rt = runtime()?;
    let paths = paths.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let affected = rt.state.add_tags(&paths, &tag)?;
    finish(&rt, affected)
}

pub fn remove_tag(paths: Vec<String>, tag: String) -> Result<ActionResultDto> {
    let rt = runtime()?;
    let paths = paths.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let affected = rt.state.remove_tags(&paths, &tag)?;
    finish(&rt, affected)
}

pub fn undo_last() -> Result<ActionResultDto> {
    let rt = runtime()?;
    let outcome = rt.state.undo_last()?;
    finish(&rt, outcome.affected)
}

pub fn remove_from_library(paths: Vec<String>) -> Result<ActionResultDto> {
    let rt = runtime()?;
    let paths = paths.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let affected = rt.state.remove_from_library(&paths)?;
    finish(&rt, affected)
}

pub fn move_to_trash(paths: Vec<String>) -> Result<ActionResultDto> {
    let rt = runtime()?;
    let paths = paths.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let report = move_to_recycle_bin(&paths)?;
    let removed = if report.moved.is_empty() {
        0
    } else {
        rt.state.remove_from_library(&report.moved)?
    };
    finish(&rt, removed)
}

pub fn open_externally(path: String) -> Result<()> {
    kanalib_core::open::open_with_default_app(Path::new(&path))
}

pub fn reveal_in_explorer(path: String) -> Result<()> {
    let path = PathBuf::from(path);
    if !path.exists() {
        bail!("路径不存在：{}", path.display());
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("reveal {}", path.display()))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let parent = path
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let program = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        Command::new(program)
            .arg(parent)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("reveal {}", path.display()))?;
        Ok(())
    }
}

pub fn get_setting(key: String) -> Result<Option<String>> {
    let rt = runtime()?;
    Ok(rt.state.setting(&key))
}

pub fn set_setting(key: String, value: String) -> Result<()> {
    let rt = runtime()?;
    rt.state.set_setting(&key, &value)?;
    Ok(())
}

/// 请求停止当前扫描；扫描线程会在下一个检查点退出。
pub fn stop_scan() -> Result<()> {
    let rt = runtime()?;
    rt.state.stop();
    rt.bump_revision();
    Ok(())
}

/// 重新排队所有失败的打标任务；返回受影响数量。
pub fn retry_failed() -> Result<ActionResultDto> {
    let rt = runtime()?;
    let affected = rt.state.retry_failed()?;
    finish(&rt, affected)
}
