import { useEffect, useState } from "react";
import PdfEditorView from "./features/pdf-editor/PdfEditorView";
import ConverterView from "./features/converter/ConverterView";
import EnginesView from "./features/settings/EnginesView";

type Tab = "editor" | "converter" | "engines";

export default function App() {
  const [tab, setTab] = useState<Tab>("editor");
  const [dark, setDark] = useState(true);

  useEffect(() => {
    document.documentElement.dataset.theme = dark ? "dark" : "light";
  }, [dark]);

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="brand">
          <span className="logo-dot" />
          <strong>DocForge</strong>
          <span className="badge">MVP v0.1</span>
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
          <button className={tab === "engines" ? "active" : ""} onClick={() => setTab("engines")}>
            Движки и диагностика
          </button>
        </nav>
        <button onClick={() => setDark((v) => !v)}>
          {dark ? "Светлая тема" : "Тёмная тема"}
        </button>
      </header>

      <main className="content">
        {tab === "editor" && <PdfEditorView />}
        {tab === "converter" && <ConverterView />}
        {tab === "engines" && <EnginesView />}
      </main>
    </div>
  );
}
