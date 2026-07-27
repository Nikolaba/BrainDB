use crate::agent::dto::{
    AgentQuery, AgentResponse, ExperiencePayload, SessionId, StoreResult,
};

/// Contract between cognitive agents and BrainDB memory.
pub trait AgentInterface {
    fn create_session(&mut self) -> SessionId;

    fn query(&mut self, query: AgentQuery) -> Result<AgentResponse, AgentError>;

    fn store_experience(&mut self, experience: ExperiencePayload) -> Result<StoreResult, AgentError>;
}

#[derive(Debug, Clone, PartialEq)]
pub enum AgentError {
    SessionNotFound(SessionId),
    DatabaseNotFound(String),
    Execution(String),
    InvalidPayload(String),
}

impl std::fmt::Display for AgentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AgentError::SessionNotFound(id) => write!(f, "session not found: {id}"),
            AgentError::DatabaseNotFound(name) => write!(f, "database not found: {name}"),
            AgentError::Execution(msg) => write!(f, "execution error: {msg}"),
            AgentError::InvalidPayload(msg) => write!(f, "invalid payload: {msg}"),
        }
    }
}

impl std::error::Error for AgentError {}
