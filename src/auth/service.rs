use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;

use crate::auth::model::{DatabaseGrant, DatabaseRole, LoginAccount};
use crate::database::config::DatabaseConfig;

fn has_master_owner_grant(config: &DatabaseConfig, username: &str) -> bool {
    config
        .get_login(username)
        .map(|login| {
            login
                .grants
                .iter()
                .any(|grant| grant.database == "master" && grant.role == DatabaseRole::Owner)
        })
        .unwrap_or(false)
}

pub fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut argon2::password_hash::rand_core::OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|e| format!("Failed to hash password: {}", e))
}

pub fn verify_password(password_hash: &str, password: &str) -> bool {
    let parsed_hash = match PasswordHash::new(password_hash) {
        Ok(hash) => hash,
        Err(_) => return false,
    };

    Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok()
}

pub fn login_has_database_role(
    config: &DatabaseConfig,
    username: &str,
    database: &str,
    required: DatabaseRole,
) -> bool {
    if has_master_owner_grant(config, username) {
        return true;
    }

    config
        .get_login(username)
        .and_then(|login| login.grants.iter().find(|grant| grant.database == database))
        .map(|grant| grant.role.allows(required))
        .unwrap_or(false)
}

pub fn visible_databases_for_login(config: &DatabaseConfig, username: &str) -> Vec<String> {
    if has_master_owner_grant(config, username) {
        return config
            .databases
            .iter()
            .map(|database| database.name.clone())
            .collect();
    }

    config
        .get_login(username)
        .map(|login| {
            login
                .grants
                .iter()
                .map(|grant| grant.database.clone())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

pub fn first_accessible_database(config: &DatabaseConfig, username: &str) -> Option<String> {
    let current = config.current_database.clone();
    if login_has_database_role(config, username, &current, DatabaseRole::Read) {
        return Some(current);
    }

    visible_databases_for_login(config, username)
        .into_iter()
        .next()
}

pub fn is_server_admin(config: &DatabaseConfig, username: &str) -> bool {
    has_master_owner_grant(config, username)
}

pub fn create_login(
    config: &mut DatabaseConfig,
    username: String,
    password: &str,
) -> Result<(), String> {
    if config.get_login(&username).is_some() {
        return Err(format!("Login '{}' already exists", username));
    }

    let password_hash = hash_password(password)?;
    config.auth.logins.push(LoginAccount {
        username,
        password_hash,
        api_enabled: false,
        tcp_enabled: false,
        python_enabled: false,
        powershell_enabled: false,
        endpoint_authoring_enabled: false,
        grants: Vec::new(),
    });
    Ok(())
}

pub fn set_login_password(
    config: &mut DatabaseConfig,
    username: &str,
    password: &str,
) -> Result<(), String> {
    let login = config
        .get_login_mut(username)
        .ok_or_else(|| format!("Login '{}' not found", username))?;
    login.password_hash = hash_password(password)?;
    Ok(())
}

pub fn set_login_api_enabled(
    config: &mut DatabaseConfig,
    username: &str,
    enabled: bool,
) -> Result<(), String> {
    let login = config
        .get_login_mut(username)
        .ok_or_else(|| format!("Login '{}' not found", username))?;
    login.api_enabled = enabled;
    Ok(())
}

pub fn set_login_tcp_enabled(
    config: &mut DatabaseConfig,
    username: &str,
    enabled: bool,
) -> Result<(), String> {
    let login = config
        .get_login_mut(username)
        .ok_or_else(|| format!("Login '{}' not found", username))?;
    login.tcp_enabled = enabled;
    Ok(())
}

pub fn set_login_python_enabled(
    config: &mut DatabaseConfig,
    username: &str,
    enabled: bool,
) -> Result<(), String> {
    let login = config
        .get_login_mut(username)
        .ok_or_else(|| format!("Login '{}' not found", username))?;
    login.python_enabled = enabled;
    Ok(())
}

pub fn set_login_powershell_enabled(
    config: &mut DatabaseConfig,
    username: &str,
    enabled: bool,
) -> Result<(), String> {
    let login = config
        .get_login_mut(username)
        .ok_or_else(|| format!("Login '{}' not found", username))?;
    login.powershell_enabled = enabled;
    Ok(())
}

pub fn set_login_endpoint_authoring_enabled(
    config: &mut DatabaseConfig,
    username: &str,
    enabled: bool,
) -> Result<(), String> {
    let login = config
        .get_login_mut(username)
        .ok_or_else(|| format!("Login '{}' not found", username))?;
    login.endpoint_authoring_enabled = enabled;
    Ok(())
}

pub fn grant_database_role(
    config: &mut DatabaseConfig,
    username: &str,
    database: &str,
    role: DatabaseRole,
) -> Result<(), String> {
    if config.get_database(database).is_none() {
        return Err(format!("Database '{}' does not exist", database));
    }

    let login = config
        .get_login_mut(username)
        .ok_or_else(|| format!("Login '{}' not found", username))?;

    if let Some(existing) = login
        .grants
        .iter_mut()
        .find(|grant| grant.database == database)
    {
        existing.role = role;
    } else {
        login.grants.push(DatabaseGrant {
            database: database.to_string(),
            role,
        });
    }

    Ok(())
}

pub fn replace_login_grants(
    config: &mut DatabaseConfig,
    username: &str,
    grants: Vec<DatabaseGrant>,
) -> Result<(), String> {
    for grant in &grants {
        if config.get_database(&grant.database).is_none() {
            return Err(format!("Database '{}' does not exist", grant.database));
        }
    }

    let login = config
        .get_login_mut(username)
        .ok_or_else(|| format!("Login '{}' not found", username))?;
    login.grants = grants;
    Ok(())
}
