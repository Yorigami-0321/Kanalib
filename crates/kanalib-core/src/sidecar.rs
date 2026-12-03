use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::model::TagHit;

#[derive(Debug, Deserialize)]
pub struct TagItem {
    pub path: String,
    pub ok: bool,
    pub error: Option<String>,
    pub error_detail: Option<String>,
    pub damage: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub rating: Option<String>,
    pub group: Option<String>,
    pub tags: Option<Vec<TagHit>>,
    /// 新版 sidecar 返回的每类 top-K（含阈值下分数）；旧 sidecar 缺省为 None。
    #[serde(default)]
    pub candidates: Option<Vec<TagHit>>,
}

#[derive(Debug, Deserialize)]
struct RepairEnvelope {
    #[serde(default)]
    ok: bool,
    width: Option<u32>,
    height: Option<u32>,
    damage: Option<String>,
    error: Option<String>,
    error_detail: Option<String>,
}

pub struct RepairOutcome {
    pub width: u32,
    pub height: u32,
    pub damage: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Envelope {
    id: Option<u64>,
    #[serde(default)]
    ok: bool,
    error: Option<String>,
    items: Option<Vec<TagItem>>,
    ready: Option<bool>,
    device: Option<String>,
    half: Option<bool>,
    classes: Option<usize>,
    /// 模型配置里的类别默认阈值；旧 sidecar 缺省为空。
    thresholds: Option<HashMap<String, f32>>,
}

pub struct ReadyInfo {
    pub device: String,
    pub half: bool,
    pub classes: usize,
    pub thresholds: HashMap<String, f32>,
}

pub struct Sidecar {
    child: Child,
    stdin: BufWriter<ChildStdin>,
    lines: Receiver<String>,
    reader: Option<JoinHandle<()>>,
    next_id: u64,
}

/// 单次请求的等待上限；超时后调用方会丢弃整个 sidecar（Drop 负责 kill），
/// 避免模型/CUDA 卡死时扫描线程永久阻塞。
const SIDECAR_READY_TIMEOUT: Duration = Duration::from_secs(600);

/// 打标服务的生命周期阶段；UI 用它区分「启动中 / 就绪 / 失败退避」。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaggerPhase {
    /// 还没开始托管（或已被停止）。
    #[default]
    Stopped,
    /// 进程已拉起，等 `/health` 通过。
    Starting,
    /// HTTP 可用。
    Ready,
    /// 启动失败，按退避等待下一次重试。
    Backoff,
    /// 应用退出，正在回收子进程。
    Stopping,
}

/// 打标服务托管器的可观测状态；`None` 字段表示当前阶段没有该信息。
#[derive(Clone, Debug, Default, Serialize)]
pub struct TaggerSupervisorStatus {
    pub phase: TaggerPhase,
    pub pid: Option<u32>,
    /// 由本进程拉起（false 表示复用了已在跑的外部服务）。
    pub managed: bool,
    pub restart_count: u32,
    pub last_error: Option<String>,
    /// 当前退避还剩多少秒；仅 `Backoff` 阶段有意义。
    pub backoff_secs: u64,
    /// 冷启动耗时：从拉起进程到 `/health` 通过。
    pub startup_millis: Option<u64>,
    /// 最近一次进入就绪的 Unix 秒。
    pub ready_since_unix: Option<i64>,
}

static TAGGER_STATUS: Mutex<TaggerSupervisorStatus> = Mutex::new(TaggerSupervisorStatus {
    phase: TaggerPhase::Stopped,
    pid: None,
    managed: false,
    restart_count: 0,
    last_error: None,
    backoff_secs: 0,
    startup_millis: None,
    ready_since_unix: None,
});

/// 当前打标服务托管状态；未启用托管时是 `Stopped`。
pub fn tagger_supervisor_status() -> TaggerSupervisorStatus {
    TAGGER_STATUS
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

fn update_tagger_status(update: impl FnOnce(&mut TaggerSupervisorStatus)) {
    if let Ok(mut guard) = TAGGER_STATUS.lock() {
        update(&mut guard);
    }
}

fn unix_now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
const SIDECAR_TAG_TIMEOUT: Duration = Duration::from_secs(600);

fn read_reply(lines: &Receiver<String>, timeout: Duration, what: &str) -> Result<String> {
    let line = lines.recv_timeout(timeout).map_err(|error| match error {
        RecvTimeoutError::Timeout => {
            anyhow::anyhow!("sidecar {what} timeout after {}s", timeout.as_secs())
        }
        RecvTimeoutError::Disconnected => anyhow::anyhow!("sidecar exited while {what}"),
    })?;
    if line.trim().is_empty() {
        bail!("sidecar closed stdout while {what}");
    }
    Ok(line)
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|dir| dir.to_path_buf()))
}

