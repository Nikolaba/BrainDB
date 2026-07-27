use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command as TokioCommand;
use tokio::time::timeout;
use utoipa::ToSchema;

const EXTERNAL_RUNTIME_TIMEOUT_SECS: u64 = 10;
const EXTERNAL_RUNTIME_OUTPUT_LIMIT: usize = 16_000;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub enum TerminalRuntime {
    #[serde(rename = "braindb")]
    BrainDb,
    #[serde(rename = "python")]
    Python,
    #[serde(rename = "powershell")]
    PowerShell,
}

impl Default for TerminalRuntime {
    fn default() -> Self {
        Self::BrainDb
    }
}

impl TerminalRuntime {
    pub fn display_name(self) -> &'static str {
        match self {
            TerminalRuntime::BrainDb => "BrainDB",
            TerminalRuntime::Python => "Python",
            TerminalRuntime::PowerShell => "PowerShell",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExternalTerminalExecution {
    pub success: bool,
    pub message: String,
    pub stdout: Option<String>,
    pub stderr: Option<String>,
    pub exit_code: Option<i32>,
}

#[derive(Clone, Copy)]
struct RuntimeCandidate {
    program: &'static str,
    args: &'static [&'static str],
}

pub async fn execute_external_runtime_command(
    runtime: TerminalRuntime,
    command: &str,
) -> ExternalTerminalExecution {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return ExternalTerminalExecution {
            success: false,
            message: format!("{} command cannot be empty.", runtime.display_name()),
            stdout: None,
            stderr: None,
            exit_code: None,
        };
    }

    for candidate in runtime_candidates(runtime) {
        match run_external_command(runtime, trimmed, *candidate).await {
            Ok(result) => return result,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return ExternalTerminalExecution {
                    success: false,
                    message: format!(
                        "Failed to start {} using '{}': {}",
                        runtime.display_name(),
                        candidate.program,
                        error
                    ),
                    stdout: None,
                    stderr: None,
                    exit_code: None,
                };
            }
        }
    }

    ExternalTerminalExecution {
        success: false,
        message: format!(
            "{} runtime is not available on this server.",
            runtime.display_name()
        ),
        stdout: None,
        stderr: None,
        exit_code: None,
    }
}

async fn run_external_command(
    runtime: TerminalRuntime,
    command: &str,
    candidate: RuntimeCandidate,
) -> Result<ExternalTerminalExecution, std::io::Error> {
    let mut child = TokioCommand::new(candidate.program);
    child
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for arg in candidate.args {
        child.arg(arg);
    }
    child.arg(command);

    let output_result = timeout(
        Duration::from_secs(EXTERNAL_RUNTIME_TIMEOUT_SECS),
        child.output(),
    )
    .await;

    let output = match output_result {
        Ok(result) => result?,
        Err(_) => {
            return Ok(ExternalTerminalExecution {
                success: false,
                message: format!(
                    "{} command timed out after {} seconds.",
                    runtime.display_name(),
                    EXTERNAL_RUNTIME_TIMEOUT_SECS
                ),
                stdout: None,
                stderr: None,
                exit_code: None,
            });
        }
    };

    let (stdout, stdout_truncated) = decode_output(&output.stdout);
    let (stderr, stderr_truncated) = decode_output(&output.stderr);
    let exit_code = output.status.code();
    let mut message = if output.status.success() {
        format!("{} command completed.", runtime.display_name())
    } else {
        match exit_code {
            Some(code) => format!(
                "{} command failed with exit code {}.",
                runtime.display_name(),
                code
            ),
            None => format!(
                "{} command terminated unexpectedly.",
                runtime.display_name()
            ),
        }
    };

    if stdout_truncated || stderr_truncated {
        message.push_str(" Output was truncated.");
    }

    Ok(ExternalTerminalExecution {
        success: output.status.success(),
        message,
        stdout,
        stderr,
        exit_code,
    })
}

fn decode_output(bytes: &[u8]) -> (Option<String>, bool) {
    if bytes.is_empty() {
        return (None, false);
    }

    let text = String::from_utf8_lossy(bytes).replace("\r\n", "\n");
    let truncated = text.chars().count() > EXTERNAL_RUNTIME_OUTPUT_LIMIT;
    let normalized = if truncated {
        text.chars()
            .take(EXTERNAL_RUNTIME_OUTPUT_LIMIT)
            .collect::<String>()
    } else {
        text
    };
    let trimmed = normalized.trim().to_string();
    if trimmed.is_empty() {
        (None, truncated)
    } else {
        (Some(trimmed), truncated)
    }
}

fn runtime_candidates(runtime: TerminalRuntime) -> &'static [RuntimeCandidate] {
    const PYTHON: &[RuntimeCandidate] = &[
        RuntimeCandidate {
            program: "python",
            args: &["-c"],
        },
        RuntimeCandidate {
            program: "python3",
            args: &["-c"],
        },
        RuntimeCandidate {
            program: "py",
            args: &["-3", "-c"],
        },
        RuntimeCandidate {
            program: "py",
            args: &["-c"],
        },
    ];
    const POWERSHELL: &[RuntimeCandidate] = &[
        RuntimeCandidate {
            program: "pwsh",
            args: &["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"],
        },
        RuntimeCandidate {
            program: "powershell",
            args: &["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"],
        },
    ];

    match runtime {
        TerminalRuntime::BrainDb => &[],
        TerminalRuntime::Python => PYTHON,
        TerminalRuntime::PowerShell => POWERSHELL,
    }
}
