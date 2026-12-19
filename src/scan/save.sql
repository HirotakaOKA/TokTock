INSERT INTO records(source_id,ordinal,provider,event_key,session_key,parent_key,project_key,agent,
 time_ms,model,input_uncached,cache_read,cache_write,output,reasoning,original_total,
 quality,kind,finalized,epoch,endpoint,revision,request_key,model_from_turn)
VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
ON CONFLICT(source_id,event_key) DO UPDATE SET
 ordinal=excluded.ordinal,session_key=excluded.session_key,parent_key=excluded.parent_key,
 project_key=excluded.project_key,agent=excluded.agent,time_ms=excluded.time_ms,model=excluded.model,
 input_uncached=excluded.input_uncached,cache_read=excluded.cache_read,
 cache_write=excluded.cache_write,output=excluded.output,reasoning=excluded.reasoning,
 original_total=excluded.original_total,quality=excluded.quality,kind=excluded.kind,
 finalized=excluded.finalized,epoch=excluded.epoch,endpoint=excluded.endpoint,revision=excluded.revision,
 request_key=COALESCE(excluded.request_key,records.request_key),
 model_from_turn=excluded.model_from_turn
WHERE (excluded.finalized,excluded.quality IN ('confirmed','derived'),
       excluded.kind='record' AND excluded.time_ms IS records.time_ms AND excluded.model_from_turn=0 AND excluded.model<>'unknown',
       excluded.ordinal)
  >= (records.finalized,records.quality IN ('confirmed','derived'),
      records.kind='record' AND excluded.time_ms IS records.time_ms AND records.model_from_turn=0 AND records.model<>'unknown',
      records.ordinal)