pub fn project_root() -> PathBuf {
    if let Some(value) = std::env::var_os("KANALIB_ROOT") {
        return PathBuf::from(value);
    }
    if let Some(dir) = exe_dir()
        && dir
            .join("sidecar")
            .join("tagger")
            .join("server.py")
            .exists()
    {
        return dir;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn resolve_model_dir(root: &std::path::Path) -> PathBuf {
    let packaged = root.join("dist").join("models").join("pixai-tagger-v1.0");
    if packaged.join("model.safetensors").exists() {
        return packaged;
    }
    root.join("models").join("pixai-tagger-v1.0")
}

pub fn model_dir() -> PathBuf {
    std::env::var_os("KANALIB_MODEL_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| resolve_model_dir(&project_root()))
}

fn bundled_python(root: &std::path::Path) -> Option<PathBuf> {
    let relative = if cfg!(windows) {
        PathBuf::from("python.exe")
    } else {
        PathBuf::from("bin").join("python3")
    };
    let mut bases = vec![root.to_path_buf()];
    if let Some(dir) = exe_dir() {
        bases.push(dir);
    }
    bases
        .into_iter()
        .map(|base| base.join("runtime").join("python").join(&relative))
        .find(|candidate| candidate.exists())
}

fn python_executable(root: &std::path::Path) -> PathBuf {
    if let Some(value) = std::env::var_os("KANALIB_PYTHON") {
        return PathBuf::from(value);
    }
    if let Some(python) = bundled_python(root) {
        return python;
    }
    #[cfg(debug_assertions)]
    {
        let comfy = PathBuf::from("D:/APP/ComfyUI-aki-v3/python/python.exe");
        if comfy.exists() {
            return comfy;
        }
    }
    PathBuf::from("python")
}

pub fn sidecar_log_path(root: &Path) -> PathBuf {
    root.join(".kanalib").join("sidecar.log")
}

// GUI 父进程没有控制台时，console 子进程会被分配新窗口；stdout 已走管道，
// 新控制台只剩空白，必须显式禁止，并把 stderr 落盘以便取证。
fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

fn open_sidecar_log(root: &Path) -> Stdio {
    let path = sidecar_log_path(root);
    let Some(dir) = path.parent() else {
        return Stdio::null();
    };
    if let Err(error) = std::fs::create_dir_all(dir) {
        log::warn!("create sidecar log dir {}: {error}", dir.display());
        return Stdio::null();
    }
    match OpenOptions::new().create(true).append(true).open(&path) {
        Ok(mut file) => {
            let started = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_secs())
                .unwrap_or(0);
            let _ = writeln!(file, "\n=== sidecar spawn (unix {started}) ===");
            Stdio::from(file)
        }
        Err(error) => {
            log::warn!("open sidecar log {}: {error}", path.display());
            Stdio::null()
        }
    }
}

/// Windows 路径大小写不敏感；修复输出若指向原图，会把唯一位流替换成有损重编码。
fn same_path(left: &Path, right: &Path) -> bool {
    let canonical =
        |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let left = canonical(left);
    let right = canonical(right);
    if cfg!(windows) {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    } else {
        left == right
    }
}

fn append_sidecar_log(root: &Path, label: &str, bytes: &[u8]) {
    let path = sidecar_log_path(root);
    let Some(dir) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{label}");
        let _ = file.write_all(bytes);
        let _ = writeln!(file);
    }
}

/// 本机打标网关的健康状态；模型可以常驻，也可以按需加载/空闲卸载。
#[derive(Clone, Debug, Default)]
pub struct TaggerServiceHealth {
    pub device: String,
    pub classes: usize,
    pub loaded: bool,
    /// 新版 HTTP 服务带 `loaded` 字段，支持模型空闲卸载；旧服务没有。
    pub idle_unload: bool,
}

fn tagger_service_log_path(root: &Path) -> PathBuf {
    root.join(".kanalib").join("tagger-service.log")
}

fn open_tagger_service_log(root: &Path) -> Stdio {
    let path = tagger_service_log_path(root);
    let Some(dir) = path.parent() else {
        return Stdio::null();
    };
    if let Err(error) = std::fs::create_dir_all(dir) {
        log::warn!("create tagger service log dir {}: {error}", dir.display());
        return Stdio::null();
    }
    match OpenOptions::new().create(true).append(true).open(&path) {
        Ok(mut file) => {
            let started = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_secs())
                .unwrap_or(0);
            let _ = writeln!(file, "\n=== tagger service spawn (unix {started}) ===");
            Stdio::from(file)
        }
        Err(error) => {
            log::warn!("open tagger service log {}: {error}", path.display());
            Stdio::null()
        }
    }
}

