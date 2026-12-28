use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub type JobId = Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running { progress: u8, stage: String },
    Succeeded { output_path: String },
    Failed { message: String },
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobSnapshot {
    pub id: JobId,
    pub label: String,
    pub status: JobStatus,
}

struct JobEntry {
    label: String,
    status: JobStatus,
    cancel: CancellationToken,
}

#[derive(Clone, Default)]
pub struct JobManager {
    inner: Arc<RwLock<HashMap<JobId, JobEntry>>>,
}

impl JobManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn create_job(&self, label: impl Into<String>) -> (JobId, CancellationToken) {
        let id = Uuid::new_v4();
        let cancel = CancellationToken::new();
        let entry = JobEntry {
            label: label.into(),
            status: JobStatus::Queued,
            cancel: cancel.clone(),
        };
        self.inner.write().await.insert(id, entry);
        (id, cancel)
    }

    pub async fn update_status(&self, id: JobId, status: JobStatus) {
        if let Some(entry) = self.inner.write().await.get_mut(&id) {
            entry.status = status;
        }
    }

    pub async fn cancel_job(&self, id: JobId) -> bool {
        let mut guard = self.inner.write().await;
        if let Some(entry) = guard.get_mut(&id) {
            entry.cancel.cancel();
            entry.status = JobStatus::Cancelled;
            true
        } else {
            false
        }
    }

    pub async fn list(&self) -> Vec<JobSnapshot> {
        self.inner
            .read()
            .await
            .iter()
            .map(|(id, entry)| JobSnapshot {
                id: *id,
                label: entry.label.clone(),
                status: entry.status.clone(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn creates_updates_and_cancels_jobs() {
        let mgr = JobManager::new();
        let (id, token) = mgr.create_job("sample.pdf -> docx").await;
        assert!(!token.is_cancelled());

        mgr.update_status(
            id,
            JobStatus::Running {
                progress: 50,
                stage: "converting".into(),
            },
        )
        .await;
        assert!(mgr.cancel_job(id).await);
        assert!(token.is_cancelled());

        let jobs = mgr.list().await;
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].status, JobStatus::Cancelled);
    }
}
