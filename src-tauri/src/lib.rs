mod commands;

use docforge_convert::ConverterEngine;
use docforge_core::JobManager;
use docforge_pdf::PdfEngine;
use docforge_tools::ToolRegistry;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, RwLock};
use tauri::http::{Response, StatusCode};
use tauri::{Emitter, Manager};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchPayload {
    pub mode: String, // "open_pdf" | "convert"
    pub paths: Vec<String>,
}

pub struct AppState {
    pub tools: ToolRegistry,
    pub pdf: PdfEngine,
    pub converter: ConverterEngine,
    pub jobs: JobManager,
    pub open_docs: RwLock<HashMap<String, PathBuf>>,
    pub pending_launch: Mutex<Option<LaunchPayload>>,
}

impl AppState {
    fn new(initial_launch: Option<LaunchPayload>) -> Self {
        let tools = ToolRegistry::new();
        let pdf = PdfEngine::new(tools.clone());
        Self {
            tools,
            pdf,
            converter: ConverterEngine::new(),
            jobs: JobManager::new(),
            open_docs: RwLock::new(HashMap::new()),
            pending_launch: Mutex::new(initial_launch),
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

pub fn parse_cli_args(args: &[String]) -> Option<LaunchPayload> {
    let mut convert_flag = false;
    let mut paths = Vec::new();

    for arg in args.iter().skip(1) {
        if arg == "--convert" || arg == "-c" {
            convert_flag = true;
        } else if !arg.starts_with('-') {
            let pb = PathBuf::from(arg);
            if pb.exists() {
                paths.push(pb.display().to_string());
            }
        }
    }

    if paths.is_empty() {
        return None;
    }

    let single_pdf = !convert_flag
        && paths.len() == 1
        && paths[0].to_ascii_lowercase().ends_with(".pdf");

    Some(LaunchPayload {
        mode: if single_pdf {
            "open_pdf".to_string()
        } else {
            "convert".to_string()
        },
        paths,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();

    let startup_args: Vec<String> = std::env::args().collect();
    let initial_launch = parse_cli_args(&startup_args);

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            if let Some(payload) = parse_cli_args(&args) {
                let _ = app.emit("app:launch-files", payload);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::new(initial_launch))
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
            commands::take_launch_payload,
            commands::detect_tools,
            commands::list_formats,
            commands::list_presets,
            commands::list_pipeline_templates,
            commands::plan_conversion,
            commands::inspect_pdf,
            commands::search_pdf_text,
            commands::extract_pdf_text,
            commands::pdf_list_form_fields,
            commands::pdf_fill_form_fields,
            commands::pdf_add_form_field,
            commands::pdf_inspect_page_objects,
            commands::pdf_replace_text,
            commands::pdf_redact_and_replace,
            commands::pdf_merge,
            commands::pdf_reorder_or_extract,
            commands::pdf_rotate,
            commands::pdf_compress,
            commands::pdf_update_metadata,
            commands::pdf_apply_text_overlay,
            commands::pdf_apply_image_overlay,
            commands::pdf_encrypt,
            commands::pdf_decrypt,
            commands::pdf_ocr_searchable,
            commands::pdf_ocr_extract,
            commands::pdf_from_images,
            commands::pdf_export_images,
            commands::expand_conversion_inputs,
            commands::run_batch_convert,
            commands::execute_pipeline,
            commands::get_context_menu_status,
            commands::set_context_menu_enabled,
            commands::run_pdf_benchmark,
            commands::get_cache_stats,
            commands::list_jobs,
            commands::cancel_job,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DocForge");
}
