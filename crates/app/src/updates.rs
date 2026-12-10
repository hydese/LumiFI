//! New versions, as LumiPDF does it: look at the releases on GitHub (at launch, every few hours
//! and on "Cerca ora"), show "Aggiorna" when there is something newer, and install it.
//!
//! Installing, as LumiPDF does it: the release carries the installer and its SHA-256, which an
//! installed LumiFi downloads and checks.
//!  - Windows: `LumiFi-Setup-windows-x64.exe`, for a copy installed with it (its uninstall.exe
//!    sits next to the program); run silently as LumiFi closes, it replaces the program and,
//!    after "Riavvia per aggiornare", starts it again.
//!  - macOS: `LumiFi-macos-arm64.dmg`, for a LumiFi.app in a folder it can write to (not run from
//!    the disk image or a translocated copy). The new app is taken out of the image right after
//!    the download; as LumiFi closes, a small script waits for it to quit, puts the new app in
//!    place of the old one and, after "Riavvia per aggiornare", opens it.
//!  - Automatically: downloaded in the background, installed when LumiFi closes (or on
//!    "Riavvia per aggiornare").
//!  - Ask first: the "Aggiorna" window downloads, installs and restarts when you click.
//!
//! A copy that can't (an exe on its own, an app run from the disk image, Linux builds) opens the
//! release page instead.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{App, AppContext, Context, Entity, Global, Task};
use serde::Deserialize;
use sha2::{Digest, Sha256};

const RELEASES_API: &str = "https://api.github.com/repos/hydese/LumiFI/releases?per_page=20";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// How often a running LumiFi looks again.
const RECHECK: Duration = Duration::from_secs(6 * 60 * 60);

/// The installer this build updates with, by platform.
const ASSET: Option<&str> = if cfg!(target_os = "windows") {
    Some("LumiFi-Setup-windows-x64.exe")
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some("LumiFi-macos-arm64.dmg")
} else {
    None
};

#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    pub url: String,
    pub sha_url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: Vec<String>,
    pub url: String,
    pub prerelease: bool,
    /// The file to install from, when the release has one for this platform.
    pub asset: Option<Asset>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate { checked_at: String },
    Available(Release),
    Failed,
}

