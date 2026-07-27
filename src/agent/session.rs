use std::collections::HashMap;
use std::time::{Duration, Instant};

use rand::{thread_rng, Rng};
use serde::{Deserialize, Serialize};

use crate::agent::dto::{
    AgentQuery, AgentResponse, EmotionalState, MemoryId, SessionId,
};

const DEFAULT_MAX_SESSIONS: usize = 10_000;
const DEFAULT_TTL_SECS: u64 = 30 * 60; // 30 minutes
const WORKING_MEMORY_CAP: usize = 7;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Interaction {
    pub timestamp_unix_ms: u64,
    pub query: AgentQuery,
    pub response: AgentResponse,
    pub emotional_delta: EmotionalState,
}

#[derive(Debug, Clone)]
pub struct AgentSession {
    pub id: SessionId,
    pub created_at: Instant,
    pub last_active: Instant,
    pub emotional_state: EmotionalState,
    pub working_memory: Vec<MemoryId>,
    pub interaction_history: Vec<Interaction>,
    pub database: Option<String>,
}

impl AgentSession {
    pub fn touch(&mut self) {
        self.last_active = Instant::now();
    }

    pub fn set_working_memory(&mut self, ids: impl IntoIterator<Item = MemoryId>) {
        self.working_memory = ids.into_iter().take(WORKING_MEMORY_CAP).collect();
    }

    pub fn apply_emotional_delta(&mut self, delta: &EmotionalState, weight: f32) {
        self.emotional_state = self.emotional_state.apply_delta(delta, weight);
        self.touch();
    }
}

pub struct SessionManager {
    sessions: HashMap<SessionId, AgentSession>,
    max_sessions: usize,
    ttl: Duration,
}

impl Default for SessionManager {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_SESSIONS, Duration::from_secs(DEFAULT_TTL_SECS))
    }
}

impl SessionManager {
    pub fn new(max_sessions: usize, ttl: Duration) -> Self {
        Self {
            sessions: HashMap::new(),
            max_sessions: max_sessions.max(1),
            ttl,
        }
    }

    pub fn create_session(&mut self) -> SessionId {
        self.prune_inactive();
        while self.sessions.len() >= self.max_sessions {
            if let Some(oldest) = self
                .sessions
                .iter()
                .min_by_key(|(_, s)| s.last_active)
                .map(|(id, _)| id.clone())
            {
                self.sessions.remove(&oldest);
            } else {
                break;
            }
        }

        let id = generate_session_id();
        let now = Instant::now();
        self.sessions.insert(
            id.clone(),
            AgentSession {
                id: id.clone(),
                created_at: now,
                last_active: now,
                emotional_state: EmotionalState::default(),
                working_memory: Vec::new(),
                interaction_history: Vec::new(),
                database: None,
            },
        );
        id
    }

    pub fn get_session(&mut self, id: &SessionId) -> Option<&mut AgentSession> {
        self.prune_inactive();
        let session = self.sessions.get_mut(id)?;
        session.touch();
        Some(session)
    }

    pub fn get_session_ref(&self, id: &SessionId) -> Option<&AgentSession> {
        self.sessions.get(id)
    }

    pub fn update_emotional_state(&mut self, id: &SessionId, delta: EmotionalState) {
        if let Some(session) = self.sessions.get_mut(id) {
            session.apply_emotional_delta(&delta, 0.35);
        }
    }

    pub fn prune_inactive(&mut self) {
        let ttl = self.ttl;
        self.sessions
            .retain(|_, session| session.last_active.elapsed() <= ttl);
    }

    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Test helper: force `last_active` into the past.
    pub fn force_last_active_age(&mut self, id: &SessionId, age: Duration) {
        if let Some(session) = self.sessions.get_mut(id) {
            session.last_active = Instant::now()
                .checked_sub(age)
                .unwrap_or_else(Instant::now);
        }
    }
}

fn generate_session_id() -> SessionId {
    let mut rng = thread_rng();
    let a: u64 = rng.gen();
    let b: u64 = rng.gen();
    format!("sess-{a:016x}{b:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_and_get_session() {
        let mut mgr = SessionManager::default();
        let id = mgr.create_session();
        assert!(mgr.get_session(&id).is_some());
        assert_eq!(mgr.len(), 1);
    }

    #[test]
    fn prune_inactive_after_ttl() {
        let mut mgr = SessionManager::new(100, Duration::from_secs(30 * 60));
        let id = mgr.create_session();
        mgr.force_last_active_age(&id, Duration::from_secs(31 * 60));
        mgr.prune_inactive();
        assert!(mgr.get_session_ref(&id).is_none());
        assert_eq!(mgr.len(), 0);
    }

    #[test]
    fn emotional_state_updates() {
        let mut mgr = SessionManager::default();
        let id = mgr.create_session();
        mgr.update_emotional_state(
            &id,
            EmotionalState {
                valence: 1.0,
                arousal: 1.0,
                dominance: 1.0,
                relevance: 1.0,
            },
        );
        let session = mgr.get_session_ref(&id).unwrap();
        assert!(session.emotional_state.valence > 0.0);
        assert!(session.emotional_state.arousal > 0.0);
    }
}
