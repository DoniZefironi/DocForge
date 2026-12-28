import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";

export type FormatId =
  | "pdf"
  | "docx"
  | "doc"
  | "rtf"
  | "odt"
  | "txt"
  | "md"
  | "html"
  | "xlsx"
  | "xls"
  | "ods"
  | "csv"
  | "pptx"
  | "ppt"
  | "odp"
  | "epub"
  | "fb2"
  | "png"
  | "jpg"
  | "webp"
  | "tiff"
  | "bmp"
  | "svg"
  | "ico";

export interface ConversionOptions {
  render_width: number;
  jpeg_quality: number;
  ocr_lang: string;
  enable_ocr: boolean;
}

export interface ConversionPreset {
  id: string;
  name: string;
  description: string;
  options: ConversionOptions;
}

export type FormFieldKind = "text" | "checkbox" | "choice" | "other";

export interface FormFieldInfo {
  name: string;
  kind: FormFieldKind;
  value: string;
}

export interface NewFormFieldSpec {
  page_1based: number;
  name: string;
  kind: FormFieldKind;
  default_value: string;
  x_ratio: number;
  y_ratio: number;
  width_ratio: number;
  height_ratio: number;
}

export interface PageObjectInfo {
  index: number;
  kind: string;
  text: string | null;
  x_ratio: number;
  y_ratio: number;
  width_ratio: number;
  height_ratio: number;
}

export interface RedactReplaceSpec {
  page_1based: number;
  x_ratio: number;
  y_ratio: number;
  width_ratio: number;
  height_ratio: number;
  replacement_text: string;
  font_size: number;
}

export type PipelineStep =
  | { kind: "merge_pdfs" }
  | { kind: "rotate_pages"; delta_degrees: number }
  | { kind: "watermark_text"; text: string; font_size: number }
  | { kind: "ocr_searchable"; lang: string; render_width: number }
  | { kind: "compress_pdf" }
  | { kind: "encrypt_pdf"; user_password: string }
  | { kind: "convert_to"; target_format: FormatId };

export interface PipelineTemplate {
  id: string;
  name: string;
  description: string;
  steps: PipelineStep[];
}

export interface PipelineStepLog {
  step_index: number;
  label: string;
  duration_ms: number;
  details: string;
}

export interface PipelineReport {
  output_path: string;
  final_size_bytes: number;
  steps_log: PipelineStepLog[];
}

export interface ToolInfo {
  kind: "pdfium" | "qpdf" | "libre_office" | "tesseract" | "pandoc";
  display_name: string;
  license: string;
  available: boolean;
  path: string | null;
  install_hint: string;
}

export interface LaunchPayload {
  mode: "open_pdf" | "convert";
  paths: string[];
}

export interface PlannedStep {
  from: FormatId;
  to: FormatId;
  converter: string;
  cost: number;
}

export interface ConversionPlan {
  from: FormatId;
  to: FormatId;
  steps: PlannedStep[];
  total_cost: number;
}

export interface PdfDocumentMeta {
  path: string;
  page_count: number;
  file_size_bytes: number;
  pdf_version: string;
  title: string | null;
  author: string | null;
  subject: string | null;
  keywords: string | null;
}

export interface OpenedPdf {
  doc_id: string;
  meta: PdfDocumentMeta;
}

export interface PageSearchMatch {
  page_1based: number;
  snippet: string;
  occurrences: number;
}

export interface CompressResult {
  before_bytes: number;
  after_bytes: number;
  saved_percent: number;
}

export interface PdfMetadataPatch {
  title?: string;
  author?: string;
  subject?: string;
  keywords?: string;
}

export interface TextOverlaySpec {
  page: number | null;
  text: string;
  x_ratio: number;
  y_ratio: number;
  font_size: number;
}

export interface ImageOverlaySpec {
  page: number | null;
  image_path: string;
  x_ratio: number;
  y_ratio: number;
  width_ratio: number;
}

export type JobStatus =
  | { state: "queued" }
  | { state: "running"; progress: number; stage: string }
  | { state: "succeeded"; output_path: string }
  | { state: "failed"; message: string }
  | { state: "cancelled" };

export interface BatchItemResult {
  job_id: string;
  input_path: string;
  output_path: string | null;
  status: JobStatus;
}

export interface CacheStats {
  entries: number;
  used_bytes: number;
  max_bytes: number;
}

export interface BenchmarkReport {
  doc_id: string;
  meta: PdfDocumentMeta;
  generate_ms: number;
  inspect_ms: number;
  first_render_ms: number | null;
  cached_render_ms: number | null;
  render_note: string;
  cache: CacheStats;
}

