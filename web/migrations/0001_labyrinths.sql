-- Every labyrinth there is. The id is the public half of its key, and there is nothing here
-- about whose it is. Created is in milliseconds since 1970.
CREATE TABLE labyrinths (
  id TEXT PRIMARY KEY,
  created INTEGER NOT NULL
) STRICT;
