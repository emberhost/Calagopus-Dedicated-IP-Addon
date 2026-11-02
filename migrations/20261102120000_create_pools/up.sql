CREATE TABLE dev_andyishereboi_dedicatedallocationpool_pools (
    id BIGSERIAL PRIMARY KEY,
    server_uuid UUID NOT NULL REFERENCES servers (uuid) ON DELETE CASCADE,
    ip INET NOT NULL,
    ip_alias VARCHAR(255),
    port_ranges JSONB NOT NULL,
    port_start INTEGER NOT NULL,
    port_end INTEGER NOT NULL,
    allocation_limit INTEGER NOT NULL DEFAULT 0,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    created TIMESTAMP NOT NULL DEFAULT NOW(),
    updated TIMESTAMP NOT NULL DEFAULT NOW(),
    CONSTRAINT dev_andyishereboi_dedicatedallocationpool_pools_server_ip_uq
        UNIQUE (server_uuid, ip)
);

CREATE INDEX dev_andyishereboi_dedicatedallocationpool_pools_server_idx
    ON dev_andyishereboi_dedicatedallocationpool_pools (server_uuid);
