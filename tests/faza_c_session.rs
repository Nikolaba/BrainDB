use std::time::Duration;

use BrainDB_NEW::agent::session::SessionManager;

#[test]
fn session_ttl_is_thirty_minutes() {
    let mut mgr = SessionManager::new(10, Duration::from_secs(30 * 60));
    let id = mgr.create_session();
    assert!(mgr.get_session(&id).is_some());

    mgr.force_last_active_age(&id, Duration::from_secs(29 * 60));
    mgr.prune_inactive();
    assert!(mgr.get_session_ref(&id).is_some());

    mgr.force_last_active_age(&id, Duration::from_secs(31 * 60));
    mgr.prune_inactive();
    assert!(mgr.get_session_ref(&id).is_none());
}
