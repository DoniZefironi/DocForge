import { useEffect, useState } from "react";
import { api, BenchmarkReport, ConversionPlan, FormatId, ToolInfo } from "./shared/api";

type Tab = "pdf" | "converter" | "engines";

export default function App() {
  const [tab, setTab] = useState<Tab>("pdf");
  const [dark, setDark] = useState(true);
  const [tools, setTools] = useState<ToolInfo[]>([]);
  const [formats, setFormats] = useState<FormatId[]>([]);
  const [fromFmt, setFromFmt] = useState<FormatId>("png");
  const [toFmt, setToFmt] = useState<FormatId>("webp");
  const [plan, setPlan] = useState<ConversionPlan | null>(null);
  const [planError, setPlanError] = useState<string | null>(null);
  const [bench, setBench] = useState<BenchmarkReport | null>(null);
  const [benchLoading, setBenchLoading] = useState(false);
  const [benchError, setBenchError] = useState<string | null>(null);

  useEffect(() => {
    document.documentElement.dataset.theme = dark ? "dark" : "light";
  }, [dark]);

  useEffect(() => {
    api.detectTools().then(setTools).catch(() => {});
    api.listFormats().then(setFormats).catch(() => {});
  }, []);

  useEffect(() => {
    setPlan(null);
    setPlanError(null);
    api
      .planConversion(fromFmt, toFmt)
      .then(setPlan)
      .catch((err) => setPlanError(String(err)));
  }, [fromFmt, toFmt]);

  const handleBenchmark = async (pages: number) => {
    setBenchLoading(true);
    setBenchError(null);
    try {
      const result = await api.runPdfBenchmark(pages);
      setBench(result);
    } catch (err) {
      setBenchError(String(err));
    } finally {
      setBenchLoading(false);
    }
  };

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="brand">
          <span className="logo-dot" />
          <strong>DocForge</strong>
          <span className="badge">Stage 0 PoC</span>
        </div>
        <nav className="tabs">
          <button className={tab === "pdf" ? "active" : ""} onClick={() => setTab("pdf")}>
            PDF-движок (PoC)
          </button>
          <button className={tab === "converter" ? "active" : ""} onClick={() => setTab("converter")}>
            Граф конвертации
          </button>
          <button className={tab === "engines" ? "active" : ""} onClick={() => setTab("engines")}>
            Внешние движки
          </button>
        </nav>
        <button className="theme-btn" onClick={() => setDark((v) => !v)}>
          {dark ? "Светлая тема" : "Тёмная тема"}
        </button>
      </header>

      <main className="content">
        {tab === "pdf" && (
          <section className="card">
            <h2>Проверка PDF-ядра на 500 страницах</h2>
            <p className="muted">
              Генерирует многостраничный PDF в памяти/temp, замеряет скорость чтения структуры и рендера через
              PDFium + LRU-кэш + протокол <code>docforge://</code>.
            </p>
            <div className="actions">
              <button disabled={benchLoading} onClick={() => handleBenchmark(500)}>
                {benchLoading ? "Выполняется..." : "Запустить тест на 500 страниц"}
              </button>
            </div>
            {benchError && <div className="alert error">{benchError}</div>}
            {bench && (
              <div className="bench-grid">
                <div className="stat">
                  <span>Страниц</span>
                  <strong>{bench.meta.page_count}</strong>
                </div>
                <div className="stat">
                  <span>Чтение структуры</span>
                  <strong>{bench.inspect_ms} мс</strong>
                </div>
                <div className="stat">
                  <span>Первый рендер</span>
                  <strong>{bench.first_render_ms !== null ? `${bench.first_render_ms} мс` : "—"}</strong>
                </div>
                <div className="stat">
                  <span>Из LRU-кэша</span>
                  <strong>{bench.cached_render_ms !== null ? `${bench.cached_render_ms} мс` : "—"}</strong>
                </div>
                <div className="note full">{bench.render_note}</div>
                {bench.first_render_ms !== null && (
                  <div className="preview full">
                    <img src={api.pagePreviewUrl(bench.doc_id, 0, 640)} alt="PDF Page 1 Preview" />
                  </div>
                )}
              </div>
            )}
          </section>
        )}

        {tab === "converter" && (
          <section className="card">
            <h2>Маршрутизатор форматов (ConverterGraph)</h2>
            <p className="muted">
              Проверьте, как планировщик строит прямой или многошаговый маршрут конвертации с учётом
              подключённых движков.
            </p>
            <div className="row">
              <label>
                Из формата
                <select value={fromFmt} onChange={(e) => setFromFmt(e.target.value as FormatId)}>
                  {formats.map((f) => (
                    <option key={f} value={f}>
                      {f.toUpperCase()}
                    </option>
                  ))}
                </select>
              </label>
              <span className="arrow">→</span>
              <label>
                В формат
                <select value={toFmt} onChange={(e) => setToFmt(e.target.value as FormatId)}>
                  {formats.map((f) => (
                    <option key={f} value={f}>
                      {f.toUpperCase()}
                    </option>
                  ))}
                </select>
              </label>
            </div>
            {plan && (
              <div className="alert ok">
                <strong>Маршрут найден (вес {plan.total_cost}):</strong>
                <ol>
                  {plan.steps.map((s, idx) => (
                    <li key={idx}>
                      <code>{s.from.toUpperCase()}</code> → <code>{s.to.toUpperCase()}</code> через{" "}
                      <code>{s.converter}</code> (вес {s.cost})
                    </li>
                  ))}
                </ol>
              </div>
            )}
            {planError && <div className="alert warn">{planError}</div>}
          </section>
        )}

        {tab === "engines" && (
          <section className="card">
            <h2>Реестр движков (MIT-изоляция)</h2>
            <p className="muted">
              Внешние утилиты запускаются как изолированные процессы без нарушения лицензии MIT.
            </p>
            <div className="tool-list">
              {tools.map((tool) => (
                <div key={tool.kind} className="tool-item">
                  <div>
                    <strong>{tool.display_name}</strong>
                    <div className="muted small">Лицензия: {tool.license}</div>
                    <div className="muted small">
                      {tool.path ? `Путь: ${tool.path}` : tool.install_hint}
                    </div>
                  </div>
                  <span className={`pill ${tool.available ? "on" : "off"}`}>
                    {tool.available ? "Найден" : "Не установлен"}
                  </span>
                </div>
              ))}
            </div>
          </section>
        )}
      </main>
    </div>
  );
}