fn read_log_tail(path: &Path, max_lines: usize) -> String {
    let Ok(text) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

fn tagger_token_path(root: &Path) -> PathBuf {
    if let Some(dir) = std::env::var_os("PROGRAMDATA") {
        return PathBuf::from(dir).join("Kanalib").join("tagger-token");
    }
    root.join(".kanalib").join("tagger-token")
}

fn ensure_tagger_token(path: &Path) -> Result<String> {
    if let Ok(text) = std::fs::read_to_string(path) {
        let token = text.trim().to_string();
        if !token.is_empty() {
            return Ok(token);
        }
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("创建 tagger token 目录 {}", dir.display()))?;
    }
    // 该 token 只在本机与 box 之间共享，必须是密码学随机数，不能用时间/PID 之类的可预测输入。
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| anyhow::anyhow!("读取系统随机数失败：{error}"))?;
    let token = blake3::Hash::from_bytes(bytes).to_hex().to_string();
    std::fs::write(path, &token)
        .with_context(|| format!("写入 tagger token {}", path.display()))?;
    Ok(token)
}

/// 读取本机 tagger 共享 token（与 box `/etc/kanalib/tagger-token` 相同）。
pub fn local_tagger_token() -> Option<String> {
    let root = project_root();
    let text = std::fs::read_to_string(tagger_token_path(&root)).ok()?;
    let token = text.trim().to_string();
    (!token.is_empty()).then_some(token)
}

fn tagger_service_address() -> String {
    std::env::var("KANALIB_TAGGER_ADDR").unwrap_or_else(|_| "10.126.126.1:8793".to_string())
}

fn tagger_service_url(path: &str) -> String {
    format!("http://{}{path}", tagger_service_address())
}

fn tagger_service_health_with_timeout(timeout: Duration) -> Result<TaggerServiceHealth> {
    let token = local_tagger_token().context("未找到 tagger token")?;
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(timeout)
        .build()
        .context("创建 tagger 健康检查客户端失败")?;
    let response = client
        .get(tagger_service_url("/health"))
        .header("x-tagger-token", token)
        .send()
        .context("连接 tagger 失败")?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        bail!("tagger token 不匹配");
    }
    if !response.status().is_success() {
        bail!("tagger 返回 HTTP {}", response.status());
    }
    let value: serde_json::Value = response.json().context("解析 tagger 健康响应失败")?;
    let device = value
        .get("device")
        .and_then(|item| item.as_str())
        .unwrap_or("unknown")
        .to_string();
    let classes = value
        .get("classes")
        .and_then(|item| item.as_u64())
        .unwrap_or(0) as usize;
    let loaded_field = value.get("loaded").and_then(|item| item.as_bool());
    let idle_unload = loaded_field.is_some();
    // 旧版网关没有 loaded 字段；启动时模型一定已经加载。
    let loaded = loaded_field.unwrap_or(true);
    Ok(TaggerServiceHealth {
        device,
        classes,
        loaded,
        idle_unload,
    })
}

/// 查询本机打标网关的 `/health`。
pub fn tagger_service_health() -> Result<TaggerServiceHealth> {
    tagger_service_health_with_timeout(Duration::from_secs(8))
}

struct ManagedTaggerProcess {
    child: Child,
    _job: Option<ProcessJob>,
}

/// 本机打标网关的常驻托管器。
///
/// HTTP 服务随应用启动并常驻；模型由 Python 侧按首个 `/tag` 加载、空闲卸载。
/// 进程退出/崩溃时由后台线程按退避重启；应用退出时子进程随之结束。
pub struct TaggerSupervisor {
    inner: Arc<TaggerSupervisorInner>,
    thread: Option<JoinHandle<()>>,
}

struct TaggerSupervisorInner {
    stop: AtomicBool,
    child: Mutex<Option<ManagedTaggerProcess>>,
}

impl TaggerSupervisor {
    pub fn start() -> Self {
        let inner = Arc::new(TaggerSupervisorInner {
            stop: AtomicBool::new(false),
            child: Mutex::new(None),
        });
        let worker = Arc::clone(&inner);
        let thread = std::thread::Builder::new()
            .name("kanalib-tagger-supervisor".into())
            .spawn(move || supervise_tagger(worker))
            .map_err(|error| log::warn!("spawn tagger supervisor: {error}"))
            .ok();
        Self { inner, thread }
    }

