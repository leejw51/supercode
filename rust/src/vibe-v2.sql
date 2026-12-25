CREATE TABLE master_goals(batch TEXT PRIMARY KEY, goal TEXT NOT NULL);
CREATE TABLE node_context(
    batch TEXT NOT NULL, terminal TEXT NOT NULL, assignment TEXT, inventory TEXT,
    verified_at INTEGER, check_label TEXT,
    PRIMARY KEY(batch,terminal),
    FOREIGN KEY(batch,terminal) REFERENCES jobs(batch,terminal) ON DELETE CASCADE
);
CREATE INDEX node_verified ON node_context(terminal,verified_at DESC) WHERE verified_at IS NOT NULL;
