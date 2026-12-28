import { useEffect, useState } from "react";
import { api, BenchmarkReport, CacheStats, formatBytes, ToolInfo } from "../../shared/api";

export default function EnginesView() {
  const [tools, setTools] = useState<ToolInfo[]>([]);
  const [cache, setCache] = useState<CacheStats | null>(null);
  const [bench, setBench] = useState<BenchmarkReport | null>(null);
  const [loading, setLoading] = useState(false);

  const refresh = () => {
    api.detectTools().then(setTools).catch(() => {});
    api.getCacheStats().then(setCache).catch(() => {});
  };

  useEffect(() => {
    refresh();
  }, []);

  const runBench = async () => {
    setLoading(true);
    try {
      const res = await api.runPdfBenchmark(500);
      setBench(res);
      setCache(res.cache);
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="stack">
      <section className="card">
        <div className="pane-title">
          <h2>Реестр движков (MIT-изоляция)</h2>
          <button onClick={refresh}>Обновить статус</button>
        </div>
        <p className="muted">
          Встроенные библиотеки работают под MIT/Apache-2.0/BSD. Тяжёлые внешние утилиты (LibreOffice,
          Tesseract, Pandoc) запускаются как отдельные изолированные процессы.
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

      <section className="card">
        <h2>Диагностика памяти и тест 500-страничного PDF</h2>
        {cache && (
          <p className="muted small">
            LRU-кэш страниц: {cache.entries} стр. · {formatBytes(cache.used_bytes)} /{" "}
            {formatBytes(cache.max_bytes)}
          </p>
        )}
        <button className="primary" onClick={runBench} disabled={loading}>
          {loading ? "Тестирование…" : "Запустить бенчмарк (500 страниц)"}
        </button>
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
              <strong>{bench.first_render_ms ?? "—"} мс</strong>
            </div>
            <div className="stat">
              <span>Из LRU-кэша</span>
              <strong>{bench.cached_render_ms ?? "—"} мс</strong>
            </div>
          </div>
        )}
      </section>
    </div>
  );
}
