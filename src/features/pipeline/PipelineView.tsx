import { useEffect, useState } from "react";
import {
  api,
  dialogs,
  formatBytes,
  FormatId,
  PipelineReport,
  PipelineStep,
  PipelineTemplate,
} from "../../shared/api";

export default function PipelineView() {
  const [templates, setTemplates] = useState<PipelineTemplate[]>([]);
  const [inputs, setInputs] = useState<string[]>([]);
  const [steps, setSteps] = useState<PipelineStep[]>([
    { kind: "merge_pdfs" },
    { kind: "compress_pdf" },
  ]);
  const [report, setReport] = useState<PipelineReport | null>(null);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.listPipelineTemplates().then(setTemplates).catch(() => {});
  }, []);

  const addStep = (step: PipelineStep) => setSteps((s) => [...s, step]);

  const removeStep = (idx: number) => setSteps((s) => s.filter((_, i) => i !== idx));

  const moveStep = (idx: number, delta: -1 | 1) => {
    const target = idx + delta;
    if (target < 0 || target >= steps.length) return;
    const copy = [...steps];
    [copy[idx], copy[target]] = [copy[target], copy[idx]];
    setSteps(copy);
  };

  const updateStep = (idx: number, next: PipelineStep) => {
    setSteps((s) => s.map((item, i) => (i === idx ? next : item)));
  };

  const handleAddFiles = async () => {
    const picked = await dialogs.pickConvertibleFiles();
    if (picked.length > 0) {
      setInputs((prev) => Array.from(new Set([...prev, ...picked])));
    }
  };

  const handleRun = async () => {
    if (inputs.length === 0 || steps.length === 0) return;
    const lastStep = steps[steps.length - 1];
    const ext = lastStep.kind === "convert_to" ? lastStep.target_format : "pdf";
    const out = await dialogs.saveFile(`pipeline_result.${ext}`, ext);
    if (!out) return;

    setRunning(true);
    setError(null);
    setReport(null);
    try {
      const res = await api.executePipeline(inputs, out, steps);
      setReport(res);
    } catch (e) {
      setError(String(e));
    } finally {
      setRunning(false);
    }
  };

  return (
    <div className="stack">
      <section className="card">
        <h2>Конвейеры обработки (Pipelines)</h2>
        <p className="muted">
          Соберите многошаговый сценарий — например: <em>Склеить PDF → OCR → Сжать → Водяной знак → Пароль</em>{" "}
          — и выполните его за один клик.
        </p>

        <div className="row wrap">
          {templates.map((tpl) => (
            <button
              key={tpl.id}
              onClick={() => setSteps(tpl.steps)}
              title={tpl.description}
              disabled={running}
            >
              Шаблон: {tpl.name}
            </button>
          ))}
        </div>

        <div className="row wrap">
          <button className="primary" onClick={handleAddFiles} disabled={running}>
            + Выбрать входные файлы ({inputs.length})
          </button>
          <button onClick={() => setInputs([])} disabled={running || inputs.length === 0}>
            Очистить файлы
          </button>
        </div>

        {inputs.length > 0 && (
          <div className="tool-list">
            {inputs.map((p) => (
              <div key={p} className="tool-item">
                <span className="small">{p}</span>
                <button onClick={() => setInputs((prev) => prev.filter((x) => x !== p))}>✕</button>
              </div>
            ))}
          </div>
        )}
      </section>

      <section className="card">
        <div className="pane-title">
          <strong>Шаги конвейера ({steps.length})</strong>
          <div className="row compact wrap">
            <button onClick={() => addStep({ kind: "merge_pdfs" })}>+ Склеить PDF</button>
            <button onClick={() => addStep({ kind: "rotate_pages", delta_degrees: 90 })}>
              + Повернуть
            </button>
            <button
              onClick={() => addStep({ kind: "watermark_text", text: "DOCFORGE", font_size: 18 })}
            >
              + Водяной знак
            </button>
            <button
              onClick={() =>
                addStep({ kind: "ocr_searchable", lang: "rus+eng", render_width: 2200 })
              }
            >
              + OCR
            </button>
            <button onClick={() => addStep({ kind: "compress_pdf" })}>+ Сжать</button>
            <button onClick={() => addStep({ kind: "encrypt_pdf", user_password: "" })}>
              + Пароль
            </button>
            <button onClick={() => addStep({ kind: "convert_to", target_format: "docx" })}>
              + Конвертировать
            </button>
          </div>
        </div>

        <div className="tool-list">
          {steps.map((step, idx) => (
            <div key={idx} className="tool-item">
              <div className="row compact wrap">
                <strong>#{idx + 1}</strong>
                {step.kind === "merge_pdfs" && <span>Склеить все входные файлы в один PDF</span>}
                {step.kind === "compress_pdf" && <span>Сжать и оптимизировать PDF</span>}
                {step.kind === "rotate_pages" && (
                  <>
                    <span>Повернуть страницы на</span>
                    <select
                      value={step.delta_degrees}
                      onChange={(e) =>
                        updateStep(idx, {
                          kind: "rotate_pages",
                          delta_degrees: Number(e.target.value),
                        })
                      }
                    >
                      <option value={90}>+90°</option>
                      <option value={180}>180°</option>
                      <option value={-90}>−90°</option>
                    </select>
                  </>
                )}
                {step.kind === "watermark_text" && (
                  <>
                    <span>Водяной знак:</span>
                    <input
                      value={step.text}
                      onChange={(e) =>
                        updateStep(idx, { ...step, text: e.target.value })
                      }
                      placeholder="Текст штампа"
                    />
                  </>
                )}
                {step.kind === "ocr_searchable" && (
                  <>
                    <span>OCR (Tesseract):</span>
                    <select
                      value={step.lang}
                      onChange={(e) => updateStep(idx, { ...step, lang: e.target.value })}
                    >
                      <option value="rus+eng">rus+eng</option>
                      <option value="rus">rus</option>
                      <option value="eng">eng</option>
                    </select>
                  </>
                )}
                {step.kind === "encrypt_pdf" && (
                  <>
                    <span>Защитить паролем:</span>
                    <input
                      type="password"
                      value={step.user_password}
                      onChange={(e) =>
                        updateStep(idx, { kind: "encrypt_pdf", user_password: e.target.value })
                      }
                      placeholder="Пароль"
                    />
                  </>
                )}
                {step.kind === "convert_to" && (
                  <>
                    <span>Конвертировать результат в:</span>
                    <select
                      value={step.target_format}
                      onChange={(e) =>
                        updateStep(idx, {
                          kind: "convert_to",
                          target_format: e.target.value as FormatId,
                        })
                      }
                    >
                      {(["docx", "txt", "md", "html", "png", "jpg", "webp", "epub"] as FormatId[]).map(
                        (f) => (
                          <option key={f} value={f}>
                            {f.toUpperCase()}
                          </option>
                        )
                      )}
                    </select>
                  </>
                )}
              </div>

              <div className="mini-actions">
                <button onClick={() => moveStep(idx, -1)} disabled={idx === 0}>
                  ↑
                </button>
                <button onClick={() => moveStep(idx, 1)} disabled={idx === steps.length - 1}>
                  ↓
                </button>
                <button onClick={() => removeStep(idx)}>✕</button>
              </div>
            </div>
          ))}
        </div>

        <div className="row">
          <button
            className="primary"
            onClick={handleRun}
            disabled={running || inputs.length === 0 || steps.length === 0}
          >
            {running ? "Выполняется конвейер…" : "Запустить конвейер…"}
          </button>
        </div>

        {error && <div className="alert error">{error}</div>}
        {report && (
          <div className="alert ok">
            <strong>
              Конвейер завершён → {report.output_path} ({formatBytes(report.final_size_bytes)})
            </strong>
            <ol className="small">
              {report.steps_log.map((l) => (
                <li key={l.step_index}>
                  <strong>{l.label}</strong> ({l.duration_ms} мс) — {l.details}
                </li>
              ))}
            </ol>
          </div>
        )}
      </section>
    </div>
  );
}