export const api = {
  takeLaunchPayload: () => invoke<LaunchPayload | null>("take_launch_payload"),
  onLaunchFiles: (cb: (payload: LaunchPayload) => void): Promise<UnlistenFn> =>
    listen<LaunchPayload>("app:launch-files", (e) => cb(e.payload)),
  getContextMenuStatus: () => invoke<boolean>("get_context_menu_status"),
  setContextMenuEnabled: (enabled: boolean) =>
    invoke<boolean>("set_context_menu_enabled", { enabled }),
  detectTools: () => invoke<ToolInfo[]>("detect_tools"),
  listFormats: () => invoke<FormatId[]>("list_formats"),
  listPresets: () => invoke<ConversionPreset[]>("list_presets"),
  listPipelineTemplates: () => invoke<PipelineTemplate[]>("list_pipeline_templates"),
  planConversion: (from: FormatId, to: FormatId) =>
    invoke<ConversionPlan>("plan_conversion", { from, to }),
  inspectPdf: (path: string) => invoke<OpenedPdf>("inspect_pdf", { path }),
  searchPdfText: (path: string, query: string) =>
    invoke<PageSearchMatch[]>("search_pdf_text", { path, query }),
  pdfListFormFields: (path: string) => invoke<FormFieldInfo[]>("pdf_list_form_fields", { path }),
  pdfFillFormFields: (input: string, output: string, values: Record<string, string>) =>
    invoke<number>("pdf_fill_form_fields", { input, output, values }),
  pdfAddFormField: (input: string, output: string, spec: NewFormFieldSpec) =>
    invoke<void>("pdf_add_form_field", { input, output, spec }),
  pdfInspectPageObjects: (path: string, page1Based: number) =>
    invoke<PageObjectInfo[]>("pdf_inspect_page_objects", { path, page1based: page1Based }),
  pdfReplaceText: (
    input: string,
    output: string,
    page1Based: number | null,
    find: string,
    replace: string
  ) => invoke<number>("pdf_replace_text", { input, output, page1based: page1Based, find, replace }),
  pdfRedactAndReplace: (input: string, output: string, spec: RedactReplaceSpec) =>
    invoke<void>("pdf_redact_and_replace", { input, output, spec }),
  executePipeline: (inputs: string[], output: string, steps: PipelineStep[]) =>
    invoke<PipelineReport>("execute_pipeline", { inputs, output, steps }),
  pdfMerge: (inputs: string[], output: string) =>
    invoke<number>("pdf_merge", { inputs, output }),
  pdfReorderOrExtract: (input: string, output: string, pages: number[]) =>
    invoke<number>("pdf_reorder_or_extract", { input, output, pages }),
  pdfRotate: (input: string, output: string, pages: number[], deltaDegrees: number) =>
    invoke<void>("pdf_rotate", { input, output, pages, deltaDegrees }),
  pdfCompress: (input: string, output: string) =>
    invoke<CompressResult>("pdf_compress", { input, output }),
  pdfUpdateMetadata: (input: string, output: string, patch: PdfMetadataPatch) =>
    invoke<void>("pdf_update_metadata", { input, output, patch }),
  pdfApplyTextOverlay: (input: string, output: string, spec: TextOverlaySpec) =>
    invoke<void>("pdf_apply_text_overlay", { input, output, spec }),
  pdfApplyImageOverlay: (input: string, output: string, spec: ImageOverlaySpec) =>
    invoke<void>("pdf_apply_image_overlay", { input, output, spec }),
  pdfEncrypt: (
    input: string,
    output: string,
    userPassword: string,
    ownerPassword?: string
  ) =>
    invoke<string>("pdf_encrypt", {
      input,
      output,
      userPassword,
      ownerPassword: ownerPassword ?? null,
    }),
  pdfDecrypt: (input: string, output: string, password: string) =>
    invoke<void>("pdf_decrypt", { input, output, password }),
  pdfOcrSearchable: (
    input: string,
    output: string,
    lang: string,
    renderWidth = 2200
  ) =>
    invoke<number>("pdf_ocr_searchable", { input, output, lang, renderWidth }),
  pdfOcrExtract: (
    input: string,
    output: string,
    targetFormat: FormatId,
    lang: string,
    renderWidth = 2200
  ) =>
    invoke<number>("pdf_ocr_extract", {
      input,
      output,
      targetFormat,
      lang,
      renderWidth,
    }),
  pdfFromImages: (inputs: string[], output: string) =>
    invoke<number>("pdf_from_images", { inputs, output }),
  pdfExportImages: (
    input: string,
    outputDir: string,
    targetFormat: FormatId,
    width: number,
    pages?: number[]
  ) =>
    invoke<string[]>("pdf_export_images", {
      input,
      outputDir,
      targetFormat,
      width,
      pages: pages ?? null,
    }),
  expandConversionInputs: (paths: string[]) =>
    invoke<string[]>("expand_conversion_inputs", { paths }),
  runBatchConvert: (
    inputs: string[],
    targetFormat: FormatId,
    outputDir: string,
    options?: ConversionOptions
  ) =>
    invoke<BatchItemResult[]>("run_batch_convert", {
      inputs,
      targetFormat,
      outputDir,
      options: options ?? null,
    }),
  cancelJob: (id: string) => invoke<boolean>("cancel_job", { id }),
  getCacheStats: () => invoke<CacheStats>("get_cache_stats"),
  runPdfBenchmark: (pages: number) =>
    invoke<BenchmarkReport>("run_pdf_benchmark", { pages }),
  pagePreviewUrl: (docId: string, pageIndex0: number, width = 900, rev = 0) =>
    `http://docforge.localhost/page/${docId}/${pageIndex0}/${width}?v=${rev}`,
  onBatchUpdate: (cb: (item: BatchItemResult) => void): Promise<UnlistenFn> =>
    listen<BatchItemResult>("batch:item-update", (e) => cb(e.payload)),
};

