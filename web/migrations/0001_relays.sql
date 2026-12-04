CREATE TABLE relay (
    id TEXT PRIMARY KEY,
    owner TEXT NOT NULL,
    name TEXT NOT NULL,
    host TEXT NOT NULL,
    port INTEGER NOT NULL CHECK (port BETWEEN 1024 AND 65535),
    created_at INTEGER NOT NULL,
    UNIQUE (owner, host, port)
);
CREATE INDEX relay_owner_created ON relay (owner, created_at DESC);
