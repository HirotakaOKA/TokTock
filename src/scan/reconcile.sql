INSERT OR IGNORE INTO affected SELECT session_key FROM records
 WHERE provider='codex' AND event_key IN dirty;

INSERT OR IGNORE INTO changed_requests SELECT request_key FROM records
 WHERE event_key IN dirty AND request_key IS NOT NULL;

UPDATE records SET chosen=0 WHERE event_key IN dirty AND chosen=1;

UPDATE records AS r SET chosen=1,covered=0,conflict=EXISTS(
  SELECT 1 FROM records c WHERE c.event_key=r.event_key AND c.id<>r.id
   AND c.finalized=r.finalized AND c.time_ms IS r.time_ms
   AND (c.input_uncached,c.output,c.cache_read,c.cache_write,c.reasoning)
     <> (r.input_uncached,r.output,r.cache_read,r.cache_write,r.reasoning)
)
WHERE id IN (
  SELECT (SELECT c.id FROM records c WHERE c.event_key=d.event_key
    ORDER BY c.finalized DESC, c.quality IN ('confirmed','derived') DESC,
    c.time_ms DESC, c.model<>'unknown' DESC, c.model_from_turn, c.agent<>'unknown' DESC,
    c.parent_key IS NOT NULL DESC, c.project_key IS NOT NULL DESC, c.ordinal DESC,c.revision LIMIT 1)
  FROM dirty d
);

-- An early chunk may have only a request ID. Never merge different message IDs.
UPDATE records SET covered=0 WHERE chosen=1 AND event_key IN (
 SELECT event_key FROM records WHERE request_key IN changed_requests
);
INSERT INTO merged
WITH links AS (
 SELECT p.id AS pending, MIN(other.event_key) AS response, COUNT(DISTINCT other.event_key) AS n
 FROM changed_requests AS changed
 JOIN records p ON p.event_key=changed.request_key AND p.chosen=1
 JOIN records other ON other.request_key=changed.request_key AND other.event_key<>other.request_key
 GROUP BY p.id
)
SELECT p.id,r.id,n,p.finalized>r.finalized FROM links
 JOIN records p ON p.id=links.pending
 JOIN records r ON r.event_key=links.response AND r.chosen=1;

UPDATE records SET covered=1 WHERE id IN (
 SELECT CASE WHEN prefer_pending THEN identified ELSE pending END FROM merged WHERE alternatives=1
);
UPDATE records SET covered=2 WHERE id IN (SELECT pending FROM merged WHERE alternatives>1);
DELETE FROM merged;
DELETE FROM changed_requests;

UPDATE records AS s SET covered=CASE
 WHEN EXISTS (
  SELECT 1 FROM records r WHERE r.session_key=s.session_key AND r.kind='record' AND r.chosen=1
    AND (s.session_key NOT IN anonymous OR s.source_id=r.source_id)
    AND r.epoch=s.epoch AND r.endpoint=s.endpoint AND r.total=s.total
 ) THEN 1
 WHEN s.endpoint IS NOT NULL AND EXISTS (
  SELECT 1 FROM records r WHERE r.session_key=s.session_key AND r.kind='record' AND r.chosen=1
    AND (s.session_key NOT IN anonymous OR s.source_id=r.source_id)
    AND r.epoch=s.epoch AND r.endpoint>s.endpoint-s.total AND r.endpoint-r.total<s.endpoint
 ) THEN 2
 ELSE 0 END
WHERE s.chosen=1 AND s.kind IN ('snapshot','increment') AND s.session_key IN affected;

DELETE FROM dirty;
-- Reserve exact interval matches before considering less certain pairs.
INSERT INTO unmatched
 SELECT r.id,r.session_key,r.source_id,r.epoch,r.total,r.output,r.time_ms,r.endpoint
 FROM records r WHERE r.chosen=1 AND r.kind='record' AND r.session_key IN affected
 AND EXISTS (
  SELECT 1 FROM records s WHERE s.session_key=r.session_key AND s.chosen=1
  AND (s.session_key NOT IN anonymous OR s.source_id=r.source_id)
  AND s.kind IN ('increment','snapshot') AND s.covered=0 AND s.epoch=r.epoch
  AND (r.endpoint IS NULL OR s.endpoint IS NULL)
 )
 AND NOT EXISTS (
  SELECT 1 FROM records s WHERE s.session_key=r.session_key AND s.chosen=1
  AND (s.session_key NOT IN anonymous OR s.source_id=r.source_id)
  AND s.kind IN ('increment','snapshot') AND s.covered=1 AND s.epoch=r.epoch
  AND s.endpoint=r.endpoint AND s.total=r.total
 );
