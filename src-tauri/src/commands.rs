use crate::{AppState, LaunchPayload};
use docforge_convert::{
    expand_input_paths, ocr_pdf_to_searchable_pdf, ocr_pdf_to_text_or_docx, run_batch_conversion,
    run_pipeline, BatchItemResult, ConversionPlan, PipelineReport, PipelineStep, PipelineTemplate,
};
use docforge_core::{ConversionOptions, ConversionPreset, FormatId, JobId, JobSnapshot};
use docforge_pdf::{
    add_form_field, apply_image_overlay, apply_text_overlay, compress_pdf, decrypt_pdf,
    encrypt_pdf, fill_form_fields, images_to_pdf, list_form_fields, merge_pdfs,
    redact_and_replace_box, reorder_or_extract_pages, replace_pdf_text, rotate_pages,
    update_metadata, CacheStats, CompressResult, FormFieldInfo, ImageOverlaySpec, NewFormFieldSpec,
    PageObjectInfo, PageSearchMatch, PdfDocumentMeta, PdfEngine, PdfMetadataPatch,
    RedactReplaceSpec, TextOverlaySpec,
};
use docforge_tools::{
    is_context_menu_registered, register_context_menu, unregister_context_menu, ToolInfo,
};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;
use tauri::{AppHandle, Emitter, State};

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

#[derive(Debug, Serialize)]
pub struct OpenedPdf {
    pub doc_id: String,
    pub meta: PdfDocumentMeta,
}

