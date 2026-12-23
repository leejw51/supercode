ALTER TABLE records ADD COLUMN tags TEXT NOT NULL DEFAULT '';
ALTER TABLE records ADD COLUMN hashtags TEXT;
CREATE INDEX untagged ON records(id) WHERE hashtags IS NULL;
CREATE TRIGGER reindex_tags AFTER UPDATE OF title,body ON records
BEGIN UPDATE records SET hashtags=NULL WHERE id=new.id; END;
DROP TRIGGER record_updated;
CREATE TRIGGER record_updated AFTER UPDATE OF title,body ON records BEGIN
    INSERT INTO record_search(record_search,rowid,title,body) VALUES('delete',old.id,old.title,old.body);
    INSERT INTO record_search(rowid,title,body) VALUES(new.id,new.title,new.body);
END;