/// Installing in place.
#[derive(Debug, Clone, PartialEq)]
pub enum Install {
    None,
    /// 0…1, `None` while the size isn't known.
    Downloading(Option<f32>),
    /// Downloaded and checked: the installer waits here.
    Ready(PathBuf),
    Installing,
    Failed(String),
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

/// "v0.3.0" or "0.3.0-beta.2" → comparable numbers (pre-releases sort before the release).
fn version_key(text: &str) -> Option<(u64, u64, u64, u64)> {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match text.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (text, None),
    };
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let major = parts.next()??;
    let minor = parts.next().flatten().unwrap_or(0);
    let patch = parts.next().flatten().unwrap_or(0);
    // A release is newer than any of its pre-releases.
    let pre_rank = match pre {
        None => u64::MAX,
        Some(pre) => pre
            .rsplit('.')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0),
    };
    Some((major, minor, patch, pre_rank))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (version_key(candidate), version_key(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// This build is a beta.
pub fn is_beta() -> bool {
    CURRENT.contains('-')
}

/// How a version is written to people: "0.8.0-beta" → "Beta 0.8", "0.8.1-beta" → "Beta 0.8.1",
/// "1.0.0" → "1.0".
pub fn label(version: &str) -> String {
    let version = version.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let mut parts: Vec<&str> = core.split('.').collect();
    if parts.len() == 3 && parts[2] == "0" {
        parts.pop();
    }
    let core = parts.join(".");
    match pre {
        Some(pre) if pre.starts_with("beta") => format!("Beta {core}"),
        Some(pre) => format!("{core}-{pre}"),
        None => core,
    }
}

/// "LumiFi Beta 0.8".
pub fn current_label() -> String {
    format!("LumiFi {}", label(CURRENT))
}

/// The bullet points of a release description ("- ..." or "* ..."), or its first lines.
fn notes(body: &str) -> Vec<String> {
    let bullets: Vec<String> = body
        .lines()
        .map(str::trim)
        .filter_map(|l| l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")))
        .map(|l| l.replace("**", ""))
        .take(6)
        .collect();
    if !bullets.is_empty() {
        return bullets;
    }
    body.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .take(3)
        .map(str::to_owned)
        .collect()
}

fn asset_of(release: &GithubRelease) -> Option<Asset> {
    let name = ASSET?;
    let find = |wanted: &str| {
        release
            .assets
            .iter()
            .find(|a| a.name == wanted)
            .map(|a| a.browser_download_url.clone())
    };
    Some(Asset {
        url: find(name)?,
        sha_url: find(&format!("{name}.sha256"))?,
    })
}

/// The newest release newer than this one. Betas count when asked for, or when this is a beta.
fn newest(releases: Vec<GithubRelease>, include_beta: bool) -> Option<Release> {
    let include_beta = include_beta || is_beta();
    releases
        .into_iter()
        .filter(|r| !r.draft && (include_beta || !r.prerelease))
        .filter(|r| is_newer(&r.tag_name, CURRENT))
        .max_by_key(|r| version_key(&r.tag_name))
        .map(|r| Release {
            asset: asset_of(&r),
            version: r.tag_name.trim_start_matches(['v', 'V']).to_owned(),
            notes: notes(r.body.as_deref().unwrap_or_default()),
            url: r.html_url,
            prerelease: r.prerelease,
        })
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .build()
        .new_agent()
}

const USER_AGENT: &str = concat!("LumiFi/", env!("CARGO_PKG_VERSION"));

fn fetch(include_beta: bool) -> anyhow::Result<Option<Release>> {
    let mut response = agent(Duration::from_secs(10))
        .get(RELEASES_API)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .call()?;
    let releases: Vec<GithubRelease> = response.body_mut().read_json()?;
    Ok(newest(releases, include_beta))
}

/// This copy can update itself, as in LumiPDF: there is an installer for this platform and this
/// copy was installed with it (Windows: its uninstaller sits next to the program; macOS: an app
/// in a folder LumiFi can write to).
pub fn installable() -> bool {
    if ASSET.is_none() {
        return false;
    }
    if cfg!(target_os = "macos") {
        return mac::bundle().is_some();
    }
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("uninstall.exe").exists()))
        .unwrap_or(false)
}

fn updates_dir() -> PathBuf {
    crate::settings::Paths::data_dir().join("updates")
}

fn old_copy(exe: &Path) -> PathBuf {
    let name = exe
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "LumiFi.exe".into());
    exe.with_file_name(format!("{name}.old"))
}

/// At launch: what an older version left behind (a replaced program, a downloaded installer)
/// goes away.
pub fn clean_up() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_copy(&exe));
    }
    let _ = std::fs::remove_dir_all(updates_dir());
}

/// The hash in a `.sha256` file ("<hex>  <name>" or just "<hex>").
fn parse_sha(text: &str) -> Option<String> {
    let hex = text.split_whitespace().next()?.to_ascii_lowercase();
    (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit())).then_some(hex)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads and checks the installer. Returns where it waits.
