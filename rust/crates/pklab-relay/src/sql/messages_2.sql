CREATE TRIGGER IF NOT EXISTS direct_messages_monotone
                  AFTER INSERT ON direct_messages BEGIN
                      UPDATE direct_message_sequence SET last_id = max(last_id + 1, NEW.id)
                      WHERE singleton = 1;
                      UPDATE direct_messages
                      SET id = (SELECT last_id FROM direct_message_sequence WHERE singleton = 1)
                      WHERE id = NEW.id
                      AND id < (SELECT last_id FROM direct_message_sequence WHERE singleton = 1);
                  END