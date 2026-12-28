import { useEffect, useState } from "react";
import { api, BenchmarkReport, CacheStats, formatBytes, ToolInfo } from "../../shared/api";

export default function EnginesView() {
  const [tools, setTools] = useState<ToolInfo[]>([]);
  const [cache, setCache] = useState<CacheStats | null>(null);
  const [bench, setBench] = useState<BenchmarkReport | null>(null);
  const [ctxMenuEnabled, setCtxMenuEnabled] = useState(false);
  const [ctxMsg, setCtxMsg] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  const refresh = () => {
    api.detectTools().then(setTools).catch(() => {});
    api.getCacheStats().then(setCache).catch(() => {});
    api.getContextMenuStatus().then(setCtxMenuEnabled).catch(() => {});
  };

  useEffect(() => {
    refresh();
  }, []);

  const toggleContextMenu = async () => {
    setCtxMsg(null);
    try {
      const next = await api.setContextMenuEnabled(!ctxMenuEnabled);
      setCtxMenuEnabled(next);
      setCtxMsg(
        next
          ? "Пункты «Открыть в DocForge» и «Конвертировать через DocForge» добавлены в контекстное меню Windows."
          : "Пункты DocForge удалены из контекстного меню Windows."
      );
    } catch (e) {
      setCtxMsg(`Ошибка: ${String(e)}`);
    }
  };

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
          <h2>Интеграция с Проводником Windows</h2>
          <span className={`pill ${ctxMenuEnabled ? "on" : "off"}`}>
            {ctxMenuEnabled ? "Активна" : "Отключена"}
          </span>
        </div>
        <p className="muted">
          Добавляет пункты «Открыть в DocForge» (для PDF) и «Конвертировать через DocForge» (для всех
          файлов) в контекстное меню текущего пользователя (<code>HKCU\Software\Classes</code>, права
          администратора не требуются).
        </p>
        <button className={ctxMenuEnabled ? "" : "primary"} onClick={toggleContextMenu}>
          {ctxMenuEnabled ? "Удалить из контекстного меню" : "Добавить в контекстное меню Windows"}
        </button>
        {ctxMsg && <div className="alert ok small">{ctxMsg}</div>}
      </section>

      <section className="card">
        <div className="pane-title">
          <h2>Реестр движков (MIT-изоляция)</h2>
          <button onClick={refresh}>Обновить статус</button>
        </div>
        <p className="muted">
          Встроенные библиотеки работают под MIT/Apache-2.0/BSD. Тяжёлые внешние утилиты (LibreOffice,
          Tesseract, Pandoc, qpdf) запускаются как отдельные изолированные процессы.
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