fn download(asset: &Asset, progress: impl Fn(Option<f32>)) -> anyhow::Result<PathBuf> {
    let agent = agent(Duration::from_secs(300));
    let sha_text = agent
        .get(&asset.sha_url)
        .header("User-Agent", USER_AGENT)
        .call()?
        .body_mut()
        .read_to_string()?;
    let expected = parse_sha(&sha_text).ok_or_else(|| anyhow::anyhow!("hash non valido"))?;

    let mut response = agent
        .get(&asset.url)
        .header("User-Agent", USER_AGENT)
        .call()?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    let mut reader = response.body_mut().with_config().limit(400 << 20).reader();
    let mut bytes = Vec::with_capacity(total.unwrap_or(0) as usize);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 << 10];
    let mut last = 0.0f32;
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
        bytes.extend_from_slice(&buffer[..n]);
        let fraction = total.map(|t| (bytes.len() as f32 / t.max(1) as f32).min(1.0));
        if fraction.is_none_or(|f| f - last >= 0.01) {
            last = fraction.unwrap_or(0.0);
            progress(fraction);
        }
    }
    if hex(&hasher.finalize()) != expected {
        anyhow::bail!("il file scaricato non corrisponde (scaricalo di nuovo)");
    }
    let dir = updates_dir();
    std::fs::create_dir_all(&dir)?;
    if cfg!(target_os = "macos") {
        let image = dir.join("LumiFi.dmg");
        std::fs::write(&image, bytes)?;
        // Ready to put in place: the new app, out of the disk image.
        return mac::unpack(&image, &dir);
    }
    let target = dir.join("LumiFi-Setup.exe");
    std::fs::write(&target, bytes)?;
    Ok(target)
}

/// macOS: where LumiFi.app is, taking the new one out of the disk image, and swapping them.
mod mac {
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    /// Whether `exe` is inside an app that can replace itself: not run from the disk image
    /// (/Volumes, read-only) nor from a translocated copy (macOS runs an app that wasn't moved
    /// out of Downloads from a hidden read-only folder), as in LumiPDF.
    pub fn can_update(exe: &str) -> bool {
        exe.contains(".app/Contents/MacOS")
            && !exe.starts_with("/Volumes/")
            && !exe.contains("/AppTranslocation/")
    }

    /// The running LumiFi.app, when it can be replaced (its folder can be written to).
    pub fn bundle() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        if !can_update(&exe.to_string_lossy()) {
            return None;
        }
        // …/LumiFi.app/Contents/MacOS/lumifi
        let app = exe.parent()?.parent()?.parent()?.to_path_buf();
        let folder = app.parent()?;
        let probe = folder.join(".lumifi-update-check");
        std::fs::write(&probe, b"").ok()?;
        let _ = std::fs::remove_file(&probe);
        Some(app)
    }

    /// Takes the app out of the disk image `image` into `dir`; returns where it is.
    pub fn unpack(image: &Path, dir: &Path) -> anyhow::Result<PathBuf> {
        let mount = dir.join("mount");
        let staged = dir.join("new").join("LumiFi.app");
        let _ = std::fs::remove_dir_all(dir.join("new"));
        std::fs::create_dir_all(&mount)?;
        std::fs::create_dir_all(dir.join("new"))?;
        let attach = Command::new("/usr/bin/hdiutil")
            .args([
                "attach",
                "-nobrowse",
                "-readonly",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(&mount)
            .arg(image)
            .stdin(Stdio::null())
            .output()?;
        if !attach.status.success() {
            anyhow::bail!(
                "hdiutil attach: {}",
                String::from_utf8_lossy(&attach.stderr).trim()
            );
        }
        let found = std::fs::read_dir(&mount)?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "app"));
        let copied = found
            .ok_or_else(|| anyhow::anyhow!("nessuna app nell'immagine"))
            .and_then(|app| {
                // ditto keeps the signature and everything else in the bundle as it is.
                let status = Command::new("/usr/bin/ditto")
                    .arg(&app)
                    .arg(&staged)
                    .status()?;
                anyhow::ensure!(status.success(), "ditto non riuscito");
                Ok(())
            });
        let _ = Command::new("/usr/bin/hdiutil")
            .args(["detach", "-force"])
            .arg(&mount)
            .stdin(Stdio::null())
            .output();
        let _ = std::fs::remove_file(image);
        copied?;
        anyhow::ensure!(
            staged.join("Contents/MacOS/lumifi").is_file(),
            "l'app nuova è incompleta"
        );
        Ok(staged)
    }

    /// Waits for LumiFi (`$1`) to quit, puts the new app (`$2`) where the old one is (`$3`),
    /// putting the old one back if that fails, and opens it when `$4` is 1.
    const SWAP: &str = r#"
while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
old="$3.old-update"
rm -rf "$old"
if mv "$3" "$old"; then
  if mv "$2" "$3"; then rm -rf "$old"; else mv "$old" "$3"; fi
