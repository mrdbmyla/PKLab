CREATE TABLE IF NOT EXISTS direct_message_sequence (
                      singleton INTEGER PRIMARY KEY CHECK(singleton = 1), last_id INTEGER NOT NULL
                  )