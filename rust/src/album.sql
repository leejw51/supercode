CREATE TABLE assets(
    guid TEXT PRIMARY KEY, name TEXT NOT NULL, mime TEXT NOT NULL,
    bytes INTEGER NOT NULL, tags TEXT NOT NULL, created INTEGER NOT NULL DEFAULT(unixepoch()),
    text TEXT
);
CREATE INDEX recent_assets ON assets(created DESC);
CREATE VIRTUAL TABLE pages USING fts5(text,content='');
CREATE TABLE chapters(page INTEGER PRIMARY KEY, guid TEXT NOT NULL REFERENCES assets(guid));
CREATE INDEX book_pages ON chapters(guid);
