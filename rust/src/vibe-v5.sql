-- Only approved, batch-scoped data crosses a dependency edge.
CREATE TABLE handoffs(
    batch TEXT NOT NULL,
    sender TEXT NOT NULL,
    recipient TEXT NOT NULL,
    payload TEXT NOT NULL,
    created INTEGER NOT NULL DEFAULT(unixepoch()),
    PRIMARY KEY(batch,sender,recipient),
    FOREIGN KEY(batch,sender) REFERENCES jobs(batch,terminal) ON DELETE CASCADE,
    FOREIGN KEY(batch,recipient) REFERENCES jobs(batch,terminal) ON DELETE CASCADE
);