fi
xattr -dr com.apple.quarantine "$3" 2>/dev/null
if [ "$4" = 1 ]; then open "$3"; fi
"#;

    /// Starts the swap for the new app at `staged`; it waits in the background for LumiFi to
    /// quit.
    pub fn swap(staged: &Path, restart: bool) -> anyhow::Result<()> {
        let app = bundle().ok_or_else(|| anyhow::anyhow!("LumiFi.app non si può sostituire"))?;
        Command::new("/bin/sh")
            .arg("-c")
            .arg(SWAP)
            .arg("lumifi-update")
            .arg(std::process::id().to_string())
            .arg(staged)
            .arg(app)
            .arg(if restart { "1" } else { "0" })
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
}

pub struct Updates {
    pub state: UpdateState,
    pub install: Install,
    /// The "what's new" window is open.
    pub dialog_open: bool,
    /// Install as soon as the download is ready (the "Aggiorna e riavvia" click).
    restart_when_ready: bool,
    _job: Option<Task<()>>,
    _download: Option<Task<()>>,
    _timer: Option<Task<()>>,
}

pub struct GlobalUpdates(pub Entity<Updates>);
impl Global for GlobalUpdates {}

pub fn updates(cx: &App) -> Entity<Updates> {
    cx.global::<GlobalUpdates>().0.clone()
}

fn wants_beta(cx: &App) -> bool {
    crate::settings::settings(cx).read(cx).value.beta
}

fn automatic(cx: &App) -> bool {
    crate::settings::settings(cx).read(cx).value.auto_update
}

