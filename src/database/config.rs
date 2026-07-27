use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::auth::model::{AuthConfig, LoginAccount};
use crate::user_endpoints::GeneratedEndpointDefinition;
use crate::vector::config::VectorizationConfig;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedEndpointListenerConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub https_enabled: bool,
    #[serde(default = "default_generated_endpoint_host")]
    pub host: String,
    #[serde(default = "default_generated_endpoint_port")]
    pub port: u16,
    #[serde(default = "default_generated_endpoint_tls_cert_path")]
    pub tls_cert_path: String,
    #[serde(default = "default_generated_endpoint_tls_key_path")]
    pub tls_key_path: String,
}

impl Default for GeneratedEndpointListenerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            https_enabled: false,
            host: default_generated_endpoint_host(),
            port: default_generated_endpoint_port(),
            tls_cert_path: default_generated_endpoint_tls_cert_path(),
            tls_key_path: default_generated_endpoint_tls_key_path(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default)]
    pub https_enabled: bool,
    #[serde(default = "default_https_host")]
    pub https_host: String,
    #[serde(default = "default_https_port")]
    pub https_port: u16,
    #[serde(default = "default_tls_cert_path")]
    pub tls_cert_path: String,
    #[serde(default = "default_tls_key_path")]
    pub tls_key_path: String,
    #[serde(default = "default_tcp_enabled")]
    pub tcp_enabled: bool,
    #[serde(default = "default_tcp_host")]
    pub tcp_host: String,
    #[serde(default = "default_tcp_port")]
    pub tcp_port: u16,
    #[serde(default)]
    pub generated_user_endpoints: GeneratedEndpointListenerConfig,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            https_enabled: false,
            https_host: default_https_host(),
            https_port: default_https_port(),
            tls_cert_path: default_tls_cert_path(),
            tls_key_path: default_tls_key_path(),
            tcp_enabled: true,
            tcp_host: default_tcp_host(),
            tcp_port: default_tcp_port(),
            generated_user_endpoints: GeneratedEndpointListenerConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseInfo {
    pub name: String,
    pub data_file: String,
    pub created_at: String,
    pub size_bytes: u64,
    pub vectorization: VectorizationConfig,
}

impl DatabaseInfo {
    pub fn new(name: String, data_file: String) -> Self {
        Self {
            name,
            data_file,
            created_at: Utc::now().to_rfc3339(),
            size_bytes: 0,
            vectorization: VectorizationConfig::default(),
        }
    }

    pub fn update_size(&mut self, size: u64) {
        self.size_bytes = size;
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DatabaseConfig {
    pub databases: Vec<DatabaseInfo>,
    pub current_database: String,
    #[serde(default)]
    pub auth: AuthConfig,
    #[serde(default)]
    pub server: ServerConfig,
    #[serde(default)]
    pub user_endpoints: Vec<GeneratedEndpointDefinition>,
}

impl DatabaseConfig {
    pub fn new() -> Self {
        let master_db = DatabaseInfo::new("master".to_string(), "./master.mdf".to_string());
        Self {
            databases: vec![master_db],
            current_database: "master".to_string(),
            auth: AuthConfig::default(),
            server: ServerConfig::default(),
            user_endpoints: Vec::new(),
        }
    }

    pub fn add_database(&mut self, name: String, path: Option<String>) -> Result<(), String> {
        if self.databases.iter().any(|db| db.name == name) {
            return Err(format!("Database '{}' already exists", name));
        }

        let data_file = path.unwrap_or_else(|| format!("./{}.mdf", name));
        let db_info = DatabaseInfo::new(name, data_file);
        self.databases.push(db_info);
        Ok(())
    }

    pub fn remove_database(&mut self, name: &str) -> Result<(), String> {
        if name == "master" {
            return Err("Cannot drop the master database".to_string());
        }

        let initial_len = self.databases.len();
        self.databases.retain(|db| db.name != name);

        if self.databases.len() == initial_len {
            return Err(format!("Database '{}' not found", name));
        }

        if self.current_database == name {
            self.current_database = "master".to_string();
        }

        Ok(())
    }

    pub fn get_database(&self, name: &str) -> Option<&DatabaseInfo> {
        self.databases.iter().find(|db| db.name == name)
    }

    pub fn get_login(&self, username: &str) -> Option<&LoginAccount> {
        self.auth
            .logins
            .iter()
            .find(|login| login.username == username)
    }

    pub fn get_login_mut(&mut self, username: &str) -> Option<&mut LoginAccount> {
        self.auth
            .logins
            .iter_mut()
            .find(|login| login.username == username)
    }

    pub fn get_user_endpoint(&self, slug: &str) -> Option<&GeneratedEndpointDefinition> {
        self.user_endpoints
            .iter()
            .find(|endpoint| endpoint.slug == slug)
    }

    pub fn get_user_endpoint_mut(
        &mut self,
        slug: &str,
    ) -> Option<&mut GeneratedEndpointDefinition> {
        self.user_endpoints
            .iter_mut()
            .find(|endpoint| endpoint.slug == slug)
    }

    pub fn set_current(&mut self, name: String) -> Result<(), String> {
        if !self.databases.iter().any(|db| db.name == name) {
            return Err(format!("Database '{}' does not exist", name));
        }
        self.current_database = name;
        Ok(())
    }

    pub fn save_to_file(&self, path: &str) -> std::io::Result<()> {
        let file = std::fs::File::create(path)?;
        serde_json::to_writer_pretty(file, self)?;
        Ok(())
    }

    pub fn load_from_file(path: &str) -> std::io::Result<Self> {
        let file = std::fs::File::open(path)?;
        let config = serde_json::from_reader(file)?;
        Ok(config)
    }
}

fn default_https_host() -> String {
    "127.0.0.1".to_string()
}

fn default_https_port() -> u16 {
    8080
}

fn default_tls_cert_path() -> String {
    "./certs/localhost.crt".to_string()
}

fn default_tls_key_path() -> String {
    "./certs/localhost.key".to_string()
}

fn default_tcp_enabled() -> bool {
    true
}

fn default_tcp_host() -> String {
    "127.0.0.1".to_string()
}

fn default_tcp_port() -> u16 {
    1433
}

fn default_generated_endpoint_host() -> String {
    "127.0.0.1".to_string()
}

fn default_generated_endpoint_port() -> u16 {
    9080
}

fn default_generated_endpoint_tls_cert_path() -> String {
    "./certs/generated_endpoints.crt".to_string()
}

fn default_generated_endpoint_tls_key_path() -> String {
    "./certs/generated_endpoints.key".to_string()
}
