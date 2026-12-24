
        CREATE TABLE IF NOT EXISTS progress_preferences (
            profile TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE,
            friends INTEGER NOT NULL, community INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS progress (
            profile TEXT REFERENCES profiles(id) ON DELETE CASCADE,
            game TEXT NOT NULL, run TEXT NOT NULL, snapshot TEXT NOT NULL, stamp INTEGER NOT NULL,
            PRIMARY KEY(profile, game)
        );
        CREATE INDEX IF NOT EXISTS progress_game ON progress(game, profile);
        CREATE TABLE IF NOT EXISTS challenges (
            id TEXT PRIMARY KEY, room TEXT REFERENCES rooms(id) ON DELETE CASCADE,
            game TEXT NOT NULL, metric TEXT NOT NULL, goal INTEGER NOT NULL,
            started INTEGER NOT NULL, closed INTEGER
        );
        CREATE UNIQUE INDEX IF NOT EXISTS challenge_open ON challenges(room) WHERE closed IS NULL;
        CREATE TABLE IF NOT EXISTS challenge_entries (
            challenge TEXT REFERENCES challenges(id) ON DELETE CASCADE,
            profile TEXT REFERENCES profiles(id) ON DELETE CASCADE,
            run TEXT NOT NULL, baseline INTEGER NOT NULL, score INTEGER NOT NULL DEFAULT 0,
            finished INTEGER, PRIMARY KEY(challenge, profile)
        );
        CREATE TABLE IF NOT EXISTS challenge_trophies (
            profile TEXT REFERENCES profiles(id) ON DELETE CASCADE, trophy TEXT NOT NULL,
            PRIMARY KEY(profile, trophy)
        );
    