use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseRole {
    Read,
    Write,
    Owner,
}

impl DatabaseRole {
    pub fn allows(self, required: DatabaseRole) -> bool {
        matches!(
            (self, required),
            (DatabaseRole::Owner, _)
                | (DatabaseRole::Write, DatabaseRole::Write)
                | (DatabaseRole::Write, DatabaseRole::Read)
                | (DatabaseRole::Read, DatabaseRole::Read)
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DatabaseGrant {
    pub database: String,
    pub role: DatabaseRole,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginAccount {
    pub username: String,
    pub password_hash: String,
    #[serde(default)]
    pub api_enabled: bool,
    #[serde(default)]
    pub tcp_enabled: bool,
    #[serde(default)]
    pub python_enabled: bool,
    #[serde(default)]
    pub powershell_enabled: bool,
    #[serde(default)]
    pub endpoint_authoring_enabled: bool,
    #[serde(default)]
    pub grants: Vec<DatabaseGrant>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthConfig {
    pub jwt_secret: String,
    pub token_ttl_minutes: i64,
    #[serde(default)]
    pub logins: Vec<LoginAccount>,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            jwt_secret: generate_jwt_secret(),
            token_ttl_minutes: 60,
            logins: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ApiIdentity {
    pub username: String,
}

fn generate_jwt_secret() -> String {
    let mut bytes = [0_u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    base64::engine::general_purpose::STANDARD.encode(bytes)
}
