//! 网页侧规则快照：只加载 `rules.toml`，不读写入库库的规则快照表。
//!
//! 未配置规则文件时保持空状态；配置后加载失败必须拒绝启动或重载，
//! 失败时保留上一份快照，绝不 fallback 到 allow。

use std::{
    cmp::Ordering,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
    time::UNIX_EPOCH,
};

use anyhow::{Result, bail};
use kanalib_rules::{LoadedRules, compare_versions, load_file, load_str};
use tracing::warn;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReloadOutcome {
    /// 没有配置规则文件。
    Unconfigured,
    /// 文件未变化，或内容与当前快照完全一致。
    Unchanged,
    /// 已切换到新版本。
    Reloaded,
}

impl ReloadOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unconfigured => "unconfigured",
            Self::Unchanged => "unchanged",
            Self::Reloaded => "reloaded",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    modified_nanos: u128,
    len: u64,
}

/// 当前生效规则 + 文件变更检测。
#[derive(Debug)]
pub struct WebRulesState {
    path: Option<PathBuf>,
    current: RwLock<Option<Arc<LoadedRules>>>,
    observed: Mutex<Option<FileStamp>>,
    last_error: Mutex<Option<String>>,
    reload_lock: Mutex<()>,
}

impl WebRulesState {
    pub fn empty() -> Self {
        Self {
            path: None,
            current: RwLock::new(None),
            observed: Mutex::new(None),
            last_error: Mutex::new(None),
            reload_lock: Mutex::new(()),
        }
    }

    /// 启动时加载并校验；失败直接返回错误，由进程拒绝启动。
    pub fn load(path: PathBuf) -> Result<Self> {
        let loaded = load_file(&path)?;
        let observed = file_stamp(&path);
        Ok(Self {
            path: Some(path),
            current: RwLock::new(Some(Arc::new(loaded))),
            observed: Mutex::new(observed),
            last_error: Mutex::new(None),
            reload_lock: Mutex::new(()),
        })
    }

    /// 测试用：不绑定文件路径，只有内存快照。
    pub fn from_str_for_test(text: &str) -> Result<Self> {
        Ok(Self {
            path: None,
            current: RwLock::new(Some(Arc::new(load_str(text)?))),
            observed: Mutex::new(None),
            last_error: Mutex::new(None),
            reload_lock: Mutex::new(()),
        })
    }

    pub fn current(&self) -> Option<Arc<LoadedRules>> {
        read_lock(&self.current).clone()
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn last_error(&self) -> Option<String> {
        lock(&self.last_error).clone()
    }

    /// 仅在文件时间戳/长度变化时尝试重载。失败时旧快照继续生效。
    pub fn reload_if_changed(&self) -> Result<ReloadOutcome> {
        let Some(path) = self.path.as_deref() else {
            return Ok(ReloadOutcome::Unconfigured);
        };
        let _guard = lock(&self.reload_lock);
        let stamp = file_stamp(path);
        if let Some(stamp) = stamp {
            let mut observed = lock(&self.observed);
            if *observed == Some(stamp) {
                return Ok(ReloadOutcome::Unchanged);
            }
            // 先记住观察值：坏文件不会每轮重复刷日志，改好后再试。
            *observed = Some(stamp);
        }
        self.remember(self.apply(path))
    }

    /// 强制重读文件（SIGHUP / 管理接口）；版本与校验规则同样生效。
    pub fn reload(&self) -> Result<ReloadOutcome> {
        let Some(path) = self.path.as_deref() else {
            return Ok(ReloadOutcome::Unconfigured);
        };
        let _guard = lock(&self.reload_lock);
        if let Some(stamp) = file_stamp(path) {
            *lock(&self.observed) = Some(stamp);
        }
        self.remember(self.apply(path))
    }

    fn remember(&self, result: Result<ReloadOutcome>) -> Result<ReloadOutcome> {
        let mut last_error = lock(&self.last_error);
        match &result {
            Ok(_) => *last_error = None,
            Err(error) => *last_error = Some(error.to_string()),
        }
        drop(last_error);
        result
    }

    fn apply(&self, path: &Path) -> Result<ReloadOutcome> {
        let loaded = load_file(path)?;
        let Some(current) = self.current() else {
            let version = loaded.version.clone();
            *write_lock(&self.current) = Some(Arc::new(loaded));
            *lock(&self.observed) = file_stamp(path);
            warn!(version = %version, "web rules loaded");
            return Ok(ReloadOutcome::Reloaded);
        };
        if loaded.version == current.version {
            if loaded.config_hash == current.config_hash {
                *lock(&self.observed) = file_stamp(path);
                return Ok(ReloadOutcome::Unchanged);
            }
            if loaded.config.rules.config_hash_check {
                bail!(
                    "rules.version {} unchanged but config_hash changed; bump rules.version and retry",
                    loaded.version
                );
            }
            warn!(
                version = %loaded.version,
                "config_hash_check is disabled; accepting changed rules without a version bump"
            );
        } else if compare_versions(&loaded.version, &current.version) == Ordering::Less {
            bail!(
                "rules.version {} is older than active {}; rules_version must not decrease",
                loaded.version,
                current.version
            );
        }
        let version = loaded.version.clone();
        *write_lock(&self.current) = Some(Arc::new(loaded));
        *lock(&self.observed) = file_stamp(path);
        warn!(version = %version, "web active rules switched");
        Ok(ReloadOutcome::Reloaded)
    }
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified_nanos = metadata
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some(FileStamp {
        modified_nanos,
        len: metadata.len(),
    })
}

fn read_lock<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(|poison| poison.into_inner())
}

fn write_lock<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(|poison| poison.into_inner())
}

fn lock<T>(lock: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|poison| poison.into_inner())
}