#[tauri::command]
pub fn take_launch_payload(state: State<'_, AppState>) -> Option<LaunchPayload> {
    state
        .pending_launch
        .lock()
        .expect("pending_launch lock poisoned")
        .take()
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
pub fn list_presets() -> Vec<ConversionPreset> {
    ConversionPreset::builtins()
}

#[tauri::command]
pub fn list_pipeline_templates() -> Vec<PipelineTemplate> {
    PipelineTemplate::builtins()
}

#[tauri::command]
pub fn pdf_list_form_fields(path: String) -> Result<Vec<FormFieldInfo>, String> {
    list_form_fields(&PathBuf::from(path)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pdf_fill_form_fields(
    input: String,
    output: String,
    values: HashMap<String, String>,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let out_pb = PathBuf::from(&output);
    let updated =
        fill_form_fields(&PathBuf::from(input), &out_pb, &values).map_err(|e| e.to_string())?;
    state.pdf.invalidate_cache(&out_pb);
    Ok(updated)
}

#[tauri::command]
pub fn pdf_add_form_field(
    input: String,
    output: String,
    spec: NewFormFieldSpec,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let out_pb = PathBuf::from(&output);
    add_form_field(&PathBuf::from(input), &out_pb, &spec).map_err(|e| e.to_string())?;
    state.pdf.invalidate_cache(&out_pb);
    Ok(())
}

#[tauri::command]
pub fn pdf_inspect_page_objects(
    path: String,
    page_1based: u32,
    state: State<'_, AppState>,
) -> Result<Vec<PageObjectInfo>, String> {
    state
        .pdf
        .inspect_page_objects(&PathBuf::from(path), page_1based)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pdf_replace_text(
    input: String,
    output: String,
    page_1based: Option<u32>,
    find: String,
    replace: String,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let out_pb = PathBuf::from(&output);
    let count = replace_pdf_text(&PathBuf::from(input), &out_pb, page_1based, &find, &replace)
        .map_err(|e| e.to_string())?;
    state.pdf.invalidate_cache(&out_pb);
    Ok(count)
}

#[tauri::command]
pub fn pdf_redact_and_replace(
    input: String,
    output: String,
    spec: RedactReplaceSpec,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let out_pb = PathBuf::from(&output);
    redact_and_replace_box(&PathBuf::from(input), &out_pb, &spec).map_err(|e| e.to_string())?;
    state.pdf.invalidate_cache(&out_pb);
    Ok(())
}

#[tauri::command]
pub async fn execute_pipeline(
    inputs: Vec<String>,
    output: String,
    steps: Vec<PipelineStep>,
    state: State<'_, AppState>,
) -> Result<PipelineReport, String> {
    let paths: Vec<PathBuf> = inputs.into_iter().map(PathBuf::from).collect();
    run_pipeline(
        &paths,
        &PathBuf::from(output),
        &steps,
        &state.converter,
        &state.tools,
        tokio_util::sync::CancellationToken::new(),
    )
    .await
    .map_err(|e| e.to_string())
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
pub fn inspect_pdf(path: String, state: State<'_, AppState>) -> Result<OpenedPdf, String> {
    let pb = PathBuf::from(&path);
    let meta = state.pdf.inspect(&pb).map_err(|e| e.to_string())?;
    let doc_id = state.register_doc(pb);
    Ok(OpenedPdf { doc_id, meta })
}

#[tauri::command]
pub fn search_pdf_text(
    path: String,
    query: String,
    state: State<'_, AppState>,
) -> Result<Vec<PageSearchMatch>, String> {
    state
        .pdf
        .search_text(&PathBuf::from(path), &query)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn extract_pdf_text(path: String, state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state
        .pdf
        .extract_all_text(&PathBuf::from(path))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pdf_merge(inputs: Vec<String>, output: String) -> Result<u32, String> {
    let paths: Vec<PathBuf> = inputs.into_iter().map(PathBuf::from).collect();
    merge_pdfs(&paths, &PathBuf::from(output)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pdf_reorder_or_extract(
    input: String,
    output: String,
    pages: Vec<u32>,
    state: State<'_, AppState>,
) -> Result<u32, String> {
    let out_pb = PathBuf::from(&output);
    let count = reorder_or_extract_pages(&PathBuf::from(input), &out_pb, &pages)
        .map_err(|e| e.to_string())?;
    state.pdf.invalidate_cache(&out_pb);
    Ok(count)
}

#[tauri::command]
pub fn pdf_rotate(
    input: String,
    output: String,
    pages: Vec<u32>,
    delta_degrees: i32,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let out_pb = PathBuf::from(&output);
    rotate_pages(&PathBuf::from(input), &out_pb, &pages, delta_degrees)
        .map_err(|e| e.to_string())?;
    state.pdf.invalidate_cache(&out_pb);
    Ok(())
}

#[tauri::command]
pub fn pdf_compress(
    input: String,
    output: String,
    state: State<'_, AppState>,
) -> Result<CompressResult, String> {
    let out_pb = PathBuf::from(&output);
    let res = compress_pdf(&PathBuf::from(input), &out_pb).map_err(|e| e.to_string())?;
    state.pdf.invalidate_cache(&out_pb);
    Ok(res)
}

#[tauri::command]
pub fn pdf_update_metadata(
    input: String,
    output: String,
    patch: PdfMetadataPatch,
) -> Result<(), String> {
    update_metadata(&PathBuf::from(input), &PathBuf::from(output), &patch)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pdf_apply_text_overlay(
    input: String,
    output: String,
    spec: TextOverlaySpec,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let out_pb = PathBuf::from(&output);
    apply_text_overlay(&PathBuf::from(input), &out_pb, &spec).map_err(|e| e.to_string())?;
    state.pdf.invalidate_cache(&out_pb);
    Ok(())
}

#[tauri::command]
pub fn pdf_apply_image_overlay(
    input: String,
    output: String,
    spec: ImageOverlaySpec,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let out_pb = PathBuf::from(&output);
    apply_image_overlay(&PathBuf::from(input), &out_pb, &spec).map_err(|e| e.to_string())?;
    state.pdf.invalidate_cache(&out_pb);
    Ok(())
}

#[tauri::command]
pub async fn pdf_encrypt(
    input: String,
    output: String,
    user_password: String,
    owner_password: Option<String>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let out_pb = PathBuf::from(&output);
    let scheme = encrypt_pdf(
        &PathBuf::from(input),
        &out_pb,
        &user_password,
        owner_password.as_deref(),
        &state.tools,
    )
    .await
    .map_err(|e| e.to_string())?;
    state.pdf.invalidate_cache(&out_pb);
    Ok(scheme)
}

#[tauri::command]
pub async fn pdf_decrypt(
    input: String,
    output: String,
    password: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let out_pb = PathBuf::from(&output);
    decrypt_pdf(&PathBuf::from(input), &out_pb, &password, &state.tools)
        .await
        .map_err(|e| e.to_string())?;
    state.pdf.invalidate_cache(&out_pb);
    Ok(())
}

#[tauri::command]
pub fn get_context_menu_status() -> bool {
    is_context_menu_registered()
}

#[tauri::command]
pub fn set_context_menu_enabled(enabled: bool) -> Result<bool, String> {
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        register_context_menu(&exe).map_err(|e| e.to_string())?;
    } else {
        unregister_context_menu().map_err(|e| e.to_string())?;
    }
    Ok(is_context_menu_registered())
}

#[tauri::command]
pub fn pdf_from_images(inputs: Vec<String>, output: String) -> Result<u32, String> {
    let paths: Vec<PathBuf> = inputs.into_iter().map(PathBuf::from).collect();
    images_to_pdf(&paths, &PathBuf::from(output)).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pdf_export_images(
    input: String,
    output_dir: String,
    target_format: FormatId,
    width: u32,
    pages: Option<Vec<u32>>,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let produced = state
        .pdf
        .export_pages_to_images(
            &PathBuf::from(input),
            &PathBuf::from(output_dir),
            target_format,
            width,
            pages.as_deref(),
        )
        .map_err(|e| e.to_string())?;
    Ok(produced
        .into_iter()
        .map(|p| p.display().to_string())
        .collect())
}

#[tauri::command]
pub fn expand_conversion_inputs(paths: Vec<String>) -> Vec<String> {
    let pbs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    expand_input_paths(&pbs)
        .into_iter()
        .map(|p| p.display().to_string())
        .collect()
}

#[tauri::command]
pub async fn pdf_ocr_searchable(
    input: String,
    output: String,
    lang: String,
    render_width: Option<u32>,
    state: State<'_, AppState>,
) -> Result<u32, String> {
    let out_pb = PathBuf::from(&output);
    let pages = ocr_pdf_to_searchable_pdf(
        &PathBuf::from(input),
        &out_pb,
        &lang,
        render_width.unwrap_or(2200),
        &state.tools,
        tokio_util::sync::CancellationToken::new(),
    )
    .await
    .map_err(|e| e.to_string())?;
    state.pdf.invalidate_cache(&out_pb);
    Ok(pages)
}

#[tauri::command]
pub async fn pdf_ocr_extract(
    input: String,
    output: String,
    target_format: FormatId,
    lang: String,
    render_width: Option<u32>,
    state: State<'_, AppState>,
) -> Result<u32, String> {
    ocr_pdf_to_text_or_docx(
        &PathBuf::from(input),
        &PathBuf::from(output),
        target_format,
        &lang,
        render_width.unwrap_or(2200),
        &state.tools,
        tokio_util::sync::CancellationToken::new(),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn run_batch_convert(
    app: AppHandle,
    inputs: Vec<String>,
    target_format: FormatId,
    output_dir: String,
    options: Option<ConversionOptions>,
    state: State<'_, AppState>,
) -> Result<Vec<BatchItemResult>, String> {
    let paths: Vec<PathBuf> = inputs.into_iter().map(PathBuf::from).collect();
    run_batch_conversion(
        state.converter.clone(),
        state.tools.clone(),
        state.jobs.clone(),
        paths,
        target_format,
        PathBuf::from(output_dir),
        options.unwrap_or_default(),
        4,
        move |item| {
            let _ = app.emit("batch:item-update", item);
        },
    )
    .await
    .map_err(|e| e.to_string())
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