    pub fn stop(&self) {
        self.inner.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for TaggerSupervisor {
    fn drop(&mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn supervise_tagger(inner: Arc<TaggerSupervisorInner>) {
    let mut adopted_external = false;
    let mut next_attempt = Instant::now();
    let mut last_error: Option<String> = None;
    let mut restarts: u32 = 0;

    loop {
        if inner.stop.load(Ordering::SeqCst) {
            update_tagger_status(|status| {
                status.phase = TaggerPhase::Stopping;
                status.pid = None;
                status.backoff_secs = 0;
            });
            break;
        }

        let mut exited = false;
        if let Ok(mut guard) = inner.child.lock() {
            if let Some(process) = guard.as_mut() {
                match process.child.try_wait() {
                    Ok(Some(status)) => {
                        log::warn!("tagger service exited: {status}");
                        exited = true;
                    }
                    Ok(None) => {}
                    Err(error) => log::warn!("poll tagger service: {error}"),
                }
            }
            if exited {
                let _ = guard.take();
            }
        }
        if exited {
            next_attempt = Instant::now() + Duration::from_secs(2);
            restarts = restarts.saturating_add(1);
            update_tagger_status(|status| {
                status.phase = TaggerPhase::Backoff;
                status.pid = None;
                status.restart_count = restarts;
                status.backoff_secs = 2;
            });
        }

        let has_child = inner
            .child
            .lock()
            .map(|guard| guard.is_some())
            .unwrap_or(false);
        if !has_child && Instant::now() >= next_attempt {
            match tagger_service_health_with_timeout(Duration::from_secs(1)) {
                Ok(health) if health.idle_unload => {
                    if !adopted_external {
                        log::info!(
                            "tagger service already running (loaded={}, device={})",
                            health.loaded,
                            health.device
                        );
                    }
                    adopted_external = true;
                    last_error = None;
                    next_attempt = Instant::now() + Duration::from_secs(15);
                    update_tagger_status(|status| {
                        status.phase = TaggerPhase::Ready;
                        status.pid = None;
                        status.managed = false;
                        status.last_error = None;
                        status.backoff_secs = 0;
                        status.ready_since_unix = Some(unix_now_secs());
                    });
                }
                Ok(_) => {
                    // 旧版网关启动即常驻模型；退出它，让新托管器拉起的服务接管。
                    log::info!("retiring old tagger service without idle unload");
                    match request_tagger_shutdown() {
                        Ok(()) => {}
                        Err(error) => {
                            // 旧版 http_server.py 没有 /shutdown；按旧脚本留下的
                            // PID 文件结束它，避免旧进程一直占着 8793。
                            log::warn!("retire old tagger service via HTTP: {error:#}");
                            match stop_legacy_tagger_process() {
                                Ok(true) => log::info!("stopped legacy tagger process"),
                                Ok(false) => log::warn!(
                                    "legacy tagger still owns {}; end it once manually",
                                    tagger_service_address()
                                ),
                                Err(error) => {
                                    log::warn!("stop legacy tagger process: {error:#}")
                                }
                            }
                        }
                    }
                    next_attempt = Instant::now() + Duration::from_secs(2);
                }
                Err(_) => {
                    update_tagger_status(|status| {
                        status.phase = TaggerPhase::Starting;
                        status.pid = None;
                        status.backoff_secs = 0;
                    });
                    let spawned_at = Instant::now();
                    match spawn_tagger_service_process(&inner.stop) {
                        Ok(process) => {
                            let startup_millis =
                                u64::try_from(spawned_at.elapsed().as_millis()).unwrap_or(u64::MAX);
                            log::info!(
                                "tagger service started by Kanalib (pid {}, cold start {} ms)",
                                process.child.id(),
                                startup_millis
                            );
                            let pid = process.child.id();
                            if let Ok(mut guard) = inner.child.lock() {
                                *guard = Some(process);
                            }
                            adopted_external = false;
                            last_error = None;
                            next_attempt = Instant::now() + Duration::from_secs(5);
                            update_tagger_status(|status| {
                                status.phase = TaggerPhase::Ready;
                                status.pid = Some(pid);
                                status.managed = true;
                                status.restart_count = restarts;
                                status.last_error = None;
                                status.backoff_secs = 0;
                                status.startup_millis = Some(startup_millis);
                                status.ready_since_unix = Some(unix_now_secs());
                            });
                        }
                        Err(error) => {
                            let message = format!("{error:#}");
                            if last_error.as_deref() != Some(message.as_str()) {
                                log::warn!("tagger service unavailable: {message}");
                                last_error = Some(message.clone());
                            }
                            next_attempt = Instant::now() + Duration::from_secs(5);
                            update_tagger_status(|status| {
                                status.phase = TaggerPhase::Backoff;
                                status.pid = None;
                                status.managed = false;
                                status.restart_count = restarts;
                                status.last_error = Some(message);
                                status.backoff_secs = 5;
                            });
                        }
                    }
                }
            }
        }

        std::thread::sleep(Duration::from_millis(500));
    }

    let process = inner.child.lock().ok().and_then(|mut guard| guard.take());
    if let Some(mut process) = process {
        let _ = process.child.kill();
        let _ = process.child.wait();
    } else if adopted_external {
        if let Err(error) = request_tagger_shutdown() {
            log::warn!("stop adopted tagger service: {error:#}");
        }
    }
    update_tagger_status(|status| {
        status.phase = TaggerPhase::Stopped;
        status.pid = None;
        status.backoff_secs = 0;
    });
}

fn spawn_tagger_service_process(stop: &AtomicBool) -> Result<ManagedTaggerProcess> {
    let address_text = tagger_service_address();
    let address: std::net::SocketAddr = address_text
        .parse()
        .with_context(|| format!("无效的打标服务地址 {address_text}"))?;
    // EasyTier 尚未分配地址时不反复拉起 Python；端口被别的进程占用时也直接报错。
    match std::net::TcpListener::bind(address) {
        Ok(listener) => drop(listener),
        Err(error) => bail!("打标地址 {address_text} 尚不可用：{error}"),
    }
    let root = project_root();
    let script = root.join("sidecar").join("tagger").join("http_server.py");
    if !script.exists() {
        bail!("打标服务脚本不存在：{}", script.display());
    }
    let model = model_dir();
    if !model.join("model.safetensors").exists() {
        bail!("打标模型不存在：{}", model.display());
    }
    let python = python_executable(&root);
    if python.is_absolute() && !python.exists() {
        bail!("Python 运行时不存在：{}", python.display());
    }
    let token_path = tagger_token_path(&root);
    ensure_tagger_token(&token_path)?;

    let log_path = tagger_service_log_path(&root);
    log::info!("tagger service: {} -> {}", python.display(), address_text);
    let mut command = Command::new(&python);
    command
        .arg(&script)
        .arg("--model")
        .arg(&model)
        .arg("--device")
        .arg("auto")
        .arg("--host")
        .arg(address.ip().to_string())
        .arg("--port")
        .arg(address.port().to_string())
        .arg("--token-file")
        .arg(&token_path)
        .current_dir(&root)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("PYTHONUNBUFFERED", "1")
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .env("HF_HUB_OFFLINE", "1")
        .env("TRANSFORMERS_OFFLINE", "1")
        .stdin(Stdio::null())
        .stdout(open_tagger_service_log(&root))
        .stderr(open_tagger_service_log(&root));
    hide_console(&mut command);
    let mut child = command
        .spawn()
        .with_context(|| format!("启动打标服务失败：{}", python.display()))?;
    let job = attach_kill_on_close_job(&child).unwrap_or_else(|error| {
        log::warn!("attach tagger service to job object: {error:#}");
        None
    });

    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        if stop.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("打标服务启动已取消");
        }
        if let Ok(health) = tagger_service_health_with_timeout(Duration::from_secs(1)) {
            log::info!(
                "tagger service ready at {address_text} (loaded={}, device={})",
                health.loaded,
                health.device
            );
            return Ok(ManagedTaggerProcess { child, _job: job });
        }
        if let Some(status) = child.try_wait().context("查询打标服务状态失败")? {
            let tail = read_log_tail(&log_path, 12);
            if tail.is_empty() {
                bail!(
                    "打标服务启动后退出（{status}），详情见 {}",
                    log_path.display()
                );
            }
            bail!("打标服务启动后退出（{status}）：\n{tail}");
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let tail = read_log_tail(&log_path, 12);
            if tail.is_empty() {
                bail!(
                    "打标服务 45 秒内未监听 {address_text}，详情见 {}",
                    log_path.display()
                );
            }
            bail!("打标服务 45 秒内未监听 {address_text}：\n{tail}");
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

fn request_tagger_shutdown() -> Result<()> {
    let address_text = tagger_service_address();
    let address: std::net::SocketAddr = address_text
        .parse()
        .with_context(|| format!("无效的打标服务地址 {address_text}"))?;
    if std::net::TcpStream::connect_timeout(&address, Duration::from_millis(300)).is_err() {
        return Ok(());
    }
    let token = local_tagger_token().context("未找到 tagger token")?;
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .context("创建 tagger 客户端失败")?;
    let response = client
        .post(tagger_service_url("/shutdown"))
        .header("x-tagger-token", token)
        .send()
        .context("连接 tagger 失败")?;
    if !response.status().is_success() {
        bail!("tagger 拒绝停止：HTTP {}", response.status());
    }
    Ok(())
}

/// 旧版 PowerShell 启动脚本把 PID 写在 `%TEMP%\kanalib-tagger.pid`。
/// 旧版服务不支持 `/shutdown`，这里在确认镜像名是 Python 后原生结束进程。
#[cfg(windows)]
fn stop_legacy_tagger_process() -> Result<bool> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
        QueryFullProcessImageNameW, TerminateProcess,
    };

    fn filetime_ticks(value: FILETIME) -> u64 {
        ((value.dwHighDateTime as u64) << 32) | value.dwLowDateTime as u64
    }

    /// Unix 纪元到 Windows FILETIME 纪元的秒数差。
    const EPOCH_DIFF_SECS: u64 = 11_644_473_600;

    let Some(temp) = std::env::var_os("TEMP") else {
        return Ok(false);
    };
    let pid_file = PathBuf::from(temp).join("kanalib-tagger.pid");
    let Ok(text) = std::fs::read_to_string(&pid_file) else {
        return Ok(false);
    };
    let Ok(pid_written) = std::fs::metadata(&pid_file).and_then(|meta| meta.modified()) else {
        return Ok(false);
    };
    let Ok(pid_written) = pid_written.duration_since(std::time::UNIX_EPOCH) else {
        return Ok(false);
    };
    let pid_written = (pid_written.as_secs() + EPOCH_DIFF_SECS) * 10_000_000
        + pid_written.subsec_nanos() as u64 / 100;
    let Ok(pid) = text.trim().parse::<u32>() else {
        return Ok(false);
    };
    if pid == 0 || pid == std::process::id() {
        return Ok(false);
    }
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE,
            0,
            pid,
        )
    };
    if handle.is_null() {
        return Ok(false);
    }
    let mut buffer = vec![0u16; 32768];
    let mut size = buffer.len() as u32;
    let queried = unsafe { QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut size) };
    if queried == 0 {
        unsafe { CloseHandle(handle) };
        return Ok(false);
    }
    // PID 会被复用：旧 PID 文件可能指向一个完全无关的进程。旧脚本先启动
    // 进程再写 PID，因此进程创建时间应不晚于 PID 文件时间；晚于则说明这个
    // PID 是后来复用的，直接放弃，避免误杀用户的 Python 进程。
    let mut created = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut exited = created;
    let mut kernel = created;
    let mut user = created;
    let times_ok =
        unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) };
    if times_ok == 0 {
        unsafe { CloseHandle(handle) };
        return Ok(false);
    }
    let created = filetime_ticks(created);
    if created > pid_written.saturating_add(60 * 10_000_000) {
        unsafe { CloseHandle(handle) };
        return Ok(false);
    }
    let image = String::from_utf16_lossy(&buffer[..size as usize]);
    let name = Path::new(&image)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !name.starts_with("python") {
        unsafe { CloseHandle(handle) };
        return Ok(false);
    }
    let terminated = unsafe { TerminateProcess(handle, 1) };
    unsafe { CloseHandle(handle) };
    if terminated == 0 {
        bail!("TerminateProcess({pid}) failed");
    }
    let _ = std::fs::remove_file(&pid_file);
    Ok(true)
}

