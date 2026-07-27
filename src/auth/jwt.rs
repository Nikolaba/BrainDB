use chrono::{Duration, Utc};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use serde::{Deserialize, Serialize};

use crate::auth::model::ApiIdentity;
use crate::database::config::DatabaseConfig;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Claims {
    sub: String,
    exp: usize,
}

pub fn issue_token(config: &DatabaseConfig, username: &str) -> Result<String, String> {
    let expires_at = (Utc::now() + Duration::minutes(config.auth.token_ttl_minutes)).timestamp();
    let claims = Claims {
        sub: username.to_string(),
        exp: expires_at as usize,
    };

    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(config.auth.jwt_secret.as_bytes()),
    )
    .map_err(|e| format!("Failed to issue JWT: {}", e))
}

pub fn decode_token(config: &DatabaseConfig, token: &str) -> Result<ApiIdentity, String> {
    let decoded = decode::<Claims>(
        token,
        &DecodingKey::from_secret(config.auth.jwt_secret.as_bytes()),
        &Validation::default(),
    )
    .map_err(|e| format!("Invalid token: {}", e))?;

    Ok(ApiIdentity {
        username: decoded.claims.sub,
    })
}
