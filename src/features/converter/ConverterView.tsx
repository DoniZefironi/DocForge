import { useEffect, useState } from "react";
import {
  api,
  BatchItemResult,
  ConversionOptions,
  ConversionPlan,
  ConversionPreset,
  dialogs,
  FormatId,
  inferFormatFromPath,
} from "../../shared/api";

interface ConverterViewProps {
  incomingBatch: { paths: string[]; seq: number } | null;
}

const CUSTOM_PRESETS_KEY = "docforge_custom_presets_v1";

const FORMAT_GROUPS: { label: string; items: FormatId[] }[] = [
  { label: "Документы", items: ["pdf", "docx", "doc", "rtf", "odt"] },
  { label: "Текст и разметка", items: ["txt", "md", "html"] },
  { label: "Таблицы", items: ["xlsx", "xls", "ods", "csv"] },
  { label: "Презентации", items: ["pptx", "ppt", "odp"] },
  { label: "Электронные книги", items: ["epub", "fb2"] },
  { label: "Изображения", items: ["png", "jpg", "webp", "tiff", "bmp", "ico"] },
];

export default function ConverterView({ incomingBatch }: ConverterViewProps) {
  const [presets, setPresets] = useState<ConversionPreset[]>([]);
  const [selectedPresetId, setSelectedPresetId] = useState("balanced");
  const [options, setOptions] = useState<ConversionOptions>({
    render_width: 1600,
    jpeg_quality: 85,
    ocr_lang: "rus+eng",
    enable_ocr: false,
  });
  const [newPresetName, setNewPresetName] = useState("");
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
    api
      .listPresets()
      .then((builtins) => {
        let custom: ConversionPreset[] = [];
        try {
          const raw = localStorage.getItem(CUSTOM_PRESETS_KEY);
          if (raw) custom = JSON.parse(raw);
        } catch {
          // ignore
        }
        setPresets([...builtins, ...custom]);
      })
      .catch(() => {});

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
    if (options.enable_ocr && firstFormat === "pdf" && ["pdf", "txt", "docx"].includes(targetFormat)) {
      setPlan({
        from: firstFormat,
        to: targetFormat,
        steps: [{ from: firstFormat, to: targetFormat, converter: "tesseract_ocr", cost: 20 }],
        total_cost: 20,
      });
      return;
    }
    api
      .planConversion(firstFormat, targetFormat)
      .then(setPlan)
      .catch((e) => setPlanError(String(e)));
  }, [firstFormat, targetFormat, options.enable_ocr]);

  const applyPreset = (id: string) => {
    setSelectedPresetId(id);
    const found = presets.find((p) => p.id === id);
    if (found) setOptions({ ...found.options });
  };

  const handleSaveCustomPreset = () => {
    const trimmed = newPresetName.trim();
    if (!trimmed) return;
    const item: ConversionPreset = {
      id: `custom_${Date.now()}`,
      name: trimmed,
      description: `Пользовательский пресет (${options.render_width}px, OCR: ${options.enable_ocr ? options.ocr_lang : "выкл"})`,
      options: { ...options },
    };
    const next = [...presets, item];
    setPresets(next);
    setSelectedPresetId(item.id);
    setNewPresetName("");
    try {
      const customs = next.filter((p) => p.id.startsWith("custom_"));
      localStorage.setItem(CUSTOM_PRESETS_KEY, JSON.stringify(customs));
    } catch {
      // ignore
    }
    setNotice(`Пресет «${trimmed}» сохранён.`);
  };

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
      const finalItems = await api.runBatchConvert(files, targetFormat, out, options);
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
          Поддерживаются документы, таблицы (<code>XLSX/CSV/ODS</code>), презентации (<code>PPTX/ODP</code>),
          книги (<code>EPUB/FB2</code>), изображения и локальный <strong>OCR</strong>. Перетащите файлы или
          папку прямо в окно.
        </p>

        <div className="row wrap">
          <button className="primary" onClick={handleAddFiles} disabled={running}>
            + Добавить файлы
          </button>
          <button onClick={handleAddFolder} disabled={running}>
            + Добавить папку
          </button>
          <button
            onClick={() => {
              setFiles([]);
              setResults({});
            }}
            disabled={running || files.length === 0}
          >
            Очистить список
          </button>

          <label>
            Целевой формат
            <select
              value={targetFormat}
              onChange={(e) => setTargetFormat(e.target.value as FormatId)}
              disabled={running}
            >
              {FORMAT_GROUPS.map((group) => (
                <optgroup key={group.label} label={group.label}>
                  {group.items.map((f) => (
                    <option key={f} value={f}>
                      {f.toUpperCase()}
                    </option>
                  ))}
                </optgroup>
              ))}
            </select>
          </label>

          <label>
            Пресет качества
            <select
              value={selectedPresetId}
              onChange={(e) => applyPreset(e.target.value)}
              disabled={running}
            >
              {presets.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
          </label>

          <button onClick={handlePickOutput} disabled={running}>
            Папка вывода: {outputDir ? outputDir.split("\\").pop() : "Выбрать…"}
          </button>
        </div>

        <div className="row wrap">
          <label>
            Ширина рендера (px / DPI)
            <input
              type="number"
              min={600}
              max={3600}
              step={100}
              value={options.render_width}
              onChange={(e) =>
                setOptions((o) => ({ ...o, render_width: Number(e.target.value) || 1600 }))
              }
            />
          </label>
          <label>
            Язык OCR (Tesseract)
            <select
              value={options.ocr_lang}
              onChange={(e) => setOptions((o) => ({ ...o, ocr_lang: e.target.value }))}
            >
              <option value="rus+eng">Русский + English (rus+eng)</option>
              <option value="rus">Только русский (rus)</option>
              <option value="eng">Только English (eng)</option>
            </select>
          </label>
          <label className="checkbox-row" style={{ paddingBottom: "0.4rem" }}>
            <input
              type="checkbox"
              checked={options.enable_ocr}
              onChange={(e) => setOptions((o) => ({ ...o, enable_ocr: e.target.checked }))}
            />
            OCR для сканов PDF
          </label>
          <div className="inline-form">
            <input
              value={newPresetName}
              onChange={(e) => setNewPresetName(e.target.value)}
              placeholder="Имя своего пресета…"
            />
            <button onClick={handleSaveCustomPreset} disabled={!newPresetName.trim()}>
              Сохранить пресет
            </button>
          </div>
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
          <p className="muted small">
            Список пуст — нажмите «+ Добавить файлы», «+ Добавить папку» или перетащите файлы из Проводника.
          </p>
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