#[cfg(not(windows))]
fn stop_legacy_tagger_process() -> Result<bool> {
    Ok(false)
}

#[cfg(windows)]
struct ProcessJob(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for ProcessJob {}

#[cfg(windows)]
impl Drop for ProcessJob {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
fn attach_kill_on_close_job(child: &Child) -> Result<Option<ProcessJob>> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        bail!("CreateJobObjectW failed");
    }
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let configured = unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const std::ffi::c_void,
            std::mem::size_of_val(&info) as u32,
        )
    };
    if configured == 0 {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(job);
        }
        bail!("SetInformationJobObject failed");
    }
    let process = child.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE;
    let assigned = unsafe { AssignProcessToJobObject(job, process) };
    if assigned == 0 {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(job);
        }
        bail!("AssignProcessToJobObject failed");
    }
    Ok(Some(ProcessJob(job)))
}

#[cfg(not(windows))]
type ProcessJob = ();

#[cfg(not(windows))]
fn attach_kill_on_close_job(_child: &Child) -> Result<Option<ProcessJob>> {
    Ok(None)
}

pub fn repair_file(input: &Path, output: &Path, max_size: Option<u32>) -> Result<RepairOutcome> {
    if same_path(input, output) {
        bail!("输出路径不能与原图相同");
    }
    let root = project_root();
    let script = root.join("sidecar").join("tagger").join("repair.py");
    if !script.exists() {
        bail!("repair script not found: {}", script.display());
    }
    let python = python_executable(&root);
    if python.is_absolute() && !python.exists() {
        bail!(
            "python not found: {} (place runtime/python next to the app or set KANALIB_PYTHON)",
            python.display()
        );
    }
    let mut command = Command::new(&python);
    command
        .arg(&script)
        .arg("--input")
        .arg(input)
        .arg("--output")
        .arg(output)
        .current_dir(&root)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("PYTHONUNBUFFERED", "1")
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(size) = max_size {
        command.arg("--max-size").arg(size.to_string());
    }
    hide_console(&mut command);
    let result = command
        .output()
        .with_context(|| format!("run repair for {}", input.display()))?;
    if !result.stderr.is_empty() {
        append_sidecar_log(&root, "=== repair stderr ===", &result.stderr);
    }
    let stdout = String::from_utf8_lossy(&result.stdout);
    if stdout.trim().is_empty() {
        bail!(
            "repair produced no output (exit {:?}); see {}",
            result.status.code(),
            sidecar_log_path(&root).display()
        );
    }
    let envelope: RepairEnvelope =
        serde_json::from_str(stdout.trim()).context("parse repair output")?;
    if !envelope.ok {
        if let Some(detail) = &envelope.error_detail {
            append_sidecar_log(
                &root,
                &format!("repair failed: {}", input.display()),
                detail.as_bytes(),
            );
        }
        bail!(
            "{}",
            envelope.error.unwrap_or_else(|| "图片修复失败".to_string())
        );
    }
    Ok(RepairOutcome {
        width: envelope.width.unwrap_or(0),
        height: envelope.height.unwrap_or(0),
        damage: envelope.damage,
    })
}

