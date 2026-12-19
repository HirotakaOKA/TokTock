PRAGMA application_id = 0x544F4B54;
CREATE TABLE sources(
  id INTEGER PRIMARY KEY,
  path_key TEXT UNIQUE NOT NULL,
  root_key TEXT NOT NULL,
  provider TEXT NOT NULL CHECK(provider IN ('codex','claude_code')),
  identity TEXT NOT NULL DEFAULT '', bytes INTEGER NOT NULL DEFAULT 0,
  modified_ns INTEGER NOT NULL DEFAULT 0,
  committed INTEGER NOT NULL DEFAULT 0 CHECK(committed>=0),
  prefix TEXT NOT NULL DEFAULT '',
  cursor TEXT NOT NULL DEFAULT '{}',
  issues TEXT NOT NULL DEFAULT '{}',
  pending INTEGER NOT NULL DEFAULT 0,
  lines INTEGER NOT NULL DEFAULT 0,
  parser INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE records(
  id INTEGER PRIMARY KEY,
  source_id INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
  ordinal INTEGER NOT NULL,
  provider TEXT NOT NULL,
  event_key TEXT NOT NULL,
  session_key TEXT NOT NULL,
  parent_key TEXT,
  project_key TEXT,
  agent TEXT NOT NULL CHECK(agent IN ('root','child','unknown')),
  time_ms INTEGER,
  model TEXT NOT NULL,
  input_uncached INTEGER NOT NULL CHECK(input_uncached>=0),
  cache_read INTEGER NOT NULL CHECK(cache_read>=0),
  cache_write INTEGER NOT NULL CHECK(cache_write>=0),
  output INTEGER NOT NULL CHECK(output>=0),
  reasoning INTEGER NOT NULL CHECK(reasoning BETWEEN 0 AND output),
  original_total INTEGER,
  total INTEGER GENERATED ALWAYS AS (input_uncached+cache_read+cache_write+output) STORED,
  quality TEXT NOT NULL CHECK(quality IN ('confirmed','derived','partial','unknown')),
  kind TEXT NOT NULL CHECK(kind IN ('record','snapshot','increment','assistant')),
  finalized INTEGER NOT NULL, epoch INTEGER NOT NULL, endpoint INTEGER,
  revision TEXT NOT NULL,
  chosen INTEGER NOT NULL DEFAULT 0,
  covered INTEGER NOT NULL DEFAULT 0,
  conflict INTEGER NOT NULL DEFAULT 0,
  UNIQUE(source_id,event_key)
) STRICT;

CREATE TABLE collection (
  id INTEGER PRIMARY KEY CHECK(id=1),
  as_of_ms INTEGER NOT NULL, last_success_ms INTEGER,
  stats TEXT NOT NULL
) STRICT;
CREATE UNIQUE INDEX canonical ON records(event_key) WHERE chosen=1;
CREATE INDEX copies ON records(event_key);
CREATE INDEX calendar ON records(time_ms) WHERE chosen=1 AND covered=0;
CREATE INDEX thread ON records(session_key,kind,epoch,endpoint) WHERE chosen=1;
CREATE VIEW usage AS SELECT provider,session_key,event_key,parent_key,project_key,agent,
  time_ms,model,input_uncached,cache_read,cache_write,output,reasoning,original_total,total,
  CASE WHEN conflict=1 THEN 'partial' ELSE quality END AS quality,kind
FROM records WHERE chosen=1 AND covered=0;
PRAGMA user_version = 1;
