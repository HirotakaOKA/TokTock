import { createReadStream, lstatSync } from 'node:fs'
import { createInterface } from 'node:readline'
import { parseArgs } from 'node:util'

function instant(value) {
  if (typeof value !== 'string' || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,3})?Z$/.test(value))
    throw new Error('expected a UTC date')
  const t = Date.parse(value)
  if (!Number.isFinite(t) || new Date(t).toISOString().slice(0,19) !== value.slice(0,19))
    throw new Error('invalid UTC date')
  return t
}

try {
  const {values, positionals} = parseArgs({allowPositionals:true,
    options:{at:{type:'string'},days:{type:'string',default:'7'}}})
  const [file,project,current,topic = ''] = positionals
  const now = values.at === undefined ? Date.now() : instant(values.at)
  if (!file || !project || !current || positionals.length > 4 || !/^[1-9]\d{0,5}$/.test(values.days))
    throw new Error('usage: history FILE PROJECT CURRENT_ID [TOPIC] [--at UTC] [--days N]')
  const from = now - Number(values.days) * 86400000
  if (!lstatSync(file).isFile()) throw new Error('expected a regular export')
  const lines = createInterface({input:createReadStream(file,{encoding:'utf8'}),crlfDelay:Infinity})
  const hits = []
  let line = 0
  for await (const raw of lines) {
    line++
    let row
    try { row = JSON.parse(line === 1 ? raw.replace(/^\uFEFF/,'') : raw) }
    catch { throw new Error('invalid JSON at line ' + line) }
    if (!row || !['project','id','text','at','kind'].every(k=>typeof row[k] === 'string') ||
        !row.id || !row.project || !row.kind) throw new Error('invalid fields at line ' + line)
    const t = instant(row.at)
    if (row.project === project && row.id !== current && row.kind === 'main' &&
        t >= from && t <= now && row.text.toLowerCase().includes(topic.toLowerCase()))
      hits.push({id:row.id, at: new Date(t).toISOString(), line})
  }
  hits.sort((a,b) => b.at.localeCompare(a.at) || b.line - a.line)
  console.log(JSON.stringify(hits))
} catch (e) {
  console.error('history:', e.code || e.message)
  process.exitCode = 2
}
