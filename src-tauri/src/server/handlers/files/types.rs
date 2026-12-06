use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone)]
pub struct FileEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified_ms: u64,
}

#[derive(Serialize)]
pub struct ListFilesResponse {
    pub current_path: String,
    pub entries: Vec<FileEntry>,
}

#[derive(Serialize)]
pub struct UploadFileResult {
    pub success: bool,
    pub filename: String,
    pub extracted: bool,
    pub file_count: usize,
    pub message: String,
}