impl Sidecar {
    pub fn spawn() -> Result<(Self, ReadyInfo)> {
        let started = Instant::now();
        let root = project_root();
        let script = root.join("sidecar").join("tagger").join("server.py");
        let model = model_dir();
        if !script.exists() {
            bail!("sidecar script not found: {}", script.display());
        }
        if !model.join("model.safetensors").exists() {
            bail!("model not found: {}", model.display());
        }
        let python = python_executable(&root);
        if python.is_absolute() && !python.exists() {
            bail!(
                "python not found: {} (place runtime/python next to the app or set KANALIB_PYTHON)",
                python.display()
            );
        }

        log::info!("sidecar python: {}", python.display());
        log::info!("sidecar model: {}", model.display());
        log::info!("sidecar log: {}", sidecar_log_path(&root).display());
        let mut command = Command::new(&python);
        command
            .arg(&script)
            .arg("--model")
            .arg(&model)
            .arg("--device")
            .arg("auto")
            .current_dir(&root)
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env("PYTHONUNBUFFERED", "1")
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .env("HF_HUB_OFFLINE", "1")
            .env("TRANSFORMERS_OFFLINE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(open_sidecar_log(&root));
        hide_console(&mut command);
        let mut child = command
            .spawn()
            .with_context(|| format!("spawn sidecar with {}", python.display()))?;

        let stdin = child.stdin.take().context("sidecar stdin")?;
        let stdout = child.stdout.take().context("sidecar stdout")?;
        let (tx, lines) = mpsc::channel();
        let reader = std::thread::Builder::new()
            .name("kanalib-sidecar-reader".into())
            .spawn(move || {
                let mut stdout = BufReader::new(stdout);
                loop {
                    let mut line = String::new();
                    match stdout.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            if tx.send(line).is_err() {
                                break;
                            }
                        }
                    }
                }
            })
            .context("spawn sidecar reader")?;
        let sidecar = Self {
            child,
            stdin: BufWriter::new(stdin),
            lines,
            reader: Some(reader),
            next_id: 1,
        };