impl Updates {
    pub fn install(check_now: bool, include_beta: bool, cx: &mut App) -> Entity<Updates> {
        clean_up();
        let entity = cx.new(|cx| {
            let mut this = Updates {
                state: UpdateState::Idle,
                install: Install::None,
                dialog_open: false,
                restart_when_ready: false,
                _job: None,
                _download: None,
                _timer: None,
            };
            if check_now {
                this.check(include_beta, cx);
                // Every few hours while LumiFi stays open.
                this._timer = Some(cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(RECHECK).await;
                        let Ok(()) = this.update(cx, |this, cx| {
                            let on = crate::settings::settings(cx).read(cx).value.check_updates;
                            if on && matches!(this.install, Install::None | Install::Failed(_)) {
                                let beta = wants_beta(cx);
                                this.check(beta, cx);
                            }
                        }) else {
                            break;
                        };
                    }
                }));
            }
            this
        });
        cx.set_global(GlobalUpdates(entity.clone()));
        entity
    }

    pub fn available(&self) -> Option<&Release> {
        match &self.state {
            UpdateState::Available(release) => Some(release),
            _ => None,
        }
    }

    /// The available update can be installed here (otherwise: the release page).
    pub fn can_install(&self) -> bool {
        self.available().is_some_and(|r| r.asset.is_some()) && installable()
    }

    pub fn check(&mut self, include_beta: bool, cx: &mut Context<Self>) {
        if matches!(self.state, UpdateState::Checking) {
            return;
        }
        self.state = UpdateState::Checking;
        cx.notify();
        let job = cx.background_spawn(async move { fetch(include_beta) });
        self._job = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.state = match result {
                    Ok(Some(release)) => {
                        // A different version than the one downloaded: start over.
                        if let Install::Ready(_) = &this.install
                            && this.available().map(|r| &r.version) != Some(&release.version)
                        {
                            this.install = Install::None;
                        }
                        UpdateState::Available(release)
                    }
                    Ok(None) => UpdateState::UpToDate {
                        checked_at: clock_now(),
                    },
                    Err(error) => {
                        log::info!("update check failed: {error}");
                        UpdateState::Failed
                    }
                };
                if this.can_install() && automatic(cx) && this.install == Install::None {
                    this.download(cx);
                }
                cx.notify();
            });
        }));
    }

    /// Downloads the available update in the background.
    pub fn download(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.install,
            Install::Downloading(_) | Install::Ready(_) | Install::Installing
        ) {
            return;
        }
        let Some(asset) = self.available().and_then(|r| r.asset.clone()) else {
            return;
        };
        self.install = Install::Downloading(Some(0.0));
        cx.notify();
        let (sender, receiver) = smol_channel();
        let job = cx.background_spawn(async move {
            download(&asset, |f| {
                let _ = sender.send(f);
            })
        });
        self._download = Some(cx.spawn(async move |this, cx| {
            let mut job = std::pin::pin!(job);
            let result = loop {
                // Progress every 100 ms while the download runs.
                let tick = cx.background_executor().timer(Duration::from_millis(100));
                match futures_lite_select(&mut job, tick).await {
                    Some(result) => break result,
                    None => {
                        let latest = receiver.try_iter().last();
                        if let Some(fraction) = latest {
                            let _ = this.update(cx, |this, cx| {
                                this.install = Install::Downloading(fraction);
                                cx.notify();
                            });
                        }
                    }
                }
            };
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(path) => {
                        this.install = Install::Ready(path);
                        if this.restart_when_ready {
                            this.restart_when_ready = false;
                            cx.defer(restart_now);
                        }
                    }
                    Err(error) => {
                        log::warn!("update download failed: {error}");
                        this.restart_when_ready = false;
                        this.install = Install::Failed(error.to_string());
                    }
                }
                cx.notify();
            });
        }));
    }

    /// "Aggiorna e riavvia": downloads if needed, then installs and restarts.
    pub fn install_and_restart(&mut self, cx: &mut Context<Self>) {
        match self.install {
            Install::Ready(_) => cx.defer(restart_now),
            Install::Downloading(_) => self.restart_when_ready = true,
            Install::Installing => {}
            Install::None | Install::Failed(_) => {
                self.install = Install::None;
                self.restart_when_ready = true;
                self.download(cx);
            }
        }
        cx.notify();
    }

    pub fn set_dialog(&mut self, open: bool, cx: &mut Context<Self>) {
        self.dialog_open = open;
        cx.notify();
    }

    /// Starts the downloaded installer, silent; it waits for LumiFi to close, replaces it and,
    /// with `restart`, opens it again. Returns false when there was nothing to install or it
    /// couldn't start (LumiFi then carries on as it is).
    fn apply(&mut self, restart: bool) -> bool {
        let Install::Ready(setup) = self.install.clone() else {
            return false;
        };
        let result = if cfg!(target_os = "macos") {
            mac::swap(&setup, restart)
        } else {
            let mut command = std::process::Command::new(&setup);
            command.arg("/S");
            if restart {
                command.arg("/RUN");
            }
            command.spawn().map(|_| ()).map_err(anyhow::Error::from)
        };
        match result {
            Ok(()) => {
                self.install = Install::Installing;
                true
            }
            Err(error) => {
                log::warn!("update install failed: {error}");
                self.install = Install::Failed(error.to_string());
                false
            }
        }
    }
}

/// LumiFi is closing: in automatic mode a downloaded update goes in now, to be there next time.
pub fn before_quit(cx: &mut App) {
    if !automatic(cx) {
        return;
    }
    updates(cx).update(cx, |u, _| {
        u.apply(false);
    });
}

/// Installs the downloaded update and starts the new LumiFi.
pub fn restart_now(cx: &mut App) {
    crate::playback::playback(cx).update(cx, |p, _| p.save_session());
    let started = updates(cx).update(cx, |u, cx| {
        let ok = u.apply(true);
        cx.notify();
        ok
    });
    if started {
        // The installer opens the new LumiFi once it is in place.
        cx.quit();
    }
}

/// A tiny channel for download progress (std's, read with `try_iter`).
fn smol_channel() -> (
    std::sync::mpsc::Sender<Option<f32>>,
    std::sync::mpsc::Receiver<Option<f32>>,
) {
    std::sync::mpsc::channel()
}

