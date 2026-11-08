CREATE TABLE dev_andyishereboi_dedicatedallocationpool_budgets (
    server_uuid UUID PRIMARY KEY REFERENCES servers (uuid) ON DELETE CASCADE,
    base_limit INTEGER NOT NULL,
    reserved_limit INTEGER NOT NULL DEFAULT 0,
    updated TIMESTAMP NOT NULL DEFAULT NOW()
);
