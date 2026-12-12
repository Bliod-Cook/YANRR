-- An episode's transcript survives changes of model or service. Never copy enclosure URLs or API keys.
CREATE TABLE transcriptions (
    entry_id bigint NOT NULL REFERENCES entries (id) ON DELETE CASCADE,
    source_hash bytea NOT NULL,
    status text NOT NULL,
    endpoint_hash bytea NOT NULL,
    remote_id text,
    started_at timestamptz NOT NULL DEFAULT now(),
    due_at timestamptz DEFAULT now(),
    result jsonb,
    PRIMARY KEY (entry_id, source_hash)
);
CREATE INDEX transcriptions_due ON transcriptions (due_at) WHERE due_at IS NOT NULL;