        let line = read_reply(&sidecar.lines, SIDECAR_READY_TIMEOUT, "ready")?;
        let envelope: Envelope =
            serde_json::from_str(line.trim()).context("parse sidecar ready line")?;
        if envelope.ready != Some(true) {
            bail!(
                "sidecar failed to load model: {}",
                envelope.error.unwrap_or_else(|| "unknown error".into())
            );
        }
        let ready = ReadyInfo {
            device: envelope.device.unwrap_or_else(|| "unknown".into()),
            half: envelope.half.unwrap_or(false),
            classes: envelope.classes.unwrap_or(0),
            thresholds: envelope.thresholds.unwrap_or_default(),
        };
        log::info!(
            "stdio sidecar ready (device={}, classes={}, cold start {} ms)",
            ready.device,
            ready.classes,
            started.elapsed().as_millis()
        );
        Ok((sidecar, ready))
    }

    pub fn tag(&mut self, paths: &[PathBuf]) -> Result<Vec<TagItem>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({
            "id": id,
            "cmd": "tag",
            "paths": paths.iter().map(|path| path.to_string_lossy().to_string()).collect::<Vec<_>>(),
        });
        writeln!(self.stdin, "{request}")?;
        self.stdin.flush()?;

        let line = read_reply(&self.lines, SIDECAR_TAG_TIMEOUT, "tag response")?;
        let envelope: Envelope =
            serde_json::from_str(line.trim()).context("parse sidecar tag response")?;
        if envelope.id != Some(id) {
            bail!("sidecar response id mismatch");
        }
        if !envelope.ok {
            bail!(
                "sidecar tag error: {}",
                envelope.error.unwrap_or_else(|| "unknown error".into())
            );
        }
        Ok(envelope.items.unwrap_or_default())
    }
}

