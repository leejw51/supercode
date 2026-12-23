CREATE TABLE records(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    cwd TEXT NOT NULL,
    session INTEGER REFERENCES sessions(id),
    created INTEGER NOT NULL DEFAULT (unixepoch()),
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    mime TEXT,
    data BLOB
);
CREATE INDEX records_project ON records(cwd,created DESC,id DESC);
CREATE INDEX records_session ON records(cwd,session);
CREATE UNIQUE INDEX records_note ON records(cwd,title) WHERE kind='note';

CREATE VIRTUAL TABLE record_search USING fts5(title,body,content='records',content_rowid='id');
CREATE TRIGGER record_added AFTER INSERT ON records BEGIN
    INSERT INTO record_search(rowid,title,body) VALUES(new.id,new.title,new.body);
END;
CREATE TRIGGER record_removed AFTER DELETE ON records BEGIN
    INSERT INTO record_search(record_search,rowid,title,body) VALUES('delete',old.id,old.title,old.body);
END;
CREATE TRIGGER record_updated AFTER UPDATE ON records BEGIN
    INSERT INTO record_search(record_search,rowid,title,body) VALUES('delete',old.id,old.title,old.body);
    INSERT INTO record_search(rowid,title,body) VALUES(new.id,new.title,new.body);
END;

INSERT INTO records(cwd,kind,title,body) SELECT cwd,'note',name,body FROM notes;
CREATE TRIGGER note_added AFTER INSERT ON notes BEGIN
    DELETE FROM records WHERE kind='note' AND cwd=new.cwd AND title=new.name;
    INSERT INTO records(cwd,kind,title,body) VALUES(new.cwd,'note',new.name,new.body);
END;
CREATE TRIGGER note_changed AFTER UPDATE ON notes BEGIN
    UPDATE records SET title=new.name,body=new.body,created=unixepoch()
    WHERE kind='note' AND cwd=old.cwd AND title=old.name;
END;
CREATE TRIGGER note_removed AFTER DELETE ON notes BEGIN
    DELETE FROM records WHERE kind='note' AND cwd=old.cwd AND title=old.name;
END;

-- Older processes can still append packed events while the new release starts.
CREATE TABLE pending_events(event_id INTEGER PRIMARY KEY);
INSERT INTO pending_events SELECT rowid FROM events;
CREATE TRIGGER event_pending AFTER INSERT ON events BEGIN
    INSERT INTO pending_events VALUES(new.rowid);
END;
