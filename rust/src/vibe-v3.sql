-- Dependencies use the slot numbers from the original batch, even if the grid moves.
ALTER TABLE jobs ADD COLUMN slot INTEGER;
ALTER TABLE jobs ADD COLUMN prerequisites TEXT NOT NULL DEFAULT '[]';
