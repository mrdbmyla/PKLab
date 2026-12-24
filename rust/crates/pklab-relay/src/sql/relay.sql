
                CREATE TABLE IF NOT EXISTS profiles (
                    id TEXT PRIMARY KEY, credential TEXT UNIQUE NOT NULL, nickname TEXT NOT NULL,
                    seen INTEGER NOT NULL DEFAULT 0, game TEXT, team TEXT
                );
                CREATE TABLE IF NOT EXISTS friends (
                    sender TEXT REFERENCES profiles(id), recipient TEXT REFERENCES profiles(id),
                    accepted INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(sender, recipient)
                );
                CREATE INDEX IF NOT EXISTS friends_recipient ON friends(recipient);
                CREATE TABLE IF NOT EXISTS rooms (
                    id TEXT PRIMARY KEY, name TEXT NOT NULL, owner TEXT REFERENCES profiles(id),
                    invite TEXT UNIQUE NOT NULL
                );
                CREATE TABLE IF NOT EXISTS members (
                    room TEXT REFERENCES rooms(id) ON DELETE CASCADE,
                    profile TEXT REFERENCES profiles(id), PRIMARY KEY(room, profile)
                );
                CREATE INDEX IF NOT EXISTS members_profile ON members(profile);
                CREATE TABLE IF NOT EXISTS messages (
                    id INTEGER PRIMARY KEY, room TEXT REFERENCES rooms(id) ON DELETE CASCADE,
                    sender TEXT REFERENCES profiles(id), at INTEGER NOT NULL, body TEXT, shiny TEXT,
                    nonce TEXT NOT NULL, UNIQUE(room, sender, nonce)
                );
                CREATE INDEX IF NOT EXISTS messages_room ON messages(room, id DESC);
                CREATE TABLE IF NOT EXISTS blocks (
                    blocker TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                    blocked TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                    PRIMARY KEY(blocker, blocked)
                );
                CREATE INDEX IF NOT EXISTS blocks_blocked ON blocks(blocked, blocker);
                CREATE TABLE IF NOT EXISTS reports (
                    id INTEGER PRIMARY KEY, reporter TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                    target TEXT NOT NULL, nickname TEXT, at INTEGER NOT NULL, reason TEXT NOT NULL,
                    room TEXT, excerpt TEXT
                );
                CREATE INDEX IF NOT EXISTS reports_reporter ON reports(reporter, at);
                CREATE TABLE IF NOT EXISTS short_codes (
                    profile TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE, code TEXT UNIQUE NOT NULL
                );
            