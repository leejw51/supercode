-- Adopt existing unversioned queues, including databases opened only by SSH.
CREATE TABLE IF NOT EXISTS ssh_terminals(
    id TEXT PRIMARY KEY, position INTEGER, config TEXT NOT NULL, cwd TEXT
);
CREATE TABLE IF NOT EXISTS ssh_view(
    singleton INTEGER PRIMARY KEY CHECK(singleton=1), page TEXT, layout TEXT
);
CREATE TABLE IF NOT EXISTS scrollback(
    seq INTEGER PRIMARY KEY AUTOINCREMENT, stream TEXT NOT NULL, body BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS scrollback_stream ON scrollback(stream,seq);
CREATE TABLE IF NOT EXISTS scrollback_epoch(version INTEGER NOT NULL);
INSERT INTO scrollback_epoch SELECT 0 WHERE NOT EXISTS(SELECT 1 FROM scrollback_epoch);
CREATE TABLE IF NOT EXISTS jobs(
    batch TEXT, terminal TEXT, state TEXT, step INTEGER DEFAULT 0,
    seq INTEGER DEFAULT 0, updated INTEGER DEFAULT(unixepoch()), PRIMARY KEY(batch,terminal)
);
CREATE TABLE IF NOT EXISTS events(
    batch TEXT, terminal TEXT, seq INTEGER, state TEXT, step INTEGER, created INTEGER DEFAULT(unixepoch())
);
CREATE TRIGGER IF NOT EXISTS transitions AFTER UPDATE ON jobs BEGIN
    INSERT INTO events(batch,terminal,seq,state,step)
    VALUES(new.batch,new.terminal,new.seq,new.state,new.step);
END;
