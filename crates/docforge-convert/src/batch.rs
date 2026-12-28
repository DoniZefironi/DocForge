use crate::graph::ConverterEngine;
use docforge_core::{ConversionOptions, DocForgeError, FormatId, JobId, JobManager, JobStatus, Result};
use docforge_tools::ToolRegistry;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Semaphore;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchItemResult {
    pub job_id: JobId,
    pub input_path: String,
    pub output_path: Option<String>,
    pub status: JobStatus,
}

/// Рекурсивно разворачивает список файлов и папок в плоский список поддерживаемых файлов.
pub fn expand_input_paths(inputs: &[PathBuf]) -> Vec<PathBuf> {
    let mut result = Vec::new();
    for path in inputs {
        if path.is_file() {
            if FormatId::from_path(path).is_some() {
                result.push(path.clone());
            }
        } else if path.is_dir() {
            collect_dir_recursive(path, &mut result);
        }
    }
    result
}

fn collect_dir_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                collect_dir_recursive(&p, out);
            } else if p.is_file() && FormatId::from_path(&p).is_some() {
                out.push(p);
            }
        }
    }
}

/// Запускает пакетную конвертацию с ограничением параллелизма, отслеживанием в `JobManager` и поддержкой отмены.
pub async fn run_batch_conversion<F>(
    engine: ConverterEngine,
    tools: ToolRegistry,
    jobs: JobManager,
    inputs: Vec<PathBuf>,
    target_format: FormatId,
    output_dir: PathBuf,
    options: ConversionOptions,
    max_concurrency: usize,
    on_update: F,
) -> Result<Vec<BatchItemResult>>
where
    F: Fn(&BatchItemResult) + Send + Sync + 'static,
{
    let expanded = expand_input_paths(&inputs);
    if expanded.is_empty() {
        return Err(DocForgeError::InvalidArgument(
            "Не найдено ни одного поддерживаемого файла для конвертации".into(),
        ));
    }

    std::fs::create_dir_all(&output_dir)?;

    let semaphore = Arc::new(Semaphore::new(max_concurrency.clamp(1, 8)));
    let on_update = Arc::new(on_update);
    let mut handles = Vec::with_capacity(expanded.len());

    for input_path in expanded {
        let from_fmt = match FormatId::from_path(&input_path) {
            Some(f) => f,
            None => continue,
        };

        let file_name = input_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_string();
        let label = format!("{file_name} → {}", target_format);
        let (job_id, cancel) = jobs.create_job(label).await;

        let stem = input_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("output");
        let output_path = unique_output_path(&output_dir, stem, target_format.extension());

        let engine = engine.clone();
        let tools = tools.clone();
        let jobs = jobs.clone();
        let opts = options.clone();
        let sem = semaphore.clone();
        let cb = on_update.clone();

        handles.push(tokio::spawn(async move {
            let _permit = sem.acquire_owned().await.expect("semaphore closed");
            if cancel.is_cancelled() {
                let res = BatchItemResult {
                    job_id,
                    input_path: input_path.display().to_string(),
                    output_path: None,
                    status: JobStatus::Cancelled,
                };
                cb(&res);
                return res;
            }

            let running = JobStatus::Running {
                progress: 15,
                stage: format!("Конвертация {from_fmt} → {target_format}"),
            };
            jobs.update_status(job_id, running.clone()).await;
            cb(&BatchItemResult {
                job_id,
                input_path: input_path.display().to_string(),
                output_path: Some(output_path.display().to_string()),
                status: running,
            });

            let exec = engine
                .execute_with_options(&input_path, &output_path, from_fmt, target_format, &opts, &tools, cancel)
                .await;

            let final_status = match exec {
                Ok(_) => JobStatus::Succeeded {
                    output_path: output_path.display().to_string(),
                },
                Err(DocForgeError::Cancelled) => JobStatus::Cancelled,
                Err(err) => JobStatus::Failed {
                    message: err.to_string(),
                },
            };

            jobs.update_status(job_id, final_status.clone()).await;
            let item = BatchItemResult {
                job_id,
                input_path: input_path.display().to_string(),
                output_path: matches!(final_status, JobStatus::Succeeded { .. })
                    .then(|| output_path.display().to_string()),
                status: final_status,
            };
            cb(&item);
            item
        }));
    }

    let mut results = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(item) = h.await {
            results.push(item);
        }
    }

    Ok(results)
}

fn unique_output_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    for i in 1..10_000 {
        let candidate = dir.join(format!("{stem}_{i}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}_out.{ext}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn runs_batch_conversion_over_directory() {
        let src_dir = tempfile::tempdir().unwrap();
        let out_dir = tempfile::tempdir().unwrap();

        std::fs::write(src_dir.path().join("a.md"), "# Doc A").unwrap();
        std::fs::write(src_dir.path().join("b.txt"), "Plain B").unwrap();

        let results = run_batch_conversion(
            ConverterEngine::new(),
            ToolRegistry::new(),
            JobManager::new(),
            vec![src_dir.path().to_path_buf()],
            FormatId::Docx,
            out_dir.path().to_path_buf(),
            ConversionOptions::default(),
            2,
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(results.len(), 2);
        assert!(results
            .iter()
            .all(|r| matches!(r.status, JobStatus::Succeeded { .. })));
    }
}
