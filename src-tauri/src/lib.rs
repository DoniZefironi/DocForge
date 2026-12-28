mod commands;

use docforge_convert::ConverterEngine;
use docforge_core::JobManager;
use docforge_pdf::PdfEngine;
use docforge_tools::ToolRegistry;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;
use tauri::http::{Response, StatusCode};
use tauri::Manager;
use uuid::Uuid;

pub struct AppState {
    pub tools: ToolRegistry,
    pub pdf: PdfEngine,
    pub converter: ConverterEngine,
    pub jobs: JobManager,
    pub open_docs: RwLock<HashMap<String, PathBuf>>,
}

impl AppState {
    fn new() -> Self {
        let tools = ToolRegistry::new();
        let pdf = PdfEngine::new(tools.clone());
        Self {
            tools,
            pdf,
            converter: ConverterEngine::new(),
            jobs: JobManager::new(),
            open_docs: RwLock::new(HashMap::new()),
        }
    }

    pub fn register_doc(&self, path: PathBuf) -> String {
        let id = Uuid::new_v4().to_string();
        self.open_docs
            .write()
            .expect("open_docs lock poisoned")
            .insert(id.clone(), path);
        id
    }

    pub fn get_doc_path(&self, id: &str) -> Option<PathBuf> {
        self.open_docs
            .read()
            .expect("open_docs lock poisoned")
            .get(id)
            .cloned()
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::new())
        .register_uri_scheme_protocol("docforge", |ctx, request| {
            let state = ctx.app_handle().state::<AppState>();
            let uri_path = request.uri().path();
            // Формат пути: /page/{doc_id}/{page_index}/{width}
            let parts: Vec<&str> = uri_path.trim_start_matches('/').split('/').collect();
            if parts.len() == 4 && parts[0] == "page" {
                let doc_id = parts[1];
                let page_index = parts[2].parse::<u32>().ok();
                let width = parts[3].parse::<u32>().ok();

                if let (Some(path), Some(page), Some(w)) =
                    (state.get_doc_path(doc_id), page_index, width)
                {
                    match state.pdf.render_page_png(&path, page, w) {
                        Ok(bytes) => {
                            return Response::builder()
                                .status(StatusCode::OK)
                                .header("Content-Type", "image/png")
                                .header("Cache-Control", "no-store")
                                .body(bytes.as_ref().clone())
                                .unwrap();
                        }
                        Err(err) => {
                            return Response::builder()
                                .status(StatusCode::INTERNAL_SERVER_ERROR)
                                .header("Content-Type", "text/plain; charset=utf-8")
                                .body(err.to_string().into_bytes())
                                .unwrap();
                        }
                    }
                }
            }

            Response::builder()
                .status(StatusCode::NOT_FOUND)
                .header("Content-Type", "text/plain; charset=utf-8")
                .body(b"Not found".to_vec())
                .unwrap()
        })
        .invoke_handler(tauri::generate_handler![
            commands::detect_tools,
            commands::list_formats,
            commands::plan_conversion,
            commands::inspect_pdf,
            commands::search_pdf_text,
            commands::extract_pdf_text,
            commands::pdf_merge,
            commands::pdf_reorder_or_extract,
            commands::pdf_rotate,
            commands::pdf_compress,
            commands::pdf_update_metadata,
            commands::pdf_apply_text_overlay,
            commands::pdf_apply_image_overlay,
            commands::pdf_from_images,
            commands::pdf_export_images,
            commands::expand_conversion_inputs,
            commands::run_batch_convert,
            commands::run_pdf_benchmark,
            commands::get_cache_stats,
            commands::list_jobs,
            commands::cancel_job,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DocForge");
}
