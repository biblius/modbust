-- Saved requests of a device. They go away together with it. The register
-- format is free-form text owned by the frontend, like the settings.
CREATE TABLE request_templates (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id     INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    name          TEXT    NOT NULL COLLATE NOCASE CHECK (length(trim(name)) > 0),
    function_code INTEGER NOT NULL CHECK (function_code BETWEEN 1 AND 127),
    start_address INTEGER NOT NULL CHECK (start_address BETWEEN 0 AND 65535),
    quantity      INTEGER NOT NULL CHECK (quantity BETWEEN 1 AND 65535),
    columns       INTEGER NOT NULL CHECK (columns BETWEEN 1 AND 65535),
    format        TEXT    NOT NULL CHECK (length(format) > 0),
    created_at    TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at    TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE (device_id, name)
);
