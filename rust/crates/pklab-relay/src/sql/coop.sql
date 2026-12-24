
        CREATE TABLE IF NOT EXISTS coop_name_colors (
            player TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
            color TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS coop_sessions (
            id TEXT PRIMARY KEY, host TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            guest TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            game TEXT NOT NULL, rom TEXT NOT NULL, nonce TEXT NOT NULL,
            joined INTEGER NOT NULL DEFAULT 0, closed INTEGER NOT NULL DEFAULT 0,
            revision INTEGER NOT NULL DEFAULT 0, closed_at REAL NOT NULL DEFAULT 0,
            host_saved INTEGER NOT NULL DEFAULT 0, guest_saved INTEGER NOT NULL DEFAULT 0,
            UNIQUE(host, nonce), CHECK(host <> guest)
        );
        CREATE INDEX IF NOT EXISTS coop_sessions_guest ON coop_sessions(guest);
        CREATE TABLE IF NOT EXISTS coop_members (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            seat INTEGER NOT NULL CHECK(seat IN (2, 3)),
            joined INTEGER NOT NULL DEFAULT 0, saved INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(session, player), UNIQUE(session, seat)
        );
        CREATE INDEX IF NOT EXISTS coop_members_player ON coop_members(player, session);
        CREATE TABLE IF NOT EXISTS coop_links (
            id TEXT PRIMARY KEY, session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            left_player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            right_player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            UNIQUE(session, left_player, right_player)
        );
        CREATE TABLE IF NOT EXISTS coop_checkpoints (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            revision INTEGER NOT NULL, event TEXT NOT NULL,
            PRIMARY KEY(session, revision), UNIQUE(session, event)
        );
        CREATE TABLE IF NOT EXISTS coop_positions (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            sequence INTEGER NOT NULL, received REAL NOT NULL,
            zone INTEGER, x INTEGER, height INTEGER, z INTEGER, facing INTEGER,
            PRIMARY KEY(session, player)
        );
    