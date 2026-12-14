ALTER TABLE mcp_token_inboxes
    ADD COLUMN can_read boolean NOT NULL DEFAULT false,
    ADD COLUMN can_add boolean NOT NULL DEFAULT false,
    ADD COLUMN can_edit boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT edit_requires_read CHECK (NOT can_edit OR can_read);

UPDATE mcp_token_inboxes SET can_add = true;

-- Snapshot the old scope. New inboxes always require an explicit grant.
INSERT INTO mcp_token_inboxes (token_id, inbox_handle, can_read)
SELECT t.id, i.handle, true FROM mcp_tokens t JOIN inboxes i ON i.user_id = t.user_id
WHERE 'inboxes:read' = ANY(t.scopes)
ON CONFLICT (token_id, inbox_handle) DO UPDATE SET can_read = true;

UPDATE mcp_tokens SET scopes = array_remove(scopes, 'inboxes:read')
WHERE 'inboxes:read' = ANY(scopes);

ALTER TABLE inbox_entries
    ADD COLUMN revision integer NOT NULL DEFAULT 1,
    ADD COLUMN seen_revision integer NOT NULL DEFAULT 1,
    ADD COLUMN updated_at timestamptz;
