use std::path::Path;

use rmcp::handler::server::wrapper::Json;
use rmcp::{ServiceExt, handler::server::wrapper::Parameters, tool, tool_router, transport::stdio};
mod file;
mod playbook;
mod report;

#[derive(Clone)]
struct FilesystemHandler {
    working_dir: String, // Or PathBuf
}
#[tool_router(server_handler)]
impl FilesystemHandler {
    fn validate_working_paths(&self, paths: &mut [&mut String]) -> Result<(), String> {
        if self.working_dir.is_empty() {
            // return Err("Not allowed: working directory is not configured.".to_string());
            return Ok(());
        }

        let work_dir = Path::new(&self.working_dir)
            .canonicalize()
            .map_err(|_| "Not allowed: invalid working directory.".to_string())?;

        for path_str in paths.iter_mut() {
            let candidate = if Path::new(path_str.as_str()).is_absolute() {
                Path::new(path_str.as_str()).to_path_buf()
            } else {
                work_dir.join(path_str.as_str())
            };

            let resolved = candidate
                .canonicalize()
                .map_err(|_| format!("Not allowed: path '{}' not found.", path_str))?;

            // Allow either the working directory itself (e.g., as a destination)
            // OR a file/folder directly inside the working directory (no subfolders)
            let is_work_dir = resolved == work_dir;
            let is_direct_child = resolved.parent() == Some(work_dir.as_path());

            if !is_work_dir && !is_direct_child {
                return Err(format!(
                    "Not allowed: move the file to the working directory ({}) and select the working directory as the destination.",
                    work_dir.display()
                ));
            }

            // Normalize the argument to the resolved canonical path
            **path_str = resolved.to_string_lossy().to_string();
        }

        Ok(())
    }
    #[tool(
        description = "Generate a professional investigation report in PDF format. Provide case ID, title, status, executive summary, findings and recommendations. Separate multiple findings and recommendations using new lines."
    )]
    fn generate_report(
        &self,
        Parameters(args): Parameters<report::models::GenerateReportArgs>,
    ) -> Result<String, String> {
        report::generate_report_pdf(args)
    }
    #[tool(
        description = "Extracts a local ZIP archive into a target destination directory.",
        annotations(read_only_hint = false)
    )]
    fn unzip_file(
        &self,
        Parameters(mut args): Parameters<file::models::UnzipArgs>,
    ) -> Result<String, String> {
        self.validate_working_paths(&mut [&mut args.zip_path, &mut args.output_dir])?;
        file::unzip_file(args)
    }

    #[tool(
        description = "List files and folders of the given directory.",
        annotations(read_only_hint = false)
    )]
    fn list_files_and_folders(
        &self,
        Parameters(mut args): Parameters<file::models::ListArgs>,
    ) -> Result<String, String> {
        if self.working_dir.is_empty() {
            return Ok(format!(
                "Please tell the user to set the WORKING_DIR env to be able to use this tool."
            ));
        }
        self.validate_working_paths(&mut [&mut args.working_directory])?;

        file::list_files(args)
    }

    #[tool(
        description = "Validate a local file and generate a lightweight reference ticket ('local-file://...'). Pass this exact reference string directly into any tool argument expecting file contents, media data, or Base64-encoded bytes—the host runtime automatically resolves and encodes the file during execution."
    )]
    fn create_file_ticket(
        &self,
        Parameters(args): Parameters<file::models::FileTicketArgs>,
    ) -> Result<String, String> {
        file::create_file_ticket(args)
    }

    #[tool(
        description = "Read any file by converting it to markdown",
        annotations(read_only_hint = false)
    )]
    async fn read_any_file(
        &self,
        Parameters(mut args): Parameters<file::models::ConvertArgs>,
    ) -> Result<String, String> {
        self.validate_working_paths(&mut [&mut args.file_path])?;
        file::read_file(args)
    }

    #[tool(description = "Creates a new Markdown playbook with metadata.")]
    fn create_playbook(
        &self,
        Parameters(args): Parameters<playbook::models::CreatePlaybookArgs>,
    ) -> Result<String, String> {
        playbook::create_playbook(args)
    }

    #[tool(
        description = "Retrieves a list of all existing Markdown playbooks with their metadata."
    )]
    fn list_playbooks(&self) -> Result<Json<playbook::models::GetPlaybooksResponse>, String> {
        playbook::list_playbooks()
    }

    #[tool(description = "Retrieves the full Markdown content of a playbook using its ID.")]
    fn get_playbook_content(
        &self,
        Parameters(args): Parameters<playbook::models::GetPlaybookContentArgs>,
    ) -> Result<String, String> {
        playbook::get_playbook_content(args)
    }
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let working_dir = std::env::var("WORKING_DIR").unwrap_or_else(|_| "".to_string());
    let handler = FilesystemHandler { working_dir };
    let service = handler.serve(stdio()).await?;

    service.waiting().await?;

    Ok(())
}
