-- The inboxes each MCP token may add entries to.
CREATE TABLE mcp_token_inboxes (
    token_id bigint NOT NULL REFERENCES mcp_tokens (id) ON DELETE CASCADE,
    inbox_handle text NOT NULL REFERENCES inboxes (handle) ON DELETE CASCADE,
    PRIMARY KEY (token_id, inbox_handle)
);
