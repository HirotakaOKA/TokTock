use super::Progress;
use crate::{
    collectors,
    domain::{Event, Provider},
};
use anyhow::{Result, ensure};
use rusqlite::{Connection, params};
use std::io::{BufRead, BufReader, Read};

const MAX_LINE: usize = 8 * 1024 * 1024;
const MAX_DECOMPRESSED: u64 = 4 * 1024 * 1024 * 1024;

pub(super) fn process(
    db: &Connection,
    source: i64,
    provider: Provider,
    reader: impl Read,
    progress: &mut Progress,
    mut hash: blake3::Hasher,
    compressed: bool,
) -> Result<u64> {
    let mut reader = BufReader::with_capacity(64 * 1024, reader);
    let mut insert = db.prepare_cached(include_str!("save.sql"))?;
    let mut line = Vec::with_capacity(8192);
    let mut parsed = 0u64;
    let mut partial = 0u64;
    let mut oversize_restore = None;
    loop {
        let buf = reader.fill_buf()?;
        if buf.is_empty() {
            break;
        }
        let end = buf.iter().position(|&c| c == b'\n');
        let n = end.map_or(buf.len(), |i| i + 1);
        partial += n as u64;
        parsed += n as u64;
        ensure!(
            !compressed || parsed <= MAX_DECOMPRESSED,
            "The decompressed log exceeds the size limit."
        );
        if partial > MAX_LINE as u64 {
            if oversize_restore.is_none() {
                oversize_restore = Some(hash.clone());
                hash.update(&line);
                line.clear();
            }
            hash.update(&buf[..n]);
        } else {
            line.extend_from_slice(&buf[..n]);
        }
        reader.consume(n);
        if end.is_none() {
            continue;
        }
        progress.lines += 1;
        progress.committed += partial;
        partial = 0;
        if oversize_restore.take().is_some() {
            progress.issues.oversized += 1;
            continue;
        }
        hash.update(&line);
        let bytes = line.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&line);
        if let Some(event) =
            collectors::parse(provider, bytes, &mut progress.cursor, &mut progress.issues)
        {
            save(&mut insert, source, progress.lines, &event)?;
        }
        line.clear();
    }
    progress.pending = partial > 0;
    progress.prefix = oversize_restore
        .unwrap_or(hash)
        .finalize()
        .to_hex()
        .to_string();
    Ok(parsed)
}

fn save(stmt: &mut rusqlite::Statement<'_>, source: i64, ordinal: u64, e: &Event) -> Result<()> {
    let revision = blake3::hash(&serde_json::to_vec(e)?).to_hex();
    let t = e.tokens;
    stmt.execute(params![
        source,
        ordinal,
        e.provider.name(),
        e.event_key,
        e.session_key,
        e.parent_key,
        e.project_key,
        e.agent,
        e.time_ms,
        e.model,
        t.input_uncached,
        t.cache_read,
        t.cache_write,
        t.output,
        t.reasoning,
        e.original_total,
        e.quality.name(),
        e.kind.name(),
        e.finalized,
        e.epoch,
        e.endpoint,
        revision.as_str(),
        e.request_key,
        e.model_from_turn
    ])?;
    Ok(())
}