impl Drop for Sidecar {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "{{\"cmd\":\"shutdown\"}}");
        let _ = self.stdin.flush();
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::resolve_model_dir;
    use std::fs;

    #[test]
    fn packaged_model_takes_precedence() {
        let root = std::env::temp_dir().join(format!(
            "kanalib-model-dir-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let packaged = root.join("dist").join("models").join("pixai-tagger-v1.0");
        fs::create_dir_all(&packaged).unwrap();
        fs::write(packaged.join("model.safetensors"), b"stub").unwrap();

        assert_eq!(resolve_model_dir(&root), packaged);

        fs::remove_dir_all(&packaged).unwrap();
        assert_eq!(
            resolve_model_dir(&root),
            root.join("models").join("pixai-tagger-v1.0")
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn parses_optional_candidates_and_ready_thresholds() {
        let envelope: super::Envelope = serde_json::from_str(
            r#"{"id":1,"ok":true,"items":[
                {"path":"a.png","ok":true,"tags":[],
                 "candidates":[{"tag":"low","category":"general","score":0.1}]},
                {"path":"b.png","ok":true,"tags":[]}
            ]}"#,
        )
        .unwrap();
        let items = envelope.items.unwrap();
        assert_eq!(items[0].candidates.as_ref().unwrap().len(), 1);
        assert!(items[1].candidates.is_none());

        let ready: super::Envelope = serde_json::from_str(
            r#"{"ready":true,"device":"cuda","half":true,"classes":30877,
                "thresholds":{"general":0.17,"character":0.27}}"#,
        )
        .unwrap();
        let thresholds = ready.thresholds.unwrap();
        assert_eq!(thresholds.get("general").copied(), Some(0.17));
    }

    #[test]
    #[ignore = "needs the bundled runtime/python"]
    fn repair_script_reencodes_a_truncated_jpeg() {
        let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        // SAFETY: this ignored test runs alone and only points project_root at the workspace.
        unsafe { std::env::set_var("KANALIB_ROOT", workspace) };
        let root = std::env::temp_dir().join(format!(
            "kanalib-repair-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let input = root.join("bad.jpg");
        let image = image::RgbImage::from_fn(64, 48, |x, y| {
            image::Rgb([(x % 255) as u8, (y % 255) as u8, 90])
        });
        image.save(&input).unwrap();
        let bytes = fs::read(&input).unwrap();
        fs::write(&input, &bytes[..bytes.len().saturating_sub(32)]).unwrap();

        let output = root.join("fixed.png");
        let outcome = super::repair_file(&input, &output, Some(512)).unwrap();
        assert_eq!((outcome.width, outcome.height), (64, 48));
        assert!(outcome.damage.is_some());
        assert!(output.exists());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    #[ignore = "spawns the real Python tagger on loopback"]
    fn supervisor_keeps_http_up_without_loading_model() {
        let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let previous = std::env::var_os("KANALIB_TAGGER_ADDR");
        let previous_root = std::env::var_os("KANALIB_ROOT");
        // SAFETY: this ignored test runs alone and only points the tagger at loopback.
        unsafe {
            std::env::set_var("KANALIB_TAGGER_ADDR", "127.0.0.1:18794");
            std::env::set_var("KANALIB_ROOT", workspace);
        }
        let supervisor = super::TaggerSupervisor::start();
        let deadline = super::Instant::now() + super::Duration::from_secs(30);
        let health = loop {
            match super::tagger_service_health() {
                Ok(health) => break health,
                Err(_) if super::Instant::now() < deadline => {
                    std::thread::sleep(super::Duration::from_millis(250));
                }
                Err(error) => panic!("supervisor did not start tagger: {error:#}"),
            }
        };
        assert!(health.idle_unload);
        assert!(!health.loaded);
        drop(supervisor);
        std::thread::sleep(super::Duration::from_millis(500));
        assert!(super::tagger_service_health().is_err());
        match previous {
            Some(value) => unsafe {
                std::env::set_var("KANALIB_TAGGER_ADDR", value);
            },
            None => unsafe {
                std::env::remove_var("KANALIB_TAGGER_ADDR");
            },
        }
        match previous_root {
            Some(value) => unsafe {
                std::env::set_var("KANALIB_ROOT", value);
            },
            None => unsafe {
                std::env::remove_var("KANALIB_ROOT");
            },
        }
    }
}
