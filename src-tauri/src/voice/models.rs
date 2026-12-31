//! Automatic downloader and loader for `TelegramMessenger/TinyASR` INT4 models
//! from HuggingFace (`<pack>.tzf.gz`, `silero_vad.onnx.gz`, `tinylid.bin.gz`).

use flate2::read::GzDecoder;
use futures::StreamExt;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const HF_BASE_URL: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models";
const VAD_FILE_GZ: &str = "silero_vad.onnx.gz";
const VAD_FILE: &str = "silero_vad.onnx";
const LID_FILE_GZ: &str = "tinylid.bin.gz";
const LID_FILE: &str = "tinylid.bin";

pub const SUPPORTED_MODEL_PACKS: &[&str] = &[
    "en-ru-uk",
    "en-es-it-pt",
    "fr-de",
    "pl-cs-sk",
    "bg-sr-hr-bs-sl-mk",
    "nl-sv-no-da-is-af",
    "tr-az",
    "ja",
    "ko",
    "zh",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelDownloadStatus {
    NotDownloaded,
    Downloading,
    Loading,
    Ready,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelProgress {
    pub status: ModelDownloadStatus,
    pub model_pack: String,
    pub current_file: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: u8,
    pub size_bytes: u64,
    pub error: Option<String>,
}

impl ModelProgress {
    pub fn initial(pack: &str) -> Self {
        Self {
            status: ModelDownloadStatus::NotDownloaded,
            model_pack: pack.to_string(),
            current_file: None,
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0,
            size_bytes: 0,
            error: None,
        }
    }
}

pub struct LoadedVoiceModels {
    pub asr: tinyasr::Models,
    pub lid: Option<tinyasr::lid::Model>,
    pub pack: String,
}

pub fn validate_model_pack(pack: &str) -> Result<String, String> {
    let clean = pack.trim().to_ascii_lowercase();
    if SUPPORTED_MODEL_PACKS.contains(&clean.as_str()) {
        Ok(clean)
    } else {
        Err(format!("Unsupported TinyASR model pack '{}'", pack))
    }
}

pub fn pack_paths(models_dir: &Path, pack: &str) -> (PathBuf, PathBuf, PathBuf) {
    (
        models_dir.join(format!("{pack}.tzf")),
        models_dir.join(VAD_FILE),
        models_dir.join(LID_FILE),
    )
}

pub fn is_pack_downloaded(models_dir: &Path, pack: &str) -> bool {
    let (asr, vad, lid) = pack_paths(models_dir, pack);
    asr.is_file() && vad.is_file() && lid.is_file()
}

pub fn dir_size_bytes(models_dir: &Path) -> u64 {
    std::fs::read_dir(models_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

pub fn delete_models(models_dir: &Path) -> Result<(), String> {
    if models_dir.is_dir() {
        std::fs::remove_dir_all(models_dir)
            .map_err(|e| format!("Failed to delete voice models directory: {e}"))?;
    }
    Ok(())
}

async fn download_and_gunzip(
    client: &reqwest::Client,
    url: &str,
    dest_path: &Path,
    file_label: &str,
    base_downloaded: u64,
    estimated_total: u64,
    progress: &Arc<RwLock<ModelProgress>>,
) -> Result<u64, String> {
    if dest_path.is_file() {
        return Ok(base_downloaded);
    }
    if let Some(parent) = dest_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Failed to create model directory: {e}"))?;
    }

    {
        let mut p = progress.write();
        p.current_file = Some(file_label.to_string());
        p.error = None;
    }

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to download {file_label}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Failed to download {file_label}: HTTP {}",
            resp.status()
        ));
    }

    let content_len = resp.content_length().unwrap_or(0);
    let out_tmp = dest_path.with_extension("tmp");

    let mut gz_bytes = Vec::with_capacity(content_len as usize);
    let mut stream = resp.bytes_stream();
    let mut file_downloaded = 0u64;

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| format!("Download interrupted ({file_label}): {e}"))?;
        gz_bytes.extend_from_slice(&chunk);
        file_downloaded += chunk.len() as u64;

        let total_done = base_downloaded + file_downloaded;
        let denom = estimated_total.max(total_done).max(1);
        let pct = total_done
            .saturating_mul(100)
            .checked_div(denom)
            .unwrap_or(0)
            .min(99) as u8;
        let mut p = progress.write();
        p.downloaded_bytes = total_done;
        p.total_bytes = denom;
        p.percent = pct;
    }

    let dest_owned = dest_path.to_path_buf();
    let out_tmp_owned = out_tmp.clone();
    let label_owned = file_label.to_string();

    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let mut decoder = GzDecoder::new(&gz_bytes[..]);
        let mut out = std::fs::File::create(&out_tmp_owned)
            .map_err(|e| format!("Failed to create {label_owned}: {e}"))?;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = decoder
                .read(&mut buf)
                .map_err(|e| format!("Failed to decompress {label_owned}: {e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])
                .map_err(|e| format!("Failed to write {label_owned}: {e}"))?;
        }
        out.flush()
            .map_err(|e| format!("Failed to flush {label_owned}: {e}"))?;
        drop(out);
        if let Err(e) = std::fs::rename(&out_tmp_owned, &dest_owned) {
            let _ = std::fs::remove_file(&out_tmp_owned);
            return Err(format!("Failed to finalize {label_owned}: {e}"));
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Decompress task failed: {e}"))??;

    Ok(base_downloaded + file_downloaded)
}

pub async fn download_pack(
    models_dir: PathBuf,
    pack: String,
    progress: Arc<RwLock<ModelProgress>>,
) -> Result<(), String> {
    let pack = validate_model_pack(&pack)?;
    let (asr_path, vad_path, lid_path) = pack_paths(&models_dir, &pack);

    // Approximate combined download size (~38 MiB for en-ru-uk + Silero VAD + TinyLID).
    const ESTIMATED_TOTAL_BYTES: u64 = 38 * 1024 * 1024;

    {
        let mut p = progress.write();
        p.status = ModelDownloadStatus::Downloading;
        p.model_pack = pack.clone();
        p.downloaded_bytes = 0;
        p.total_bytes = ESTIMATED_TOTAL_BYTES;
        p.percent = 0;
        p.error = None;
    }

    let client = reqwest::Client::builder()
        .user_agent(format!("Veron/{}", crate::updater::CURRENT_VERSION))
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let mut done = 0u64;
    let asr_gz = format!("{pack}.tzf.gz");
    done = download_and_gunzip(
        &client,
        &format!("{HF_BASE_URL}/{asr_gz}"),
        &asr_path,
        &asr_gz,
        done,
        ESTIMATED_TOTAL_BYTES,
        &progress,
    )
    .await?;

    done = download_and_gunzip(
        &client,
        &format!("{HF_BASE_URL}/{VAD_FILE_GZ}"),
        &vad_path,
        VAD_FILE_GZ,
        done,
        ESTIMATED_TOTAL_BYTES.max(done),
        &progress,
    )
    .await?;

    if let Err(err) = download_and_gunzip(
        &client,
        &format!("{HF_BASE_URL}/{LID_FILE_GZ}"),
        &lid_path,
        LID_FILE_GZ,
        done,
        ESTIMATED_TOTAL_BYTES.max(done),
        &progress,
    )
    .await
    {
        tracing::warn!(
            "TinyLID download failed (falling back to ASR lang scoring): {}",
            err
        );
    }

    let mut p = progress.write();
    p.current_file = None;
    p.size_bytes = dir_size_bytes(&models_dir);
    p.percent = 100;
    Ok(())
}

pub fn load_models_blocking(models_dir: &Path, pack: &str) -> Result<LoadedVoiceModels, String> {
    let pack = validate_model_pack(pack)?;
    let (asr_path, vad_path, lid_path) = pack_paths(models_dir, &pack);

    let asr_bytes = std::fs::read(&asr_path)
        .map_err(|e| format!("Failed to read TinyASR model '{pack}': {e}"))?;
    let vad_bytes =
        std::fs::read(&vad_path).map_err(|e| format!("Failed to read Silero VAD model: {e}"))?;

    let mut asr = tinyasr::Models::load(tinyasr::Files {
        asr: &asr_bytes,
        vad: &vad_bytes,
    })
    .map_err(|e| format!("Failed to load TinyASR model '{pack}': {e}"))?;

    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 4))
        .unwrap_or(2);
    asr.set_threads(threads);

    let lid = if lid_path.is_file() {
        match std::fs::read(&lid_path)
            .map_err(|e| format!("read error: {e}"))
            .and_then(|bytes| {
                let mut m = tinyasr::lid::Model::from_bytes(&bytes)
                    .map_err(|e| format!("parse error: {e}"))?;
                if let Err(e) = m.set_vad(&vad_bytes) {
                    tracing::warn!("TinyLID set_vad failed: {}", e);
                }
                m.set_threads(threads);
                Ok(m)
            }) {
            Ok(m) => Some(m),
            Err(err) => {
                tracing::warn!("Failed to load TinyLID model: {}", err);
                None
            }
        }
    } else {
        None
    };

    Ok(LoadedVoiceModels { asr, lid, pack })
}
