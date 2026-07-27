use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum TcpRequest {
    Ping,
    Login { username: String, password: String },
    Logout,
    ListDatabases,
    UseDatabase { database: String },
    Execute { sql: String },
    Save { database: Option<String> },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TcpResponse {
    pub success: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_database: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<Vec<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub databases: Option<Vec<String>>,
}

impl TcpResponse {
    pub fn success(message: impl Into<String>) -> Self {
        Self {
            success: true,
            message: message.into(),
            username: None,
            current_database: None,
            columns: None,
            rows: None,
            databases: None,
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            success: false,
            message: message.into(),
            username: None,
            current_database: None,
            columns: None,
            rows: None,
            databases: None,
        }
    }
}
