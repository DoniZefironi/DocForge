use crate::AppState;
use docforge_convert::ConversionPlan;
use docforge_core::{FormatId, JobId, JobSnapshot};
use docforge_pdf::{CacheStats, PdfDocumentMeta, PdfEngine};
use docforge_tools::ToolInfo;
use serde::Serialize;
use std::path::PathBuf;
use std::time::Instant;
use tauri::State;

#[derive(Debug, Serialize)]
pub struct BenchmarkReport {
    pub doc_id: String,
    pub meta: PdfDocumentMeta,
    pub generate_ms: u128,
    pub inspect_ms: u128,
    pub first_render_ms: Option<u128>,
    pub cached_render_ms: Option<u128>,
    pub render_note: String,
    pub cache: CacheStats,
}

#[tauri::command]
pub fn detect_tools(state: State<'_, AppState>) -> Vec<ToolInfo> {
    state.tools.detect_all()
}

#[tauri::command]
pub fn list_formats() -> Vec<FormatId> {
    FormatId::ALL.to_vec()
}

#[tauri::command]
pub fn plan_conversion(
    from: FormatId,
    to: FormatId,
    state: State<'_, AppState>,
) -> Result<ConversionPlan, String> {
    state
        .converter
        .plan(from, to, &state.tools)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn inspect_pdf(path: String, state: State<'_, AppState>) -> Result<(String, PdfDocumentMeta), String> {
    let pb = PathBuf::from(&path);
    let meta = state.pdf.inspect(&pb).map_err(|e| e.to_string())?;
    let doc_id = state.register_doc(pb);
    Ok((doc_id, meta))
}

#[tauri::command]
pub fn run_pdf_benchmark(
    pages: u32,
    state: State<'_, AppState>,
) -> Result<BenchmarkReport, String> {
    let clamped_pages = pages.clamp(1, 2000);
    let bench_path = std::env::temp_dir().join(format!("docforge_bench_{clamped_pages}.pdf"));

    let t_gen = Instant::now();
    PdfEngine::generate_benchmark_pdf(&bench_path, clamped_pages).map_err(|e| e.to_string())?;
    let generate_ms = t_gen.elapsed().as_millis();

    let t_insp = Instant::now();
    let meta = state.pdf.inspect(&bench_path).map_err(|e| e.to_string())?;
    let inspect_ms = t_insp.elapsed().as_millis();

    let doc_id = state.register_doc(bench_path.clone());

    let t_r1 = Instant::now();
    let (first_render_ms, cached_render_ms, render_note) =
        match state.pdf.render_page_png(&bench_path, 0, 800) {
            Ok(_) => {
                let first_ms = t_r1.elapsed().as_millis();
                let t_r2 = Instant::now();
                let _ = state.pdf.render_page_png(&bench_path, 0, 800);
                let second_ms = t_r2.elapsed().as_millis();
                (
                    Some(first_ms),
                    Some(second_ms),
                    "PDFium успешно отрендерил страницу 1 и сохранил в LRU-кэш.".to_string(),
                )
            }
            Err(err) => (None, None, err.to_string()),
        };

    Ok(BenchmarkReport {
        doc_id,
        meta,
        generate_ms,
        inspect_ms,
        first_render_ms,
        cached_render_ms,
        render_note,
        cache: state.pdf.cache_stats(),
    })
}

#[tauri::command]
pub fn get_cache_stats(state: State<'_, AppState>) -> CacheStats {
    state.pdf.cache_stats()
}

#[tauri::command]
pub async fn list_jobs(state: State<'_, AppState>) -> Result<Vec<JobSnapshot>, String> {
    Ok(state.jobs.list().await)
}

#[tauri::command]
pub async fn cancel_job(id: JobId, state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.jobs.cancel_job(id).await)
}