export const dialogs = {
  pickPdf: async (): Promise<string | null> => {
    const res = await open({
      multiple: false,
      filters: [{ name: "PDF-документы", extensions: ["pdf"] }],
    });
    return typeof res === "string" ? res : null;
  },
  pickMultiplePdfs: async (): Promise<string[]> => {
    const res = await open({
      multiple: true,
      filters: [{ name: "PDF-документы", extensions: ["pdf"] }],
    });
    if (Array.isArray(res)) return res;
    return typeof res === "string" ? [res] : [];
  },
  pickImage: async (): Promise<string | null> => {
    const res = await open({
      multiple: false,
      filters: [{ name: "Изображения", extensions: ["png", "jpg", "jpeg", "webp", "bmp"] }],
    });
    return typeof res === "string" ? res : null;
  },
  pickConvertibleFiles: async (): Promise<string[]> => {
    const res = await open({
      multiple: true,
      filters: [
        {
          name: "Документы, таблицы, презентации, книги и изображения",
          extensions: [
            "pdf",
            "docx",
            "doc",
            "rtf",
            "odt",
            "txt",
            "md",
            "html",
            "xlsx",
            "xls",
            "ods",
            "csv",
            "pptx",
            "ppt",
            "odp",
            "epub",
            "fb2",
            "png",
            "jpg",
            "jpeg",
            "webp",
            "tiff",
            "bmp",
            "ico",
          ],
        },
      ],
    });
    if (Array.isArray(res)) return res;
    return typeof res === "string" ? [res] : [];
  },
  pickFolder: async (): Promise<string | null> => {
    const res = await open({ directory: true, multiple: false });
    return typeof res === "string" ? res : null;
  },
  savePdf: async (defaultName: string): Promise<string | null> => {
    return save({
      defaultPath: defaultName,
      filters: [{ name: "PDF-документ", extensions: ["pdf"] }],
    });
  },
  saveFile: async (defaultName: string, ext: string): Promise<string | null> => {
    return save({
      defaultPath: defaultName,
      filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
    });
  },
};

export function inferFormatFromPath(path: string): FormatId | null {
  const ext = path.split(".").pop()?.toLowerCase();
  if (!ext) return null;
  if (ext === "jpeg") return "jpg";
  if (ext === "markdown") return "md";
  if (ext === "htm") return "html";
  if (ext === "tif") return "tiff";
  const supported: FormatId[] = [
    "pdf",
    "docx",
    "doc",
    "rtf",
    "odt",
    "txt",
    "md",
    "html",
    "xlsx",
    "xls",
    "ods",
    "csv",
    "pptx",
    "ppt",
    "odp",
    "epub",
    "fb2",
    "png",
    "jpg",
    "webp",
    "tiff",
    "bmp",
    "svg",
    "ico",
  ];
  return supported.includes(ext as FormatId) ? (ext as FormatId) : null;
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} Б`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} КБ`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} МБ`;
}
