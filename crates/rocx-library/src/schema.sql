CREATE TABLE IF NOT EXISTS blobs (
    sha256 TEXT PRIMARY KEY NOT NULL,
    data BYTEA NOT NULL
);
CREATE TABLE IF NOT EXISTS documents (
    id TEXT PRIMARY KEY NOT NULL,
    original TEXT NOT NULL REFERENCES blobs(sha256),
    head BIGINT NOT NULL
);
-- Each successful revision is also the durable receipt for its write request.
CREATE TABLE IF NOT EXISTS revisions (
    seq BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    document TEXT NOT NULL REFERENCES documents(id) DEFERRABLE INITIALLY DEFERRED,
    name TEXT NOT NULL,
    sha256 TEXT NOT NULL REFERENCES blobs(sha256),
    request_id TEXT NOT NULL UNIQUE,
    fingerprint TEXT NOT NULL,
    UNIQUE (document, seq)
);
-- PostgreSQL requires both tables to exist before adding this circular reference.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_catalog.pg_constraint
        WHERE conrelid = 'documents'::regclass AND conname = 'documents_head_revision'
    ) THEN
        ALTER TABLE documents ADD CONSTRAINT documents_head_revision
            FOREIGN KEY (id, head) REFERENCES revisions(document, seq);
    END IF;
END;
$$;
CREATE INDEX IF NOT EXISTS documents_by_head ON documents(head);
