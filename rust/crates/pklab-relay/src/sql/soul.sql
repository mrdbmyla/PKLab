
        CREATE TABLE IF NOT EXISTS coop_soul_ready (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            PRIMARY KEY(session, player)
        );
        CREATE TABLE IF NOT EXISTS coop_soul_encounters (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            player TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
            area TEXT NOT NULL, label TEXT NOT NULL, species INTEGER NOT NULL, status TEXT NOT NULL,
            PRIMARY KEY(session, player, area)
        );
        CREATE TABLE IF NOT EXISTS coop_soul_runs (
            session TEXT PRIMARY KEY REFERENCES coop_sessions(id) ON DELETE CASCADE,
            planned INTEGER NOT NULL DEFAULT 0, started INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS coop_soul_zones (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            area TEXT NOT NULL, players TEXT NOT NULL,
            PRIMARY KEY(session, area)
        );
        CREATE TABLE IF NOT EXISTS coop_soul_rules (
            session TEXT PRIMARY KEY REFERENCES coop_sessions(id) ON DELETE CASCADE,
            rules TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS coop_soul_buried (
            session TEXT NOT NULL REFERENCES coop_sessions(id) ON DELETE CASCADE,
            area TEXT NOT NULL,
            PRIMARY KEY(session, area)
        );
    