/// Waits for `job` or `tick`, whichever comes first: `Some` when the job is done.
async fn futures_lite_select<T>(
    job: &mut std::pin::Pin<&mut impl std::future::Future<Output = T>>,
    tick: impl std::future::Future,
) -> Option<T> {
    let mut tick = std::pin::pin!(tick);
    std::future::poll_fn(|cx| {
        if let std::task::Poll::Ready(value) = job.as_mut().poll(cx) {
            return std::task::Poll::Ready(Some(value));
        }
        if tick.as_mut().poll(cx).is_ready() {
            return std::task::Poll::Ready(None);
        }
        std::task::Poll::Pending
    })
    .await
}

/// When the last check happened, for "Hai l'ultima versione · controllato oggi".
fn clock_now() -> String {
    "oggi".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.4.0", "0.3.0"));
        assert!(is_newer("0.3.1", "0.3.0"));
        assert!(!is_newer("v0.3.0", "0.3.0"));
        assert!(!is_newer("0.2.9", "0.3.0"));
        assert!(is_newer("0.4.0-beta.1", "0.3.0"));
        assert!(
            !is_newer("0.3.0-beta.2", "0.3.0"),
            "a beta of the same version is older"
        );
        assert!(is_newer("0.4.0", "0.4.0-beta.3"));
        assert!(!is_newer("nonsense", "0.3.0"));
        assert!(is_newer("v0.9.0-beta", "0.8.0-beta"));
        assert!(is_newer("v0.8.1-beta", "0.8.0-beta"));
        assert!(!is_newer("v0.8.0-beta", "0.8.0-beta"));
        assert!(is_newer("v1.0.0", "0.12.0-beta"));
    }

    #[test]
    fn labels() {
        assert_eq!(label("0.8.0-beta"), "Beta 0.8");
        assert_eq!(label("v0.8.1-beta"), "Beta 0.8.1");
        assert_eq!(label("0.12.0-beta"), "Beta 0.12");
        assert_eq!(label("1.0.0"), "1.0");
        assert_eq!(label("0.7.1"), "0.7.1");
    }

    #[test]
    fn picks_the_newest_allowed_release() {
        let r = |tag: &str, pre: bool| GithubRelease {
            tag_name: tag.into(),
            html_url: format!("https://x/{tag}"),
            body: Some("## Novità\n- Prima cosa\n- **Seconda** cosa".into()),
            prerelease: pre,
            draft: false,
            assets: Vec::new(),
        };
        let list = || {
            vec![
                r("v0.1.0", false),
                r("v99.0.0-beta.1", true),
                r("v98.1.0", false),
            ]
        };
        assert_eq!(newest(list(), true).unwrap().version, "99.0.0-beta.1");
        assert_eq!(newest(vec![r("v0.0.1", false)], false), None);
        let stable = newest(list(), false).unwrap();
        assert_eq!(stable.notes, vec!["Prima cosa", "Seconda cosa"]);
        if is_beta() {
            // A beta build always sees the betas.
            assert_eq!(stable.version, "99.0.0-beta.1");
        } else {
            assert_eq!(stable.version, "98.1.0");
        }
    }

    #[test]
    fn mac_updates_only_from_a_writable_app() {
        assert!(mac::can_update(
            "/Applications/LumiFi.app/Contents/MacOS/lumifi"
        ));
        assert!(mac::can_update(
            "/Users/me/Applications/LumiFi.app/Contents/MacOS/lumifi"
        ));
        assert!(!mac::can_update(
            "/Volumes/LumiFi/LumiFi.app/Contents/MacOS/lumifi"
        ));
        assert!(!mac::can_update(
            "/private/var/folders/x/T/AppTranslocation/ABC/d/LumiFi.app/Contents/MacOS/lumifi"
        ));
        assert!(!mac::can_update("/usr/local/bin/lumifi"));
    }

    #[test]
    fn reads_hash_files() {
        let h = "a".repeat(64);
        assert_eq!(parse_sha(&format!("{h}  LumiFi.zip\n")), Some(h.clone()));
        assert_eq!(parse_sha(&h.to_uppercase()), Some(h));
        assert_eq!(parse_sha("nope"), None);
    }
}
