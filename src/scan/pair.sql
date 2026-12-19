-- Keep each time search on the pool index, including the missing-time fallback.
WITH candidates AS NOT MATERIALIZED (
    SELECT id,time_ms FROM unmatched
    WHERE session_key=?1 AND epoch=?2 AND total=?3 AND output=?4
      AND (endpoint IS NULL OR ?5 IS NULL)
      AND (session_key NOT IN anonymous OR source_id=?7)
)
DELETE FROM unmatched WHERE id=CASE
  WHEN ?6 IS NULL THEN (SELECT id FROM candidates ORDER BY time_ms NULLS LAST,id LIMIT 1)
  ELSE COALESCE(
    (SELECT id FROM candidates WHERE time_ms=?6 ORDER BY id LIMIT 1),
    (SELECT id FROM candidates WHERE time_ms BETWEEN ?6-5000 AND ?6+5000
     ORDER BY ABS(time_ms-?6),time_ms,id LIMIT 1),
    (SELECT id FROM candidates WHERE time_ms IS NULL ORDER BY id LIMIT 1)
  )
END;
