
        CREATE TABLE IF NOT EXISTS crashes (
            signature TEXT PRIMARY KEY, kind TEXT NOT NULL, message TEXT NOT NULL, stack TEXT NOT NULL,
            version TEXT NOT NULL, platform TEXT NOT NULL, count INTEGER NOT NULL,
            first_at REAL NOT NULL, last_at REAL NOT NULL
        );
        CREATE INDEX IF NOT EXISTS crash_last ON crashes(last_at);
        CREATE TABLE IF NOT EXISTS crash_seen (
            signature TEXT REFERENCES crashes(signature) ON DELETE SET NULL,
            player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            last_at REAL NOT NULL, recent TEXT NOT NULL, UNIQUE(signature, player)
        );
        CREATE INDEX IF NOT EXISTS crash_player ON crash_seen(player, last_at);
        CREATE INDEX IF NOT EXISTS crash_seen_last ON crash_seen(last_at);
    