import { useEffect, useState } from "react";
import {
  api,
  BatchItemResult,
  ConversionPlan,
  dialogs,
  FormatId,
  inferFormatFromPath,
} from "../../shared/api";

interface ConverterViewProps {
  incomingBatch: { paths: string[]; seq: number } | null;
}

export default function ConverterView({ incomingBatch }: ConverterViewProps) {
  const [formats, setFormats] = useState<FormatId[]>([]);
  const [files, setFiles] = useState<string[]>([]);
  const [targetFormat, setTargetFormat] = useState<FormatId>("docx");
  const [outputDir, setOutputDir] = useState<string>("");
  const [plan, setPlan] = useState<ConversionPlan | null>(null);
  const [planError, setPlanError] = useState<string | null>(null);
  const [results, setResults] = useState<Record<string, BatchItemResult>>({});
  const [running, setRunning] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.listFormats().then(setFormats).catch(() => {});
    let unlisten: (() => void) | undefined;
    api
      .onBatchUpdate((item) => {
        setResults((prev) => ({ ...prev, [item.input_path]: item }));
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  useEffect(() => {
    if (incomingBatch && incomingBatch.paths.length > 0) {
      addPaths(incomingBatch.paths);
    }
  }, [incomingBatch]);

  const firstFormat = files.length > 0 ? inferFormatFromPath(files[0]) : "pdf";

  useEffect(() => {
    setPlan(null);
    setPlanError(null);
    if (!firstFormat) return;
    api
      .planConversion(firstFormat, targetFormat)
      .then(setPlan)
      .catch((e) => setPlanError(String(e)));
  }, [firstFormat, targetFormat]);

  const addPaths = async (rawPaths: string[]) => {
    if (rawPaths.length === 0) return;
    const expanded = await api.expandConversionInputs(rawPaths);
    setFiles((prev) => Array.from(new Set([...prev, ...expanded])));
  };

  const handleAddFiles = async () => {
    const picked = await dialogs.pickConvertibleFiles();
    await addPaths(picked);
  };

  const handleAddFolder = async () => {
    const folder = await dialogs.pickFolder();
    if (folder) await addPaths([folder]);
  };

  const handlePickOutput = async () => {
    const folder = await dialogs.pickFolder();
    if (folder) setOutputDir(folder);
  };

  const handleStartBatch = async () => {
    if (files.length === 0) return;
    let out = outputDir;
    if (!out) {
      const picked = await dialogs.pickFolder();
      if (!picked) return;
      out = picked;
      setOutputDir(picked);
    }

    setRunning(true);
    setError(null);
    setNotice(null);
    setResults({});
    try {
      const finalItems = await api.runBatchConvert(files, targetFormat, out);
      const map: Record<string, BatchItemResult> = {};
      for (const item of finalItems) map[item.input_path] = item;
      setResults(map);
      const okCount = finalItems.filter((i) => i.status.state === "succeeded").length;
      setNotice(`Готово: успешно сконвертировано ${okCount} из ${finalItems.length} файлов → ${out}`);
    } catch (e) {
      setError(String(e));
    } finally {
      setRunning(false);
    }
  };

  const handleImagesToSinglePdf = async () => {
    const imageExts = new Set(["png", "jpg", "webp", "bmp", "tiff"]);
    const images = files.filter((f) => {
      const fmt = inferFormatFromPath(f);
      return fmt !== null && imageExts.has(fmt);
    });
    if (images.length === 0) {
      setError("Добавьте в список хотя бы одно изображение (PNG/JPG/WEBP/BMP/TIFF).");
      return;
    }
    const out = await dialogs.savePdf("images_bundle.pdf");
    if (!out) return;
    setRunning(true);
    setError(null);
    try {
      const pages = await api.pdfFromImages(images, out);
      setNotice(`Собран единый PDF (${pages} стр.) → ${out}`);
    } catch (e) {
      setError(String(e));
    } finally {
      setRunning(false);
    }
  };

  const renderStatus = (item?: BatchItemResult) => {
    if (!item) return <span className="pill">Готов к запуску</span>;
    switch (item.status.state) {
      case "queued":
        return <span className="pill">В очереди</span>;
      case "running":
        return <span className="pill off">{item.status.stage}</span>;
      case "succeeded":
        return <span className="pill on">Готово</span>;
      case "cancelled":
        return <span className="pill">Отменено</span>;
      case "failed":
        return (
          <span className="pill err" title={item.status.message}>
            Ошибка
          </span>
        );
    }
  };

  return (
    <div className="stack">
      <section className="card">
        <h2>Пакетный конвертер форматов</h2>
        <p className="muted">
          Добавьте отдельные файлы или целую папку. Планировщик <code>ConverterGraph</code> автоматически
          подберёт прямой или многошаговый маршрут конвертации.
        </p>

        <div className="row wrap">
          <button className="primary" onClick={handleAddFiles} disabled={running}>
            + Добавить файлы
          </button>
          <button onClick={handleAddFolder} disabled={running}>
            + Добавить папку
          </button>
          <button onClick={() => { setFiles([]); setResults({}); }} disabled={running || files.length === 0}>
            Очистить список
          </button>

          <label>
            Целевой формат
            <select
              value={targetFormat}
              onChange={(e) => setTargetFormat(e.target.value as FormatId)}
              disabled={running}
            >
              {formats.map((f) => (
                <option key={f} value={f}>
                  {f.toUpperCase()}
                </option>
              ))}
            </select>
          </label>

          <button onClick={handlePickOutput} disabled={running}>
            Папка вывода: {outputDir ? outputDir.split("\\").pop() : "Выбрать…"}
          </button>
        </div>

        {plan && firstFormat && (
          <div className="alert ok small">
            <strong>
              Маршрут ({firstFormat.toUpperCase()} → {targetFormat.toUpperCase()}, вес {plan.total_cost}):
            </strong>{" "}
            {plan.steps
              .map((s) => `${s.from.toUpperCase()} → ${s.to.toUpperCase()} (${s.converter})`)
              .join("  ⇒  ")}
          </div>
        )}
        {planError && <div className="alert warn small">{planError}</div>}
        {notice && <div className="alert ok">{notice}</div>}
        {error && <div className="alert error">{error}</div>}

        <div className="actions row">
          <button className="primary" onClick={handleStartBatch} disabled={running || files.length === 0}>
            {running ? "Конвертация…" : `Конвертировать (${files.length})`}
          </button>
          <button onClick={handleImagesToSinglePdf} disabled={running || files.length === 0}>
            Собрать картинки в один PDF…
          </button>
        </div>
      </section>

      <section className="card">
        <strong>Очередь файлов ({files.length})</strong>
        {files.length === 0 ? (
          <p className="muted small">Список пуст — нажмите «+ Добавить файлы» или «+ Добавить папку».</p>
        ) : (
          <div className="tool-list">
            {files.map((path) => {
              const item = results[path];
              return (
                <div key={path} className="tool-item">
                  <div className="file-meta">
                    <strong>{path.split("\\").pop()}</strong>
                    <div className="small muted">{path}</div>
                    {item?.status.state === "failed" && (
                      <div className="small err-text">{item.status.message}</div>
                    )}
                    {item?.status.state === "succeeded" && (
                      <div className="small ok-text">→ {item.status.output_path}</div>
                    )}
                  </div>
                  <div className="row compact">
                    {renderStatus(item)}
                    {item?.status.state === "running" && (
                      <button onClick={() => api.cancelJob(item.job_id)}>Отмена</button>
                    )}
                    {!running && (
                      <button onClick={() => setFiles((prev) => prev.filter((p) => p !== path))}>
                        ✕
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
}
