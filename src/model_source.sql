ALTER TABLE records ADD COLUMN model_from_turn INTEGER NOT NULL DEFAULT 0
    CHECK(model_from_turn IN (0,1));
DROP VIEW usage;
CREATE VIEW usage AS SELECT provider,session_key,event_key,parent_key,project_key,agent,
  time_ms,model,input_uncached,cache_read,cache_write,output,reasoning,original_total,total,
  CASE WHEN conflict=1 THEN 'partial' ELSE quality END AS quality,kind,model_from_turn
FROM records WHERE chosen=1 AND covered=0;
PRAGMA user_version=4;
