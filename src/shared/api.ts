import { invoke } from "@tauri-apps/api/core";

export type FormatId =
  | "pdf"
  | "docx"
  | "doc"
  | "rtf"
  | "odt"
  | "txt"
  | "md"
  | "html"
  | "png"
  | "jpg"
  | "webp"
  | "tiff"
  | "bmp"
  | "svg"
  | "ico";

export interface ToolInfo {
  kind: "pdfium" | "libre_office" | "tesseract" | "pandoc";
  display_name: string;
  license: string;
  available: boolean;
  path: string | null;
  install_hint: string;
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
  detectTools: () => invoke<ToolInfo[]>("detect_tools"),
  listFormats: () => invoke<FormatId[]>("list_formats"),
  planConversion: (from: FormatId, to: FormatId) =>
    invoke<ConversionPlan>("plan_conversion", { from, to }),
  runPdfBenchmark: (pages: number) =>
    invoke<BenchmarkReport>("run_pdf_benchmark", { pages }),
  pagePreviewUrl: (docId: string, pageIndex: number, width = 800) =>
    `http://docforge.localhost/page/${docId}/${pageIndex}/${width}`,
};
