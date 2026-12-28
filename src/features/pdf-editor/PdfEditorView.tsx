import { useEffect, useMemo, useState } from "react";
import {
  api,
  dialogs,
  formatBytes,
  FormFieldInfo,
  FormFieldKind,
  OpenedPdf,
  PageObjectInfo,
  PageSearchMatch,
} from "../../shared/api";

interface PdfEditorViewProps {
  incomingPdf: { path: string; seq: number } | null;
}

export default function PdfEditorView({ incomingPdf }: PdfEditorViewProps) {
  const [doc, setDoc] = useState<OpenedPdf | null>(null);
  const [pageOrder, setPageOrder] = useState<number[]>([]);
  const [undoStack, setUndoStack] = useState<number[][]>([]);
  const [redoStack, setRedoStack] = useState<number[][]>([]);
  const [selectedPos, setSelectedPos] = useState(0);
  const [zoomWidth, setZoomWidth] = useState(820);
  const [renderRev, setRenderRev] = useState(0);

  const [searchQuery, setSearchQuery] = useState("");
  const [searchResults, setSearchResults] = useState<PageSearchMatch[]>([]);
  const [watermarkText, setWatermarkText] = useState("DOCFORGE");
  const [watermarkAll, setWatermarkAll] = useState(true);
  const [metaTitle, setMetaTitle] = useState("");
  const [metaAuthor, setMetaAuthor] = useState("");
  const [pdfPassword, setPdfPassword] = useState("");
  const [ocrLang, setOcrLang] = useState("rus+eng");
  const [formFields, setFormFields] = useState<FormFieldInfo[]>([]);
  const [formValues, setFormValues] = useState<Record<string, string>>({});
  const [newFieldName, setNewFieldName] = useState("");
  const [newFieldKind, setNewFieldKind] = useState<FormFieldKind>("text");
  const [findText, setFindText] = useState("");
  const [replaceText, setReplaceText] = useState("");
  const [pageObjects, setPageObjects] = useState<PageObjectInfo[]>([]);
  const [selectedObj, setSelectedObj] = useState<PageObjectInfo | null>(null);
  const [objReplacement, setObjReplacement] = useState("");
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (incomingPdf?.path) {
      openPath(incomingPdf.path);
    }
  }, [incomingPdf]);

  const openPath = async (path: string) => {
    setBusy(true);
    setErrorMsg(null);
    setStatusMsg(null);
    try {
      const opened = await api.inspectPdf(path);
      setDoc(opened);
      const order = Array.from({ length: opened.meta.page_count }, (_, i) => i + 1);
      setPageOrder(order);
      setUndoStack([]);
      setRedoStack([]);
      setSelectedPos(0);
      setSearchResults([]);
      setMetaTitle(opened.meta.title ?? "");
      setMetaAuthor(opened.meta.author ?? "");
      setPageObjects([]);
      setSelectedObj(null);
      api
        .pdfListFormFields(path)
        .then((fields) => {
          setFormFields(fields);
          const initVals: Record<string, string> = {};
          for (const f of fields) initVals[f.name] = f.value;
          setFormValues(initVals);
        })
        .catch(() => {
          setFormFields([]);
          setFormValues({});
        });
      setRenderRev((r) => r + 1);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleOpenFile = async () => {
    const picked = await dialogs.pickPdf();
    if (picked) await openPath(picked);
  };

  const pushOrder = (next: number[]) => {
    setUndoStack((s) => [...s.slice(-24), pageOrder]);
    setRedoStack([]);
    setPageOrder(next);
  };

  const handleUndo = () => {
    if (undoStack.length === 0) return;
    const prev = undoStack[undoStack.length - 1];
    setRedoStack((r) => [...r, pageOrder]);
    setUndoStack((s) => s.slice(0, -1));
    setPageOrder(prev);
    setSelectedPos((p) => Math.min(p, Math.max(0, prev.length - 1)));
  };

  const handleRedo = () => {
    if (redoStack.length === 0) return;
    const next = redoStack[redoStack.length - 1];
    setUndoStack((s) => [...s, pageOrder]);
    setRedoStack((r) => r.slice(0, -1));
    setPageOrder(next);
    setSelectedPos((p) => Math.min(p, Math.max(0, next.length - 1)));
  };

  const movePage = (delta: -1 | 1) => {
    const target = selectedPos + delta;
    if (target < 0 || target >= pageOrder.length) return;
    const copy = [...pageOrder];
    [copy[selectedPos], copy[target]] = [copy[target], copy[selectedPos]];
    pushOrder(copy);
    setSelectedPos(target);
  };

  const deleteCurrentPage = () => {
    if (pageOrder.length <= 1) return;
    const copy = pageOrder.filter((_, i) => i !== selectedPos);
    pushOrder(copy);
    setSelectedPos((p) => Math.min(p, copy.length - 1));
  };

  const handleSavePages = async () => {
    if (!doc) return;
    const out = await dialogs.savePdf("edited.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const count = await api.pdfReorderOrExtract(doc.meta.path, out, pageOrder);
      setStatusMsg(`Сохранено страниц: ${count} → ${out}`);
      await openPath(out);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleRotate = async (delta: number, allPages: boolean) => {
    if (!doc) return;
    const out = await dialogs.savePdf("rotated.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const targetPages = allPages ? [] : [pageOrder[selectedPos]];
      await api.pdfRotate(doc.meta.path, out, targetPages, delta);
      setStatusMsg(`Поворот на ${delta}° выполнен → ${out}`);
      await openPath(out);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleMerge = async () => {
    const picked = await dialogs.pickMultiplePdfs();
    if (picked.length < 2) {
      setErrorMsg("Для объединения выберите минимум 2 PDF-файла.");
      return;
    }
    const out = await dialogs.savePdf("merged.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const total = await api.pdfMerge(picked, out);
      setStatusMsg(`Объединено ${picked.length} файлов (всего страниц: ${total}) → ${out}`);
      await openPath(out);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleCompress = async () => {
    if (!doc) return;
    const out = await dialogs.savePdf("compressed.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const res = await api.pdfCompress(doc.meta.path, out);
      setStatusMsg(
        `Сжато: ${formatBytes(res.before_bytes)} → ${formatBytes(res.after_bytes)} (−${res.saved_percent.toFixed(1)}%)`
      );
      await openPath(out);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleTextOverlay = async () => {
    if (!doc || !watermarkText.trim()) return;
    const out = await dialogs.savePdf("watermarked.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      await api.pdfApplyTextOverlay(doc.meta.path, out, {
        page: watermarkAll ? null : pageOrder[selectedPos],
        text: watermarkText.trim(),
        x_ratio: 0.08,
        y_ratio: 0.92,
        font_size: 20,
      });
      setStatusMsg(`Текстовый штамп добавлен → ${out}`);
      await openPath(out);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleImageOverlay = async () => {
    if (!doc) return;
    const imgPath = await dialogs.pickImage();
    if (!imgPath) return;
    const out = await dialogs.savePdf("stamped.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      await api.pdfApplyImageOverlay(doc.meta.path, out, {
        page: pageOrder[selectedPos],
        image_path: imgPath,
        x_ratio: 0.65,
        y_ratio: 0.08,
        width_ratio: 0.25,
      });
      setStatusMsg(`Изображение вставлено на страницу ${pageOrder[selectedPos]} → ${out}`);
      await openPath(out);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleSaveMeta = async () => {
    if (!doc) return;
    const out = await dialogs.savePdf("metadata.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      await api.pdfUpdateMetadata(doc.meta.path, out, {
        title: metaTitle,
        author: metaAuthor,
      });
      setStatusMsg(`Метаданные обновлены → ${out}`);
      await openPath(out);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleEncrypt = async () => {
    if (!doc || !pdfPassword) {
      setErrorMsg("Введите пароль для защиты PDF.");
      return;
    }
    const out = await dialogs.savePdf("protected.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const scheme = await api.pdfEncrypt(doc.meta.path, out, pdfPassword);
      setStatusMsg(`Пароль установлен (${scheme}) → ${out}`);
      setPdfPassword("");
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleDecrypt = async (sourcePath?: string) => {
    const targetInput = sourcePath ?? doc?.meta.path ?? (await dialogs.pickPdf());
    if (!targetInput) return;
    if (!pdfPassword) {
      setErrorMsg("Введите текущий пароль PDF в поле «Пароль» перед снятием защиты.");
      return;
    }
    const out = await dialogs.savePdf("unlocked.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      await api.pdfDecrypt(targetInput, out, pdfPassword);
      setStatusMsg(`Пароль снят → ${out}`);
      setPdfPassword("");
      await openPath(out);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleOcrSearchable = async () => {
    if (!doc) return;
    const out = await dialogs.savePdf("searchable_ocr.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const pages = await api.pdfOcrSearchable(doc.meta.path, out, ocrLang);
      setStatusMsg(`OCR выполнен (${pages} стр., ${ocrLang}) → ${out}`);
      await openPath(out);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleOcrExtract = async (target: "docx" | "txt") => {
    if (!doc) return;
    const out = await dialogs.saveFile(`ocr_text.${target}`, target);
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const pages = await api.pdfOcrExtract(doc.meta.path, out, target, ocrLang);
      setStatusMsg(`Текст со скана распознан (${pages} стр.) → ${out}`);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleSaveFormValues = async () => {
    if (!doc || formFields.length === 0) return;
    const out = await dialogs.savePdf("form_filled.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const updated = await api.pdfFillFormFields(doc.meta.path, out, formValues);
      setStatusMsg(`Заполнено полей формы: ${updated} → ${out}`);
      await openPath(out);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleAddFormField = async () => {
    if (!doc || !newFieldName.trim()) return;
    const out = await dialogs.savePdf("with_field.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      await api.pdfAddFormField(doc.meta.path, out, {
        page_1based: pageOrder[selectedPos],
        name: newFieldName.trim(),
        kind: newFieldKind,
        default_value: newFieldKind === "checkbox" ? "Off" : "",
        x_ratio: 0.1,
        y_ratio: 0.75,
        width_ratio: newFieldKind === "checkbox" ? 0.04 : 0.35,
        height_ratio: 0.045,
      });
      setNewFieldName("");
      setStatusMsg(`Поле формы «${newFieldName.trim()}» добавлено → ${out}`);
      await openPath(out);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleReplaceTextDirect = async () => {
    if (!doc || !findText) return;
    const out = await dialogs.savePdf("text_replaced.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const count = await api.pdfReplaceText(doc.meta.path, out, null, findText, replaceText);
      setStatusMsg(`Прямых замен в PDF: ${count} → ${out}`);
      await openPath(out);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleInspectObjects = async () => {
    if (!doc) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const objs = await api.pdfInspectPageObjects(doc.meta.path, pageOrder[selectedPos]);
      setPageObjects(objs);
      setSelectedObj(null);
      setStatusMsg(`Обнаружено объектов на стр. ${pageOrder[selectedPos]}: ${objs.length}`);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleRedactSelected = async () => {
    if (!doc || !selectedObj) return;
    const out = await dialogs.savePdf("block_edited.pdf");
    if (!out) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      await api.pdfRedactAndReplace(doc.meta.path, out, {
        page_1based: pageOrder[selectedPos],
        x_ratio: selectedObj.x_ratio,
        y_ratio: selectedObj.y_ratio,
        width_ratio: selectedObj.width_ratio,
        height_ratio: selectedObj.height_ratio,
        replacement_text: objReplacement,
        font_size: 13,
      });
      setStatusMsg(`Блок на стр. ${pageOrder[selectedPos]} отредактирован → ${out}`);
      await openPath(out);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleExportImages = async () => {
    if (!doc) return;
    const folder = await dialogs.pickFolder();
    if (!folder) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const files = await api.pdfExportImages(doc.meta.path, folder, "png", 1600, [
        pageOrder[selectedPos],
      ]);
      setStatusMsg(`Страница экспортирована в PNG: ${files[0] ?? folder}`);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleSearch = async () => {
    if (!doc || !searchQuery.trim()) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      const matches = await api.searchPdfText(doc.meta.path, searchQuery);
      setSearchResults(matches);
      setStatusMsg(
        matches.length > 0
          ? `Найдено совпадений на страницах: ${matches.length}`
          : "Совпадений не найдено"
      );
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  // Виртуализация окна миниатюр (не более 24 миниатюр в DOM одновременно даже для 500+ страниц)
  const visibleThumbs = useMemo(() => {
    const start = Math.max(0, selectedPos - 10);
    const end = Math.min(pageOrder.length, start + 24);
    return pageOrder.slice(start, end).map((origPage, idx) => ({
      pos: start + idx,
      origPage,
    }));
  }, [pageOrder, selectedPos]);

  const activeOrigPage = pageOrder[selectedPos] ?? 1;

  return (
    <div className="editor-layout">
      <div className="toolbar card">
        <div className="toolbar-group">
          <button className="primary" onClick={handleOpenFile} disabled={busy}>
            Открыть PDF
          </button>
          <button onClick={handleMerge} disabled={busy}>
            Объединить PDF…
          </button>
        </div>

        {doc && (
          <div className="toolbar-group">
            <button onClick={handleUndo} disabled={undoStack.length === 0}>
              ↶ Отменить
            </button>
            <button onClick={handleRedo} disabled={redoStack.length === 0}>
              ↷ Повторить
            </button>
            <button onClick={() => setSelectedPos((p) => Math.max(0, p - 1))} disabled={selectedPos <= 0}>
              ←
            </button>
            <span className="page-counter">
              Стр. {selectedPos + 1} / {pageOrder.length}
            </span>
            <button
              onClick={() => setSelectedPos((p) => Math.min(pageOrder.length - 1, p + 1))}
              disabled={selectedPos >= pageOrder.length - 1}
            >
              →
            </button>
            <button onClick={() => setZoomWidth((z) => Math.max(400, z - 140))}>−</button>
            <span className="small muted">{Math.round((zoomWidth / 820) * 100)}%</span>
            <button onClick={() => setZoomWidth((z) => Math.min(1800, z + 140))}>+</button>
          </div>
        )}
      </div>

      {statusMsg && <div className="alert ok">{statusMsg}</div>}
      {errorMsg && <div className="alert error">{errorMsg}</div>}

      {!doc ? (
        <div className="card empty-state">
          <h2>PDF-редактор DocForge</h2>
          <p className="muted">
            Откройте любой PDF-файл (включая документы на 500+ страниц) для просмотра, поиска текста,
            изменения порядка/поворота/удаления страниц, сжатия, вставки штампов и экспорта.
          </p>
          <div className="actions">
            <button className="primary" onClick={handleOpenFile}>
              Выбрать PDF-файл
            </button>
            <button onClick={handleMerge}>Объединить несколько PDF</button>
          </div>
        </div>
      ) : (
        <div className="workspace-grid">
          <aside className="card thumbs-pane">
            <div className="pane-title">
              <strong>Страницы ({pageOrder.length})</strong>
              <div className="mini-actions">
                <button title="Выше" onClick={() => movePage(-1)} disabled={selectedPos === 0}>
                  ↑
                </button>
                <button
                  title="Ниже"
                  onClick={() => movePage(1)}
                  disabled={selectedPos >= pageOrder.length - 1}
                >
                  ↓
                </button>
                <button
                  title="Удалить страницу"
                  onClick={deleteCurrentPage}
                  disabled={pageOrder.length <= 1}
                >
                  ✕
                </button>
              </div>
            </div>
            <div className="thumbs-list">
              {visibleThumbs.map(({ pos, origPage }) => (
                <button
                  key={`${pos}-${origPage}`}
                  className={`thumb-item ${pos === selectedPos ? "selected" : ""}`}
                  onClick={() => setSelectedPos(pos)}
                >
                  <img
                    src={api.pagePreviewUrl(doc.doc_id, origPage - 1, 180, renderRev)}
                    alt={`Стр. ${origPage}`}
                    loading="lazy"
                  />
                  <span>
                    #{pos + 1} (исх. {origPage})
                  </span>
                </button>
              ))}
            </div>
            <button className="primary full-btn" onClick={handleSavePages} disabled={busy}>
              Сохранить порядок страниц…
            </button>
          </aside>

          <section className="card canvas-pane">
            <div className="canvas-header small muted">
              <span>{doc.meta.path}</span>
              <span>
                PDF {doc.meta.pdf_version} · {formatBytes(doc.meta.file_size_bytes)}
              </span>
            </div>
            <div className="canvas-viewport">
              <img
                src={api.pagePreviewUrl(doc.doc_id, activeOrigPage - 1, zoomWidth, renderRev)}
                alt={`Страница ${activeOrigPage}`}
                style={{ maxWidth: `${zoomWidth}px` }}
              />
            </div>
          </section>

          <aside className="card inspector-pane">
            <div className="inspector-block">
              <strong>Поиск по тексту</strong>
              <div className="inline-form">
                <input
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  placeholder="Найти слово…"
                  onKeyDown={(e) => e.key === "Enter" && handleSearch()}
                />
                <button onClick={handleSearch} disabled={busy}>
                  Найти
                </button>
              </div>
              {searchResults.length > 0 && (
                <div className="search-hits">
                  {searchResults.slice(0, 12).map((hit) => (
                    <button
                      key={hit.page_1based}
                      className="hit-item"
                      onClick={() => {
                        const pos = pageOrder.indexOf(hit.page_1based);
                        if (pos >= 0) setSelectedPos(pos);
                      }}
                    >
                      <strong>Стр. {hit.page_1based}</strong> ({hit.occurrences})
                      <span className="small muted">{hit.snippet}</span>
                    </button>
                  ))}
                </div>
              )}
            </div>

            <div className="inspector-block">
              <strong>Поворот и оптимизация</strong>
              <div className="btn-grid">
                <button onClick={() => handleRotate(-90, false)} disabled={busy}>
                  ↶ −90° (стр.)
                </button>
                <button onClick={() => handleRotate(90, false)} disabled={busy}>
                  ↷ +90° (стр.)
                </button>
                <button onClick={() => handleRotate(90, true)} disabled={busy}>
                  ↻ +90° (все)
                </button>
                <button onClick={handleCompress} disabled={busy}>
                  Сжать PDF
                </button>
              </div>
              <button className="full-btn" onClick={handleExportImages} disabled={busy}>
                Экспорт текущей стр. в PNG…
              </button>
            </div>

            <div className="inspector-block">
              <strong>Штамп / Водяной знак / Подпись</strong>
              <input
                value={watermarkText}
                onChange={(e) => setWatermarkText(e.target.value)}
                placeholder="Текст штампа (латиница)"
              />
              <label className="checkbox-row">
                <input
                  type="checkbox"
                  checked={watermarkAll}
                  onChange={(e) => setWatermarkAll(e.target.checked)}
                />
                На все страницы
              </label>
              <div className="btn-grid">
                <button onClick={handleTextOverlay} disabled={busy}>
                  + Текст
                </button>
                <button onClick={handleImageOverlay} disabled={busy}>
                  + Картинка/Подпись
                </button>
              </div>
            </div>

            <div className="inspector-block">
              <strong>Прямое редактирование PDF</strong>
              <input
                value={findText}
                onChange={(e) => setFindText(e.target.value)}
                placeholder="Найти текст в PDF…"
              />
              <input
                value={replaceText}
                onChange={(e) => setReplaceText(e.target.value)}
                placeholder="Заменить на…"
              />
              <button className="full-btn" onClick={handleReplaceTextDirect} disabled={busy || !findText}>
                Найти и заменить в PDF…
              </button>
              <button className="full-btn" onClick={handleInspectObjects} disabled={busy}>
                Объекты на странице (PDFium)
              </button>
              {pageObjects.length > 0 && (
                <div className="search-hits">
                  {pageObjects.slice(0, 20).map((obj) => (
                    <button
                      key={obj.index}
                      className={`hit-item ${selectedObj?.index === obj.index ? "active" : ""}`}
                      onClick={() => {
                        setSelectedObj(obj);
                        setObjReplacement(obj.text ?? "");
                      }}
                    >
                      <strong>{obj.kind === "text" ? "Текст" : "Изображение"}</strong>
                      <span className="small muted">{obj.text ?? `Объект #${obj.index}`}</span>
                    </button>
                  ))}
                </div>
              )}
              {selectedObj && (
                <div className="stack">
                  <input
                    value={objReplacement}
                    onChange={(e) => setObjReplacement(e.target.value)}
                    placeholder="Новый текст для выбранной области"
                  />
                  <button className="primary full-btn" onClick={handleRedactSelected} disabled={busy}>
                    Заменить выбранную область…
                  </button>
                </div>
              )}
            </div>

            <div className="inspector-block">
              <strong>Формы PDF (AcroForms)</strong>
              {formFields.length > 0 ? (
                <>
                  {formFields.map((f) => (
                    <label key={f.name}>
                      {f.name} ({f.kind})
                      <input
                        value={formValues[f.name] ?? ""}
                        onChange={(e) =>
                          setFormValues((prev) => ({ ...prev, [f.name]: e.target.value }))
                        }
                      />
                    </label>
                  ))}
                  <button className="primary full-btn" onClick={handleSaveFormValues} disabled={busy}>
                    Сохранить заполненную форму…
                  </button>
                </>
              ) : (
                <span className="small muted">Полей формы не найдено — можно создать новое:</span>
              )}
              <div className="inline-form">
                <input
                  value={newFieldName}
                  onChange={(e) => setNewFieldName(e.target.value)}
                  placeholder="Имя нового поля"
                />
                <select
                  value={newFieldKind}
                  onChange={(e) => setNewFieldKind(e.target.value as FormFieldKind)}
                >
                  <option value="text">Текст</option>
                  <option value="checkbox">Чекбокс</option>
                </select>
              </div>
              <button className="full-btn" onClick={handleAddFormField} disabled={busy || !newFieldName.trim()}>
                + Добавить поле на стр. {pageOrder[selectedPos]}…
              </button>
            </div>

            <div className="inspector-block">
              <strong>Распознавание сканов (OCR)</strong>
              <select value={ocrLang} onChange={(e) => setOcrLang(e.target.value)}>
                <option value="rus+eng">Русский + English (rus+eng)</option>
                <option value="rus">Только русский (rus)</option>
                <option value="eng">Только English (eng)</option>
              </select>
              <button className="full-btn" onClick={handleOcrSearchable} disabled={busy}>
                Searchable PDF (текстовый слой)…
              </button>
              <div className="btn-grid">
                <button onClick={() => handleOcrExtract("docx")} disabled={busy}>
                  Скан → DOCX
                </button>
                <button onClick={() => handleOcrExtract("txt")} disabled={busy}>
                  Скан → TXT
                </button>
              </div>
            </div>

            <div className="inspector-block">
              <strong>Защита паролем</strong>
              <input
                type="password"
                value={pdfPassword}
                onChange={(e) => setPdfPassword(e.target.value)}
                placeholder="Пароль PDF"
              />
              <div className="btn-grid">
                <button onClick={handleEncrypt} disabled={busy}>
                  Установить…
                </button>
                <button onClick={() => handleDecrypt(doc.meta.path)} disabled={busy}>
                  Снять пароль…
                </button>
              </div>
            </div>

            <div className="inspector-block">
              <strong>Метаданные PDF</strong>
              <input
                value={metaTitle}
                onChange={(e) => setMetaTitle(e.target.value)}
                placeholder="Заголовок (Title)"
              />
              <input
                value={metaAuthor}
                onChange={(e) => setMetaAuthor(e.target.value)}
                placeholder="Автор (Author)"
              />
              <button className="full-btn" onClick={handleSaveMeta} disabled={busy}>
                Сохранить метаданные…
              </button>
            </div>
          </aside>
        </div>
      )}
    </div>
  );
}
