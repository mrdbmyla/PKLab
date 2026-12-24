
        CREATE TABLE IF NOT EXISTS coop_trades (
            ordinal INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE,
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            first TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            second TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            inviter TEXT, phase TEXT NOT NULL DEFAULT 'open', revision INTEGER NOT NULL DEFAULT 0,
            offers TEXT NOT NULL DEFAULT '{}', ready TEXT NOT NULL DEFAULT '[]', done TEXT NOT NULL DEFAULT '[]',
            created REAL NOT NULL DEFAULT 0
        )
    