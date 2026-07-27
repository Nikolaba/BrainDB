#[derive(Debug, Clone)]
pub struct ExecutionResult {
    pub success: bool,
    pub message: String,
    pub columns: Option<Vec<String>>,
    pub rows: Option<Vec<Vec<String>>>,
    pub should_exit: bool,
}

impl ExecutionResult {
    pub fn success(message: impl Into<String>) -> Self {
        Self {
            success: true,
            message: message.into(),
            columns: None,
            rows: None,
            should_exit: false,
        }
    }

    pub fn success_with_rows(
        message: impl Into<String>,
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    ) -> Self {
        Self {
            success: true,
            message: message.into(),
            columns: Some(columns),
            rows: Some(rows),
            should_exit: false,
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            success: false,
            message: message.into(),
            columns: None,
            rows: None,
            should_exit: false,
        }
    }

    pub fn exit(message: impl Into<String>) -> Self {
        Self {
            success: true,
            message: message.into(),
            columns: None,
            rows: None,
            should_exit: true,
        }
    }
}
