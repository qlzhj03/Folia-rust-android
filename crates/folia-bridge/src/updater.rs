// Signed Android remote update checks, Ed25519 verification, streaming SHA-256 download, and cache cleanup.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use flate2::read::DeflateDecoder;
use parking_lot::Mutex;
use ring::digest::{Context, SHA256};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::Deserialize;

/// Default stable manifest endpoint hosted as an asset on this project's GitHub Releases.
/// The stable channel uses GitHub's `latest` release alias (non-draft, non-prerelease); the beta
/// channel uses the rolling `limo` prerelease. Override either with the `FOLIA_UPDATE_URL`
/// environment variable (runtime or compile time) or `FOLIA_OFFICIAL_UPDATE_URL` for the Official
/// source.
pub const MANIFEST_URL: &str = "https://github.com/qlzhj03/Folia-rust-android/releases/latest/download/latest.json";

const BETA_MANIFEST_URL: &str = "https://github.com/qlzhj03/Folia-rust-android/releases/download/limo/latest.json";

const MANIFEST_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
const MAX_MANIFEST_BYTES: usize = 256 * 1024;
const MAX_SIG_BYTES: usize = 1024;

// Ed25519 public key matching the offline release signing key (32 bytes raw).
pub const PUBLIC_KEY: [u8; 32] = [
    0xa3, 0x0a, 0xc4, 0xc3, 0xc2, 0x66, 0xb6, 0xbc, 0xd8, 0xf9, 0x8d, 0x3d, 0x05, 0x45, 0x79, 0x39, 0xec, 0xc7, 0xfe,
    0xa1, 0x67, 0xc6, 0x67, 0x2e, 0xe4, 0x84, 0x64, 0x62, 0xa9, 0xde, 0xff, 0x28,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum UpdateSource {
    Official,
    Github,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum UpdateChannel {
    Stable,
    Beta,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum UpdatePhase {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Ready,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct UpdateSnapshot {
    pub phase: UpdatePhase,
    pub version: String,
    pub published_at: String,
    pub notes: String,
    pub target_id: String,
    pub url: String,
    pub sha256: String,
    pub total_bytes: u64,
    pub downloaded_bytes: u64,
    pub speed_bps: u64,
    pub apk_path: String,
    pub error: String,
}

impl Default for UpdateSnapshot {
    fn default() -> Self {
        Self {
            phase: UpdatePhase::Idle,
            version: String::new(),
            published_at: String::new(),
            notes: String::new(),
            target_id: String::new(),
            url: String::new(),
            sha256: String::new(),
            total_bytes: 0,
            downloaded_bytes: 0,
            speed_bps: 0,
            apk_path: String::new(),
            error: String::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub notes: BTreeMap<String, String>,
    #[serde(default)]
    pub targets: BTreeMap<String, TargetArtifact>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct TargetArtifact {
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
}

fn env_url(name: &str) -> Option<String> {
    std::env::var(name).ok().and_then(|value| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}

fn build_time_url(value: Option<&'static str>) -> Option<String> {
    value.and_then(|raw| {
        let trimmed = raw.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}

fn resolve_manifest_url(
    channel: UpdateChannel,
    runtime_override: Option<String>,
    build_override: Option<String>,
) -> String {
    if let Some(url) = runtime_override {
        return url;
    }
    if let Some(url) = build_override {
        return url;
    }
    match channel {
        UpdateChannel::Stable => MANIFEST_URL.trim().to_owned(),
        UpdateChannel::Beta => BETA_MANIFEST_URL.to_owned(),
    }
}

pub fn manifest_url_for(source: UpdateSource, channel: UpdateChannel) -> String {
    let runtime_override = env_url("FOLIA_UPDATE_URL").or_else(|| match source {
        UpdateSource::Official => env_url("FOLIA_OFFICIAL_UPDATE_URL"),
        UpdateSource::Github => None,
    });
    let build_override = build_time_url(option_env!("FOLIA_UPDATE_URL")).or_else(|| match source {
        UpdateSource::Official => build_time_url(option_env!("FOLIA_OFFICIAL_UPDATE_URL")),
        UpdateSource::Github => None,
    });
    resolve_manifest_url(channel, runtime_override, build_override)
}

pub fn check_https_url(url: &str) -> Result<(), String> {
    if url.starts_with("https://") || ((cfg!(debug_assertions) || cfg!(test)) && url.starts_with("http://127.0.0.1")) {
        Ok(())
    } else {
        Err("update URL must use HTTPS".to_owned())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreIdent {
    Numeric(u64),
    AlphaNum(String),
}

impl Ord for PreIdent {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            (Self::Numeric(_), Self::AlphaNum(_)) => std::cmp::Ordering::Less,
            (Self::AlphaNum(_), Self::Numeric(_)) => std::cmp::Ordering::Greater,
            (Self::AlphaNum(a), Self::AlphaNum(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreIdent {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<PreIdent>,
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch)).then_with(|| {
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => std::cmp::Ordering::Equal,
                (true, false) => std::cmp::Ordering::Greater,
                (false, true) => std::cmp::Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            }
        })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

pub fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim().trim_start_matches('v');
    let without_build = match trimmed.split_once('+') {
        Some((head, build)) if !build.is_empty() => head,
        Some(_) => return None,
        None => trimmed,
    };
    let (core, pre_str) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let mut pre = Vec::new();
    if let Some(p) = pre_str {
        if p.is_empty() {
            return None;
        }
        for seg in p.split('.') {
            if seg.is_empty() || !seg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                return None;
            }
            if seg.bytes().all(|b| b.is_ascii_digit()) {
                pre.push(PreIdent::Numeric(seg.parse().ok()?));
            } else {
                pre.push(PreIdent::AlphaNum(seg.to_owned()));
            }
        }
    }
    Some(SemVer { major, minor, patch, pre })
}

/// Returns true when candidate is strictly newer than current under SemVer 2.0 ordering.
pub fn is_newer(current: &str, candidate: &str) -> bool {
    let (Some(cur), Some(cand)) = (parse_semver(current), parse_semver(candidate)) else {
        return false;
    };
    cand > cur
}

/// Verifies standard Base64 64-byte Ed25519 signature over the exact raw manifest bytes.
pub fn verify_manifest_signature(payload: &[u8], sig_b64: &str, public_key: &[u8]) -> Result<(), String> {
    let sig = base64::engine::general_purpose::STANDARD
        .decode(sig_b64.trim())
        .map_err(|_| "invalid update signature encoding".to_owned())?;
    if sig.len() != 64 {
        return Err("invalid update signature length".to_owned());
    }
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(payload, &sig)
        .map_err(|_| "update manifest signature verification failed".to_owned())
}

pub fn parse_manifest(payload: &[u8]) -> Result<Manifest, String> {
    serde_json::from_slice(payload).map_err(|err| format!("invalid update manifest: {err}"))
}

pub fn target_id_for_abi(abi: &str) -> &'static str {
    match abi.trim().to_ascii_lowercase().as_str() {
        "arm64-v8a" | "android-arm64" | "aarch64" => "android-arm64",
        "x86_64" | "android-x86_64" | "amd64" => "android-x86_64",
        _ => "android-universal",
    }
}

/// Picks the device primary ABI artifact first, falling back to android-universal.
pub fn select_target<'a>(manifest: &'a Manifest, abi: &str) -> Option<(&'a str, &'a TargetArtifact)> {
    let primary = target_id_for_abi(abi);
    if let Some((key, artifact)) = manifest.targets.get_key_value(primary) {
        return Some((key.as_str(), artifact));
    }
    manifest.targets.get_key_value("android-universal").map(|(key, artifact)| (key.as_str(), artifact))
}

/// Resolves localized release notes with exact match, language prefix, zh-CN, en, and first-entry fallback.
pub fn select_notes(notes: &BTreeMap<String, String>, locale: &str) -> String {
    let normalized = locale.trim().replace('_', "-");
    if let Some(exact) = notes.get(&normalized)
        && !exact.trim().is_empty()
    {
        return exact.trim().to_owned();
    }
    let lower = normalized.to_ascii_lowercase();
    if let Some((_, value)) = notes.iter().find(|(k, v)| k.eq_ignore_ascii_case(&normalized) && !v.trim().is_empty()) {
        return value.trim().to_owned();
    }
    if let Some((lang, _)) = lower.split_once('-')
        && let Some((_, value)) = notes.iter().find(|(k, v)| {
            let kl = k.to_ascii_lowercase();
            (kl == lang || kl.starts_with(&format!("{lang}-"))) && !v.trim().is_empty()
        })
    {
        return value.trim().to_owned();
    }
    for fallback in ["zh-CN", "en"] {
        if let Some(value) = notes.get(fallback)
            && !value.trim().is_empty()
        {
            return value.trim().to_owned();
        }
    }
    notes.values().find(|v| !v.trim().is_empty()).map(|v| v.trim().to_owned()).unwrap_or_default()
}

pub fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut ctx = Context::new(&SHA256);
    ctx.update(data);
    hex_lower(ctx.finish().as_ref())
}

/// Removes leftover .part/.extract/.zip downloads and APKs/markers whose version is <= current_version.
pub fn cleanup_old_updates(cache_dir: &Path, current_version: &str) {
    let dir = cache_dir.join("updates");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.ends_with(".part") || name.ends_with(".extract") || name.ends_with(".zip") {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        if let Some(ver) = extract_artifact_version(name)
            && !is_newer(current_version, ver)
        {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn extract_artifact_version(file_name: &str) -> Option<&str> {
    let rest = file_name.strip_prefix("folia-v")?;
    let trimmed = rest.strip_suffix(".apk.sha256").or_else(|| rest.strip_suffix(".apk"))?;
    Some(trimmed.split('-').next().unwrap_or(trimmed))
}

enum FetchOutcome {
    Ok(Vec<u8>),
    NotFound,
}

async fn fetch_bounded(client: &reqwest::Client, url: &str, max_bytes: usize) -> Result<FetchOutcome, String> {
    check_https_url(url).map_err(|_| "更新地址必须使用 HTTPS".to_owned())?;
    let mut resp = client.get(url).send().await.map_err(|err| format!("网络请求失败: {err}"))?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(FetchOutcome::NotFound);
    }
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    if resp.content_length().is_some_and(|len| len as usize > max_bytes) {
        return Err("更新清单体积超出限制".to_owned());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|err| format!("读取更新信息失败: {err}"))? {
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err("更新清单体积超出限制".to_owned());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(FetchOutcome::Ok(bytes))
}

fn build_http_client(timeout: Duration, current_version: &str) -> Result<reqwest::Client, String> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .timeout(timeout)
        .user_agent(format!("Folia-Android/{current_version}"))
        .build()
        .map_err(|err| format!("网络客户端初始化失败: {err}"))
}

async fn check_remote(
    url: &str,
    current_version: &str,
    abi: &str,
    locale: &str,
    cache_dir: &Path,
) -> Result<Option<UpdateSnapshot>, String> {
    check_remote_with_key(url, current_version, abi, locale, cache_dir, &PUBLIC_KEY).await
}

async fn check_remote_with_key(
    url: &str,
    current_version: &str,
    abi: &str,
    locale: &str,
    cache_dir: &Path,
    public_key: &[u8],
) -> Result<Option<UpdateSnapshot>, String> {
    let client = build_http_client(MANIFEST_TIMEOUT, current_version)?;
    let sig_url = format!("{url}.sig");
    let (manifest_res, sig_res) =
        tokio::join!(fetch_bounded(&client, url, MAX_MANIFEST_BYTES), fetch_bounded(&client, &sig_url, MAX_SIG_BYTES));
    let payload = match manifest_res.map_err(|err| format!("获取更新清单失败: {err}"))? {
        FetchOutcome::Ok(bytes) => bytes,
        FetchOutcome::NotFound => {
            return Err("未找到更新清单 (HTTP 404)，当前频道可能尚未发布版本".to_owned());
        }
    };
    let sig_bytes = match sig_res.map_err(|err| format!("获取更新签名失败: {err}"))? {
        FetchOutcome::Ok(bytes) => bytes,
        FetchOutcome::NotFound => return Err("签名文件缺失 (HTTP 404)".to_owned()),
    };
    let sig_text = std::str::from_utf8(&sig_bytes).map_err(|_| "签名编码无效".to_owned())?;
    verify_manifest_signature(&payload, sig_text, public_key)?;
    let manifest = parse_manifest(&payload)?;
    if !is_newer(current_version, &manifest.version) {
        return Ok(None);
    }
    let Some((target_id, artifact)) = select_target(&manifest, abi) else {
        return Err("当前设备架构暂无可用安装包".to_owned());
    };
    let target_id = target_id.to_owned();
    let artifact = artifact.clone();
    check_https_url(&artifact.url).map_err(|_| "安装包地址必须使用 HTTPS".to_owned())?;
    let notes = select_notes(&manifest.notes, locale);
    let ready_path = apk_final_path(cache_dir, &manifest.version);
    let already_ready = ready_path.is_file() && is_ready_apk_matching(&ready_path, &artifact.sha256);
    Ok(Some(UpdateSnapshot {
        phase: if already_ready { UpdatePhase::Ready } else { UpdatePhase::Available },
        version: manifest.version,
        published_at: manifest.published_at,
        notes,
        target_id,
        url: artifact.url,
        sha256: artifact.sha256,
        total_bytes: artifact.size,
        downloaded_bytes: if already_ready { artifact.size } else { 0 },
        speed_bps: 0,
        apk_path: if already_ready { ready_path.to_string_lossy().into_owned() } else { String::new() },
        error: String::new(),
    }))
}

fn apk_final_path(cache_dir: &Path, version: &str) -> PathBuf {
    cache_dir.join("updates").join(format!("folia-v{version}.apk"))
}

fn apk_part_path(cache_dir: &Path, version: &str) -> PathBuf {
    cache_dir.join("updates").join(format!("folia-v{version}.pkg.part"))
}

fn apk_marker_path(final_apk: &Path) -> PathBuf {
    let mut name = final_apk.as_os_str().to_os_string();
    name.push(".sha256");
    PathBuf::from(name)
}

fn is_ready_apk_matching(apk_path: &Path, expected_sha256: &str) -> bool {
    let marker = apk_marker_path(apk_path);
    if let Ok(saved) = std::fs::read_to_string(&marker)
        && saved.trim().eq_ignore_ascii_case(expected_sha256.trim())
    {
        return true;
    }
    verify_file_sha256(apk_path, expected_sha256)
}

fn verify_file_sha256(path: &Path, expected_hex: &str) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut hasher = Context::new(&SHA256);
    let mut buf = [0u8; 32 * 1024];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => return false,
        }
    }
    hex_lower(hasher.finish().as_ref()).eq_ignore_ascii_case(expected_hex.trim())
}

struct ZipEntry {
    name: String,
    method: u16,
    compressed_size: u64,
    uncompressed_size: u64,
    local_header_offset: u64,
}

fn read_u16_le(bytes: &[u8], off: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(off..off + 2)?.try_into().ok()?))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(off..off + 4)?.try_into().ok()?))
}

fn read_zip_entries(file: &mut std::fs::File) -> Result<Vec<ZipEntry>, String> {
    let file_len = file.seek(SeekFrom::End(0)).map_err(|err| format!("读取安装包失败: {err}"))?;
    if file_len < 22 {
        return Err("下载文件不是有效的 APK 或 ZIP 安装包".to_owned());
    }
    let tail_len = file_len.min(65_557) as usize;
    file.seek(SeekFrom::End(-(tail_len as i64))).map_err(|err| format!("读取安装包失败: {err}"))?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail).map_err(|err| format!("读取安装包失败: {err}"))?;
    let eocd_pos = (0..=tail.len() - 22)
        .rev()
        .find(|&i| tail.get(i..i + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]))
        .ok_or_else(|| "下载文件不是有效的 APK 或 ZIP 安装包".to_owned())?;
    let total_entries = read_u16_le(&tail, eocd_pos + 10).ok_or_else(|| "ZIP 目录损坏".to_owned())? as usize;
    let cd_size = read_u32_le(&tail, eocd_pos + 12).ok_or_else(|| "ZIP 目录损坏".to_owned())? as usize;
    let cd_offset = read_u32_le(&tail, eocd_pos + 16).ok_or_else(|| "ZIP 目录损坏".to_owned())? as u64;
    if cd_offset.saturating_add(cd_size as u64) > file_len || cd_size > 16 * 1024 * 1024 {
        return Err("ZIP 目录边界无效".to_owned());
    }
    file.seek(SeekFrom::Start(cd_offset)).map_err(|err| format!("读取 ZIP 目录失败: {err}"))?;
    let mut cd = vec![0u8; cd_size];
    file.read_exact(&mut cd).map_err(|err| format!("读取 ZIP 目录失败: {err}"))?;
    let mut entries = Vec::with_capacity(total_entries.min(4096));
    let mut pos = 0usize;
    for _ in 0..total_entries {
        if pos + 46 > cd.len() || cd.get(pos..pos + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            return Err("ZIP 目录项损坏".to_owned());
        }
        let method = read_u16_le(&cd, pos + 10).ok_or_else(|| "ZIP 目录项损坏".to_owned())?;
        let compressed_size = read_u32_le(&cd, pos + 20).ok_or_else(|| "ZIP 目录项损坏".to_owned())? as u64;
        let uncompressed_size = read_u32_le(&cd, pos + 24).ok_or_else(|| "ZIP 目录项损坏".to_owned())? as u64;
        let name_len = read_u16_le(&cd, pos + 28).ok_or_else(|| "ZIP 目录项损坏".to_owned())? as usize;
        let extra_len = read_u16_le(&cd, pos + 30).ok_or_else(|| "ZIP 目录项损坏".to_owned())? as usize;
        let comment_len = read_u16_le(&cd, pos + 32).ok_or_else(|| "ZIP 目录项损坏".to_owned())? as usize;
        let local_header_offset = read_u32_le(&cd, pos + 42).ok_or_else(|| "ZIP 目录项损坏".to_owned())? as u64;
        let name_end = pos + 46 + name_len;
        let Some(name_bytes) = cd.get(pos + 46..name_end) else {
            return Err("ZIP 文件名越界".to_owned());
        };
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        entries.push(ZipEntry { name, method, compressed_size, uncompressed_size, local_header_offset });
        pos = name_end.saturating_add(extra_len).saturating_add(comment_len);
    }
    Ok(entries)
}

fn is_safe_zip_entry_path(name: &str) -> bool {
    if name.is_empty() || name.starts_with('/') || name.starts_with('\\') || name.contains('\\') || name.contains(':') {
        return false;
    }
    Path::new(name).components().all(|c| matches!(c, Component::Normal(_)))
}

/// Finalizes a SHA-256-verified downloaded package into `final_apk`, supporting both direct `.apk` and `.zip`-wrapped `.apk`.
pub fn finalize_package(downloaded_part: &Path, final_apk: &Path, source_url: &str) -> Result<(), String> {
    const MAX_APK_BYTES: u64 = 512 * 1024 * 1024;
    let mut archive = std::fs::File::open(downloaded_part).map_err(|err| format!("无法打开下载文件: {err}"))?;
    let entries = read_zip_entries(&mut archive)?;
    let url_is_apk = source_url.split('?').next().unwrap_or(source_url).to_ascii_lowercase().ends_with(".apk");
    let has_manifest = entries.iter().any(|entry| entry.name == "AndroidManifest.xml");
    if has_manifest || url_is_apk {
        drop(archive);
        if final_apk.exists() {
            let _ = std::fs::remove_file(final_apk);
        }
        std::fs::rename(downloaded_part, final_apk).map_err(|err| format!("保存安装包失败: {err}"))?;
        return Ok(());
    }
    // Outer .zip wrapping an .apk (e.g. Bitiful S4 object storage): validate entry path and extract safely.
    let mut apk_entry: Option<&ZipEntry> = None;
    for entry in &entries {
        if entry.name.to_ascii_lowercase().ends_with(".apk") {
            if !is_safe_zip_entry_path(&entry.name) {
                let _ = std::fs::remove_file(downloaded_part);
                return Err("压缩包内存在不安全路径，已拒绝解压".to_owned());
            }
            apk_entry = Some(entry);
            break;
        }
    }
    let Some(entry) = apk_entry else {
        let _ = std::fs::remove_file(downloaded_part);
        return Err("更新压缩包中未找到 APK 安装包".to_owned());
    };
    if entry.uncompressed_size > MAX_APK_BYTES {
        let _ = std::fs::remove_file(downloaded_part);
        return Err("安装包体积超出安全限制".to_owned());
    }
    archive.seek(SeekFrom::Start(entry.local_header_offset)).map_err(|err| format!("读取压缩包条目失败: {err}"))?;
    let mut lfh = [0u8; 30];
    archive.read_exact(&mut lfh).map_err(|err| format!("读取压缩包条目头失败: {err}"))?;
    if lfh.get(0..4) != Some(&[0x50, 0x4b, 0x03, 0x04]) {
        let _ = std::fs::remove_file(downloaded_part);
        return Err("压缩包本地文件头损坏".to_owned());
    }
    let lfh_name_len = read_u16_le(&lfh, 26).ok_or_else(|| "压缩包头损坏".to_owned())? as u64;
    let lfh_extra_len = read_u16_le(&lfh, 28).ok_or_else(|| "压缩包头损坏".to_owned())? as u64;
    archive
        .seek(SeekFrom::Current((lfh_name_len + lfh_extra_len) as i64))
        .map_err(|err| format!("定位安装包数据失败: {err}"))?;
    let extract_path = final_apk.with_extension("apk.extract");
    let mut out = std::fs::File::create(&extract_path).map_err(|err| format!("无法创建解压文件: {err}"))?;
    let limited = archive.take(entry.compressed_size);
    let copy_result = match entry.method {
        0 => std::io::copy(&mut limited.take(MAX_APK_BYTES), &mut out),
        8 => {
            let decoder = DeflateDecoder::new(limited);
            std::io::copy(&mut decoder.take(MAX_APK_BYTES), &mut out)
        }
        other => {
            drop(out);
            let _ = std::fs::remove_file(&extract_path);
            let _ = std::fs::remove_file(downloaded_part);
            return Err(format!("不支持的压缩算法 ({other})"));
        }
    };
    drop(out);
    if let Err(err) = copy_result {
        let _ = std::fs::remove_file(&extract_path);
        let _ = std::fs::remove_file(downloaded_part);
        return Err(format!("解压安装包失败: {err}"));
    }
    let _ = std::fs::remove_file(downloaded_part);
    if final_apk.exists() {
        let _ = std::fs::remove_file(final_apk);
    }
    std::fs::rename(&extract_path, final_apk).map_err(|err| format!("保存解压后的安装包失败: {err}"))?;
    Ok(())
}

async fn download_apk(
    version: &str,
    url: &str,
    expected_sha256: &str,
    expected_size: u64,
    current_version: &str,
    cache_dir: &Path,
    mut on_progress: impl FnMut(u64, u64, u64),
) -> Result<PathBuf, String> {
    check_https_url(url)?;
    let dir = cache_dir.join("updates");
    std::fs::create_dir_all(&dir).map_err(|err| format!("无法创建更新缓存目录: {err}"))?;
    let final_path = apk_final_path(cache_dir, version);
    let part_path = apk_part_path(cache_dir, version);
    let client = build_http_client(DOWNLOAD_TIMEOUT, current_version)?;
    let mut resp = client.get(url).send().await.map_err(|err| format!("下载失败: {err}"))?;
    if !resp.status().is_success() {
        return Err(format!("下载失败 (HTTP {})", resp.status().as_u16()));
    }
    let total = resp.content_length().unwrap_or(expected_size);
    let mut file = std::fs::File::create(&part_path).map_err(|err| format!("无法创建安装包文件: {err}"))?;
    let mut hasher = Context::new(&SHA256);
    let mut downloaded: u64 = 0;
    let mut window_bytes: u64 = 0;
    let mut window_start = Instant::now();
    let mut speed_bps: u64 = 0;
    on_progress(0, total, 0);
    while let Some(chunk) = resp.chunk().await.map_err(|err| format!("下载中断: {err}"))? {
        if let Err(err) = file.write_all(&chunk) {
            drop(file);
            let _ = std::fs::remove_file(&part_path);
            return Err(format!("写入安装包失败: {err}"));
        }
        hasher.update(&chunk);
        let len = chunk.len() as u64;
        downloaded = downloaded.saturating_add(len);
        window_bytes = window_bytes.saturating_add(len);
        let elapsed = window_start.elapsed();
        if elapsed >= Duration::from_millis(110) {
            let instant_bps = (window_bytes as f64 / elapsed.as_secs_f64()) as u64;
            speed_bps = if speed_bps == 0 { instant_bps } else { (speed_bps * 3 + instant_bps) / 4 };
            on_progress(downloaded, total, speed_bps);
            window_bytes = 0;
            window_start = Instant::now();
        }
    }
    on_progress(downloaded, total, speed_bps);
    drop(file);
    let actual = hex_lower(hasher.finish().as_ref());
    if !actual.eq_ignore_ascii_case(expected_sha256.trim()) {
        let _ = std::fs::remove_file(&part_path);
        return Err("安装包 SHA-256 校验失败，已自动删除损坏文件".to_owned());
    }
    finalize_package(&part_path, &final_path, url)?;
    let _ = std::fs::write(apk_marker_path(&final_path), expected_sha256.trim());
    Ok(final_path)
}

struct UpdateState {
    generation: u64,
    task: Option<tokio::task::AbortHandle>,
    snapshot: UpdateSnapshot,
    current_version: String,
}

pub(crate) struct UpdateHost {
    runtime: tokio::runtime::Runtime,
    cache_dir: PathBuf,
    state: Arc<Mutex<UpdateState>>,
}

impl UpdateHost {
    pub(crate) fn start(cache_dir: PathBuf) -> Result<Self, crate::BridgeError> {
        let runtime =
            tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().map_err(|error| {
                crate::BridgeError::Directory { reason: format!("cannot start updater runtime: {error}") }
            })?;
        Ok(Self {
            runtime,
            cache_dir,
            state: Arc::new(Mutex::new(UpdateState {
                generation: 0,
                task: None,
                snapshot: UpdateSnapshot::default(),
                current_version: String::new(),
            })),
        })
    }

    pub(crate) fn snapshot(&self) -> UpdateSnapshot {
        self.state.lock().snapshot.clone()
    }

    pub(crate) fn cleanup(&self, current_version: &str) {
        cleanup_old_updates(&self.cache_dir, current_version);
    }

    pub(crate) fn reset(&self) {
        let mut guard = self.state.lock();
        guard.generation = guard.generation.wrapping_add(1);
        if let Some(prev) = guard.task.take() {
            prev.abort();
        }
        guard.snapshot = UpdateSnapshot::default();
    }

    pub(crate) fn begin_check(
        &self,
        source: UpdateSource,
        channel: UpdateChannel,
        current_version: String,
        abi: String,
        locale: String,
    ) {
        let mut guard = self.state.lock();
        guard.generation = guard.generation.wrapping_add(1);
        if let Some(prev) = guard.task.take() {
            prev.abort();
        }
        guard.current_version = current_version.clone();
        guard.snapshot = UpdateSnapshot { phase: UpdatePhase::Checking, ..UpdateSnapshot::default() };
        let generation = guard.generation;
        let state = Arc::clone(&self.state);
        let cache_dir = self.cache_dir.clone();
        let url = manifest_url_for(source, channel);
        if url.is_empty() {
            guard.snapshot = UpdateSnapshot {
                phase: UpdatePhase::Error,
                error: "未配置更新清单地址".to_owned(),
                ..UpdateSnapshot::default()
            };
            return;
        }
        tracing::info!(?source, ?channel, %url, %current_version, %abi, "update check started");
        let task = self.runtime.spawn(async move {
            let result = check_remote(&url, &current_version, &abi, &locale, &cache_dir).await;
            let mut guard = state.lock();
            if guard.generation != generation {
                return;
            }
            match result {
                Ok(Some(snapshot)) => {
                    tracing::info!(version = %snapshot.version, target = %snapshot.target_id, "update available");
                    guard.snapshot = snapshot;
                }
                Ok(None) => {
                    tracing::info!("update check finished: up to date");
                    guard.snapshot = UpdateSnapshot { phase: UpdatePhase::UpToDate, ..UpdateSnapshot::default() };
                }
                Err(error) => {
                    tracing::warn!(%error, "update check failed");
                    guard.snapshot = UpdateSnapshot { phase: UpdatePhase::Error, error, ..UpdateSnapshot::default() };
                }
            }
        });
        guard.task = Some(task.abort_handle());
    }

    pub(crate) fn begin_download(&self) {
        let mut guard = self.state.lock();
        if guard.snapshot.phase != UpdatePhase::Available && guard.snapshot.phase != UpdatePhase::Error {
            return;
        }
        if guard.snapshot.url.is_empty() || guard.snapshot.sha256.is_empty() || guard.snapshot.version.is_empty() {
            return;
        }
        guard.generation = guard.generation.wrapping_add(1);
        if let Some(prev) = guard.task.take() {
            prev.abort();
        }
        let generation = guard.generation;
        let version = guard.snapshot.version.clone();
        let url = guard.snapshot.url.clone();
        let sha256 = guard.snapshot.sha256.clone();
        let expected_size = guard.snapshot.total_bytes;
        let current_version = guard.current_version.clone();
        guard.snapshot.phase = UpdatePhase::Downloading;
        guard.snapshot.downloaded_bytes = 0;
        guard.snapshot.speed_bps = 0;
        guard.snapshot.error.clear();
        let state = Arc::clone(&self.state);
        let cache_dir = self.cache_dir.clone();
        let task = self.runtime.spawn(async move {
            let progress_state = Arc::clone(&state);
            let result = download_apk(
                &version,
                &url,
                &sha256,
                expected_size,
                &current_version,
                &cache_dir,
                move |downloaded, total, speed_bps| {
                    let mut guard = progress_state.lock();
                    if guard.generation == generation && guard.snapshot.phase == UpdatePhase::Downloading {
                        guard.snapshot.downloaded_bytes = downloaded;
                        if total > 0 {
                            guard.snapshot.total_bytes = total;
                        }
                        guard.snapshot.speed_bps = speed_bps;
                    }
                },
            )
            .await;
            let mut guard = state.lock();
            if guard.generation != generation {
                return;
            }
            match result {
                Ok(path) => {
                    guard.snapshot.phase = UpdatePhase::Ready;
                    guard.snapshot.apk_path = path.to_string_lossy().into_owned();
                    guard.snapshot.speed_bps = 0;
                    if guard.snapshot.total_bytes > 0 {
                        guard.snapshot.downloaded_bytes = guard.snapshot.total_bytes;
                    }
                }
                Err(error) => {
                    guard.snapshot.phase = UpdatePhase::Error;
                    guard.snapshot.speed_bps = 0;
                    guard.snapshot.error = error;
                }
            }
        });
        guard.task = Some(task.abort_handle());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    fn test_keypair() -> Result<(Ed25519KeyPair, Vec<u8>), String> {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).map_err(|_| "cannot generate test keypair".to_owned())?;
        let pair =
            Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).map_err(|_| "cannot parse generated test keypair".to_owned())?;
        let public = pair.public_key().as_ref().to_vec();
        Ok((pair, public))
    }

    fn sign_b64(pair: &Ed25519KeyPair, payload: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(pair.sign(payload).as_ref())
    }

    fn temp_cache_dir(label: &str) -> Result<PathBuf, String> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("folia-updater-{label}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
        Ok(dir)
    }

    fn spawn_http_server(
        routes: BTreeMap<String, (u16, Vec<u8>)>,
        expected_requests: usize,
    ) -> Result<(String, std::thread::JoinHandle<()>), String> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
        let addr = listener.local_addr().map_err(|err| err.to_string())?;
        let handle = std::thread::spawn(move || {
            for _ in 0..expected_requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut request = Vec::new();
                let mut chunk = [0u8; 1024];
                loop {
                    match stream.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            request.extend_from_slice(&chunk[..n]);
                            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                let text = String::from_utf8_lossy(&request);
                let path = text.lines().next().and_then(|line| line.split_whitespace().nth(1)).unwrap_or("/");
                let (status, body) =
                    routes.get(path).map(|(status, body)| (*status, body.as_slice())).unwrap_or((404, &[][..]));
                let reason = if status == 200 { "OK" } else { "Not Found" };
                let header = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        });
        Ok((format!("http://{addr}"), handle))
    }

    fn run_check(
        url: &str,
        current_version: &str,
        abi: &str,
        locale: &str,
        cache_dir: &Path,
        public_key: &[u8],
    ) -> Result<Option<UpdateSnapshot>, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|err| err.to_string())?;
        runtime.block_on(check_remote_with_key(url, current_version, abi, locale, cache_dir, public_key))
    }

    #[test]
    fn semver_ordering_and_newer_detection() {
        assert!(is_newer("0.1.2", "0.1.3"));
        assert!(is_newer("v0.1.2", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
        assert!(is_newer("0.2.0-beta.1", "0.2.0"));
        assert!(is_newer("0.2.0-beta.1", "0.2.0-beta.2"));
        assert!(is_newer("0.2.0-beta.2", "0.2.0-beta.10"));
        assert!(is_newer("0.2.0-beta.2", "0.2.0-rc.1"));
        assert!(!is_newer("0.2.0", "0.2.0+build.5"));
        assert!(!is_newer("not-a-version", "1.0.0"));
        assert!(!is_newer("1.0.0", "not-a-version"));
        assert!(parse_semver("1.2.3-alpha.1+build").is_some());
        assert!(parse_semver("1.2").is_none());
        assert!(parse_semver("1.2.3-").is_none());
        assert!(parse_semver("1.2.3+").is_none());
        assert!(parse_semver("1.2.3+build.5").is_some());
    }

    #[test]
    fn manifest_parsing_defaults_and_errors() -> Result<(), String> {
        let payload = br#"{
            "version": "0.2.0",
            "published_at": "2026-01-01T00:00:00Z",
            "notes": {"zh-CN": "\u65b0\u7248\u672c", "en": "New release"},
            "targets": {
                "android-arm64": {
                    "url": "https://example.com/folia-arm64.apk",
                    "sha256": "deadbeef",
                    "size": 123
                }
            }
        }"#;
        let manifest = parse_manifest(payload)?;
        assert_eq!(manifest.version, "0.2.0");
        assert_eq!(manifest.published_at, "2026-01-01T00:00:00Z");
        assert_eq!(manifest.notes.get("en").map(String::as_str), Some("New release"));
        let arm64 = manifest.targets.get("android-arm64").ok_or("missing arm64 target")?;
        assert_eq!(arm64.size, 123);
        assert_eq!(arm64.url, "https://example.com/folia-arm64.apk");

        let minimal = parse_manifest(br#"{"version":"1.0.0"}"#)?;
        assert!(minimal.published_at.is_empty());
        assert!(minimal.notes.is_empty());
        assert!(minimal.targets.is_empty());
        assert!(parse_manifest(b"not json").is_err());
        Ok(())
    }

    #[test]
    fn target_selection_prefers_primary_abi_then_universal() -> Result<(), String> {
        let manifest = parse_manifest(
            br#"{
                "version": "1.0.0",
                "targets": {
                    "android-arm64": {"url": "https://example.com/arm64.apk", "sha256": "a", "size": 1},
                    "android-x86_64": {"url": "https://example.com/x86_64.apk", "sha256": "b", "size": 2}
                }
            }"#,
        )?;
        let (id, artifact) = select_target(&manifest, "arm64-v8a").ok_or("missing arm64 selection")?;
        assert_eq!(id, "android-arm64");
        assert_eq!(artifact.sha256, "a");
        let (id, artifact) = select_target(&manifest, "x86_64").ok_or("missing x86_64 selection")?;
        assert_eq!(id, "android-x86_64");
        assert_eq!(artifact.sha256, "b");
        assert_eq!(target_id_for_abi("aarch64"), "android-arm64");
        assert_eq!(target_id_for_abi("amd64"), "android-x86_64");
        assert_eq!(target_id_for_abi("mips"), "android-universal");
        assert!(select_target(&manifest, "armeabi-v7a").is_none());

        let universal = parse_manifest(
            br#"{
                "version": "1.0.0",
                "targets": {
                    "android-universal": {"url": "https://example.com/universal.apk", "sha256": "u", "size": 3}
                }
            }"#,
        )?;
        let (id, artifact) = select_target(&universal, "arm64-v8a").ok_or("missing universal fallback")?;
        assert_eq!(id, "android-universal");
        assert_eq!(artifact.sha256, "u");
        Ok(())
    }

    #[test]
    fn signature_verification_accepts_valid_and_rejects_invalid() -> Result<(), String> {
        let (pair, public) = test_keypair()?;
        let payload = br#"{"version":"0.2.0"}"#;
        let signature = sign_b64(&pair, payload);
        verify_manifest_signature(payload, &signature, &public)?;
        verify_manifest_signature(payload, &format!("{signature}\n"), &public)?;

        assert!(verify_manifest_signature(b"{\"version\":\"9.9.9\"}", &signature, &public).is_err());
        assert!(verify_manifest_signature(payload, "not-base64!", &public).is_err());
        assert!(verify_manifest_signature(payload, "AAAA", &public).is_err());
        let (_, other_public) = test_keypair()?;
        assert!(verify_manifest_signature(payload, &signature, &other_public).is_err());
        Ok(())
    }

    #[test]
    fn url_validation_and_manifest_url_resolution() {
        assert!(check_https_url("https://example.com/latest.json").is_ok());
        assert!(check_https_url("http://example.com/latest.json").is_err());
        assert!(check_https_url("ftp://example.com/latest.json").is_err());
        assert!(check_https_url("file:///tmp/latest.json").is_err());
        assert!(check_https_url("http://127.0.0.1:8080/latest.json").is_ok());

        let stable = resolve_manifest_url(UpdateChannel::Stable, None, None);
        let beta = resolve_manifest_url(UpdateChannel::Beta, None, None);
        assert!(stable.starts_with("https://github.com/"));
        assert!(stable.ends_with("/latest.json"));
        assert!(beta.contains("/download/limo/"));
        assert_ne!(stable, beta);
        assert!(!manifest_url_for(UpdateSource::Official, UpdateChannel::Stable).is_empty());
        assert!(!manifest_url_for(UpdateSource::Github, UpdateChannel::Beta).is_empty());

        let runtime =
            resolve_manifest_url(UpdateChannel::Beta, Some("https://updates.example.com/custom.json".to_owned()), None);
        assert_eq!(runtime, "https://updates.example.com/custom.json");
        let build = resolve_manifest_url(
            UpdateChannel::Stable,
            None,
            Some("https://updates.example.com/built.json".to_owned()),
        );
        assert_eq!(build, "https://updates.example.com/built.json");
        let build_overridden = resolve_manifest_url(
            UpdateChannel::Stable,
            Some("https://updates.example.com/runtime.json".to_owned()),
            Some("https://updates.example.com/built.json".to_owned()),
        );
        assert_eq!(build_overridden, "https://updates.example.com/runtime.json");
    }

    #[test]
    fn notes_selection_matches_locale_and_falls_back() {
        let mut notes = BTreeMap::new();
        let _ = notes.insert("en".to_owned(), "English notes".to_owned());
        let _ = notes.insert("zh-CN".to_owned(), "中文说明".to_owned());
        let _ = notes.insert("zh-TW".to_owned(), "繁體說明".to_owned());
        assert_eq!(select_notes(&notes, "zh-TW"), "繁體說明");
        assert_eq!(select_notes(&notes, "zh_CN"), "中文说明");
        assert_eq!(select_notes(&notes, "en-US"), "English notes");
        assert_eq!(select_notes(&notes, "fr-FR"), "中文说明");

        let mut empty = BTreeMap::new();
        let _ = empty.insert("en".to_owned(), "  ".to_owned());
        assert_eq!(select_notes(&empty, "en"), "");
    }

    #[test]
    fn check_remote_verifies_signed_manifest_over_local_http() -> Result<(), String> {
        let (pair, public) = test_keypair()?;
        let cache = temp_cache_dir("success")?;
        let manifest_json = br#"{
            "version": "0.2.0",
            "published_at": "2026-01-01T00:00:00Z",
            "notes": {"zh-CN": "\u65b0\u7248\u672c", "en": "New release"},
            "targets": {
                "android-arm64": {
                    "url": "http://127.0.0.1:1/folia-0.2.0-android-arm64.apk",
                    "sha256": "deadbeef",
                    "size": 1234
                }
            }
        }"#;
        let signature = sign_b64(&pair, manifest_json);
        let mut routes = BTreeMap::new();
        let _ = routes.insert("/latest.json".to_owned(), (200, manifest_json.to_vec()));
        let _ = routes.insert("/latest.json.sig".to_owned(), (200, signature.into_bytes()));
        let (base, server) = spawn_http_server(routes, 2)?;
        let url = format!("{base}/latest.json");
        let result = run_check(&url, "0.1.2", "arm64-v8a", "zh-CN", &cache, &public);
        server.join().map_err(|_| "server thread panicked".to_owned())?;
        let snapshot = result?.ok_or("expected update available")?;
        assert_eq!(snapshot.phase, UpdatePhase::Available);
        assert_eq!(snapshot.version, "0.2.0");
        assert_eq!(snapshot.target_id, "android-arm64");
        assert_eq!(snapshot.notes, "新版本");
        assert_eq!(snapshot.sha256, "deadbeef");
        assert_eq!(snapshot.total_bytes, 1234);
        assert_eq!(snapshot.published_at, "2026-01-01T00:00:00Z");
        assert_eq!(snapshot.url, "http://127.0.0.1:1/folia-0.2.0-android-arm64.apk");
        let _ = std::fs::remove_dir_all(&cache);

        let cache = temp_cache_dir("uptodate")?;
        let mut routes = BTreeMap::new();
        let _ = routes.insert("/latest.json".to_owned(), (200, manifest_json.to_vec()));
        let _ = routes.insert("/latest.json.sig".to_owned(), (200, sign_b64(&pair, manifest_json).into_bytes()));
        let (base, server) = spawn_http_server(routes, 2)?;
        let url = format!("{base}/latest.json");
        let result = run_check(&url, "0.2.0", "arm64-v8a", "en", &cache, &public);
        server.join().map_err(|_| "server thread panicked".to_owned())?;
        assert!(result?.is_none());
        let _ = std::fs::remove_dir_all(&cache);
        Ok(())
    }

    #[test]
    fn check_remote_reports_signature_and_missing_manifest_errors() -> Result<(), String> {
        let (pair, public) = test_keypair()?;
        let cache = temp_cache_dir("errors")?;
        let manifest_json = br#"{
            "version": "0.2.0",
            "targets": {
                "android-arm64": {
                    "url": "http://127.0.0.1:1/folia-0.2.0-android-arm64.apk",
                    "sha256": "deadbeef",
                    "size": 1234
                }
            }
        }"#;

        let mut routes = BTreeMap::new();
        let _ = routes.insert("/latest.json".to_owned(), (200, manifest_json.to_vec()));
        let _ = routes.insert("/latest.json.sig".to_owned(), (200, sign_b64(&pair, b"different payload").into_bytes()));
        let (base, server) = spawn_http_server(routes, 2)?;
        let url = format!("{base}/latest.json");
        let result = run_check(&url, "0.1.2", "arm64-v8a", "en", &cache, &public);
        server.join().map_err(|_| "server thread panicked".to_owned())?;
        assert!(result.err().unwrap_or_default().contains("signature"));

        let mut routes = BTreeMap::new();
        let _ = routes.insert("/latest.json".to_owned(), (200, manifest_json.to_vec()));
        let (base, server) = spawn_http_server(routes, 2)?;
        let url = format!("{base}/latest.json");
        let result = run_check(&url, "0.1.2", "arm64-v8a", "en", &cache, &public);
        server.join().map_err(|_| "server thread panicked".to_owned())?;
        assert!(result.err().unwrap_or_default().contains("签名文件缺失"));

        let (base, server) = spawn_http_server(BTreeMap::new(), 2)?;
        let url = format!("{base}/latest.json");
        let result = run_check(&url, "0.1.2", "arm64-v8a", "en", &cache, &public);
        server.join().map_err(|_| "server thread panicked".to_owned())?;
        assert!(result.err().unwrap_or_default().contains("未找到更新清单"));

        let _ = std::fs::remove_dir_all(&cache);
        Ok(())
    }
}
