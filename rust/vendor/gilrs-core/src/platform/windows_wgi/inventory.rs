pub fn connect<K: Eq, V>(
    active: &mut Vec<(K, V)>,
    id: K,
    read: impl FnOnce() -> Option<V>,
) -> Option<()> {
    if active.iter().any(|(key, _)| *key == id) {
        return None;
    }
    active.push((id, read()?));
    Some(())
}

pub fn reconcile<K: Eq, V, T>(
    active: &mut Vec<(K, V)>,
    snapshot: &[(K, T)],
    mut disconnected: impl FnMut(&K, &V),
) {
    active.retain(|(id, state)| {
        let present = snapshot.iter().any(|(key, _)| key == id);
        if !present {
            disconnected(id, state);
        }
        present
    });
}
