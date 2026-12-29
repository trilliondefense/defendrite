use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UnzipArgs {
    /// Absolute path to the ZIP archive.
    pub zip_path: String,

    /// Absolute destination directory.
    pub output_dir: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct ConvertArgs {
    /// The absolute path to the local file (e.g. .docx, .pptx, .xlsx, .html, .csv) to convert.
    pub file_path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FileTicketArgs {
    /// Path to the local file (image, audio, video, document, etc.).
    pub file_path: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
pub struct ListArgs {
    pub working_directory: String,
    pub conversation_id: String,
    #[serde(default)]
    pub subpath: String,
}
