import { useEffect, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import PdfEditorView from "./features/pdf-editor/PdfEditorView";
import ConverterView from "./features/converter/ConverterView";
import PipelineView from "./features/pipeline/PipelineView";
import EnginesView from "./features/settings/EnginesView";
import { api, LaunchPayload } from "./shared/api";

type Tab = "editor" | "converter" | "pipeline" | "engines";

export default function App() {
  const [tab, setTab] = useState<Tab>("editor");
  const [dark, setDark] = useState(true);
  const [dragOver, setDragOver] = useState(false);
  const [incomingPdf, setIncomingPdf] = useState<{ path: string; seq: number } | null>(null);
  const [incomingBatch, setIncomingBatch] = useState<{ paths: string[]; seq: number } | null>(null);

  useEffect(() => {
    document.documentElement.dataset.theme = dark ? "dark" : "light";
  }, [dark]);

  const applyLaunchPayload = (payload: LaunchPayload) => {
    if (payload.mode === "open_pdf" && payload.paths[0]) {
      setTab("editor");
      setIncomingPdf({ path: payload.paths[0], seq: Date.now() });
    } else if (payload.paths.length > 0) {
      setTab("converter");
      setIncomingBatch({ paths: payload.paths, seq: Date.now() });
    }
  };

  useEffect(() => {
    api
      .takeLaunchPayload()
      .then((payload) => {
        if (payload) applyLaunchPayload(payload);
      })
      .catch(() => {});

    let unlistenLaunch: (() => void) | undefined;
    api
      .onLaunchFiles(applyLaunchPayload)
      .then((fn) => {
        unlistenLaunch = fn;
      })
      .catch(() => {});

    let unlistenDrop: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === "enter" || event.payload.type === "over") {
          setDragOver(true);
        } else if (event.payload.type === "leave") {
          setDragOver(false);
        } else if (event.payload.type === "drop") {
          setDragOver(false);
          const paths = event.payload.paths;
          if (!paths || paths.length === 0) return;

          if (paths.length === 1 && paths[0].toLowerCase().endsWith(".pdf") && tab !== "converter") {
            setTab("editor");
            setIncomingPdf({ path: paths[0], seq: Date.now() });
          } else {
            setTab("converter");
            setIncomingBatch({ paths, seq: Date.now() });
          }
        }
      })
      .then((fn) => {
        unlistenDrop = fn;
      })
      .catch(() => {});

    return () => {
      if (unlistenLaunch) unlistenLaunch();
      if (unlistenDrop) unlistenDrop();
    };
  }, [tab]);

  return (
    <div className="app-shell">
      {dragOver && (
        <div className="drop-overlay">
          <div className="drop-card">
            <strong>Отпустите файлы или папку</strong>
            <span className="muted small">
              Один PDF откроется в редакторе, несколько файлов или папка добавятся в пакетный конвертер
            </span>
          </div>
        </div>
      )}

      <header className="topbar">
        <div className="brand">
          <span className="logo-dot" />
          <strong>DocForge</strong>
          <span className="badge">v0.3</span>
        </div>
        <nav className="tabs">
          <button className={tab === "editor" ? "active" : ""} onClick={() => setTab("editor")}>
            PDF-редактор
          </button>
          <button
            className={tab === "converter" ? "active" : ""}
            onClick={() => setTab("converter")}
          >
            Пакетный конвертер
          </button>
          <button className={tab === "pipeline" ? "active" : ""} onClick={() => setTab("pipeline")}>
            Конвейеры
          </button>
          <button className={tab === "engines" ? "active" : ""} onClick={() => setTab("engines")}>
            Движки и настройки
          </button>
        </nav>
        <button onClick={() => setDark((v) => !v)}>
          {dark ? "Светлая тема" : "Тёмная тема"}
        </button>
      </header>

      <main className="content">
        <div style={{ display: tab === "editor" ? "block" : "none" }}>
          <PdfEditorView incomingPdf={incomingPdf} />
        </div>
        <div style={{ display: tab === "converter" ? "block" : "none" }}>
          <ConverterView incomingBatch={incomingBatch} />
        </div>
        <div style={{ display: tab === "pipeline" ? "block" : "none" }}>
          <PipelineView />
        </div>
        {tab === "engines" && <EnginesView />}
      </main>
    </div>
  );
}
