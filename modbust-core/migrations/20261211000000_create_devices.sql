CREATE TABLE devices (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    name                TEXT    NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(name)) > 0),
    host                TEXT    NOT NULL CHECK (length(host) > 0),
    port                INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    unit_id             INTEGER NOT NULL CHECK (unit_id BETWEEN 0 AND 255),
    response_timeout_ms INTEGER NOT NULL CHECK (response_timeout_ms > 0),
    created_at          TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at          TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
