//! Structured agent observation/action hooks.

pub use voxide_agent::Snapshot;

pub fn set_ready() {
    voxide_host::agent_set_ready();
}

pub fn publish(snap: &Snapshot) {
    voxide_host::agent_publish(snap);
}

pub fn set_item_name(id: u8, name: &str) {
    voxide_host::agent_set_item_name(id, name);
}
