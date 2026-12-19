INSERT OR IGNORE INTO affected SELECT session_key FROM records
 WHERE provider='codex' AND event_key IN dirty;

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
    c.time_ms DESC, c.model<>'unknown' DESC, c.ordinal DESC,c.revision LIMIT 1)
  FROM dirty d
);

UPDATE records AS s SET covered=CASE
 WHEN EXISTS (
  SELECT 1 FROM records r WHERE r.session_key=s.session_key AND r.kind='record' AND r.chosen=1
    AND r.epoch=s.epoch AND r.endpoint=s.endpoint AND r.total=s.total
 ) THEN 1
 WHEN EXISTS (
  SELECT 1 FROM records r WHERE r.session_key=s.session_key AND r.kind='record' AND r.chosen=1
    AND r.total=s.total AND r.output=s.output
    AND (r.endpoint IS NULL OR s.endpoint IS NULL)
    AND r.epoch=s.epoch
    AND (r.time_ms IS NULL OR s.time_ms IS NULL OR r.time_ms BETWEEN s.time_ms-5000 AND s.time_ms+5000)
 ) THEN 1
 WHEN s.endpoint IS NOT NULL AND EXISTS (
  SELECT 1 FROM records r WHERE r.session_key=s.session_key AND r.kind='record' AND r.chosen=1
    AND r.epoch=s.epoch AND r.endpoint>s.endpoint-s.total AND r.endpoint-r.total<s.endpoint
 ) THEN 2
 ELSE 0 END
WHERE s.chosen=1 AND s.kind IN ('snapshot','increment') AND s.session_key IN affected;

DELETE FROM dirty;
DELETE FROM affected;
