-- One request ledger per Master goal. No model inputs or outputs.
CREATE TABLE batch_usage(
    batch TEXT PRIMARY KEY,
    attempts INTEGER NOT NULL DEFAULT 0,
    totals TEXT
);
