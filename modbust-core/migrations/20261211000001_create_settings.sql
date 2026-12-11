-- Small key/value store for remembered user preferences (last used function,
-- display format, ...). Values are free-form text owned by the frontend.
CREATE TABLE settings (
    key   TEXT PRIMARY KEY NOT NULL CHECK (length(key) > 0),
    value TEXT NOT NULL
);
