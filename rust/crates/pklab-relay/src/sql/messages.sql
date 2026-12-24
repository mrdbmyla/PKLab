
        CREATE TABLE IF NOT EXISTS profile_avatars (
            profile TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
            species INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS direct_messages (
            id INTEGER PRIMARY KEY,
            peer_a TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            peer_b TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            sender TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            at INTEGER NOT NULL, body TEXT NOT NULL, nonce TEXT NOT NULL,
            CHECK(peer_a < peer_b), CHECK(sender IN (peer_a, peer_b)),
            UNIQUE(peer_a, peer_b, sender, nonce)
        );
        CREATE INDEX IF NOT EXISTS direct_pair ON direct_messages(peer_a, peer_b, id DESC);
        CREATE INDEX IF NOT EXISTS direct_recipient_b ON direct_messages(peer_b, id);
        CREATE INDEX IF NOT EXISTS direct_sender ON direct_messages(sender, at);
        CREATE TABLE IF NOT EXISTS direct_reads (
            profile TEXT REFERENCES profiles(id) ON DELETE CASCADE,
            peer TEXT REFERENCES profiles(id) ON DELETE CASCADE,
            last_id INTEGER NOT NULL, PRIMARY KEY(profile, peer)
        );
        CREATE TABLE IF NOT EXISTS direct_forget (
            peer_a TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            peer_b TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            after INTEGER NOT NULL, PRIMARY KEY(peer_a, peer_b), CHECK(peer_a < peer_b)
        );
    