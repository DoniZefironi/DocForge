use docforge_core::{DocForgeError, Result};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct CommandOutput {
    pub status_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Запускает внешний процесс без консольного окна, с таймаутом и корректным завершением при отмене.
pub async fn run_external_command(
    tool_name: &str,
    program: &Path,
    args: &[String],
    timeout: Duration,
    cancel: CancellationToken,
) -> Result<CommandOutput> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let child = cmd.spawn().map_err(|e| DocForgeError::ExternalToolFailed {
        tool: tool_name.to_string(),
        details: format!("Не удалось запустить процесс {}: {e}", program.display()),
    })?;

    let wait_future = async {
        let output = child.wait_with_output().await?;
        Ok::<CommandOutput, std::io::Error>(CommandOutput {
            status_code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    };

    tokio::select! {
        _ = cancel.cancelled() => {
            // `child` будет автоматически убит благодаря `kill_on_drop(true)`
            Err(DocForgeError::Cancelled)
        }
        res = tokio::time::timeout(timeout, wait_future) => {
            match res {
                Ok(Ok(out)) => {
                    if out.status_code == Some(0) {
                        Ok(out)
                    } else {
                        Err(DocForgeError::ExternalToolFailed {
                            tool: tool_name.to_string(),
                            details: format!(
                                "Код выхода: {:?}. {}",
                                out.status_code,
                                if out.stderr.trim().is_empty() { &out.stdout } else { &out.stderr }
                            ),
                        })
                    }
                }
                Ok(Err(io_err)) => Err(DocForgeError::Io(io_err)),
                Err(_) => Err(DocForgeError::Timeout {
                    seconds: timeout.as_secs(),
                }),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancels_long_running_external_process_cleanly() {
        let cancel = CancellationToken::new();
        let cancel_clone = cancel.clone();

        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            cancel_clone.cancel();
        });

        #[cfg(windows)]
        let (prog, args) = (
            Path::new("powershell.exe"),
            vec![
                "-NoProfile".to_string(),
                "-Command".to_string(),
                "Start-Sleep -Seconds 10".to_string(),
            ],
        );

        #[cfg(not(windows))]
        let (prog, args) = (Path::new("sleep"), vec!["10".to_string()]);

        let res = run_external_command("sleep-test", prog, &args, Duration::from_secs(15), cancel).await;
        assert!(matches!(res, Err(DocForgeError::Cancelled)));
    }
}
