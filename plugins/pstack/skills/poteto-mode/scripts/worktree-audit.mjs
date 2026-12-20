// Read-only inventory. No fetch, prune, remote calls, transcript search or deletion.
import { program } from '../../../programs.mjs'
import fs from 'node:fs'
import path from 'node:path'
import { spawnSync } from 'node:child_process'
import { parseArgs } from 'node:util'

const help = 'usage: worktree-audit [-b|--base REF] [--json] [--evidence FILE] [repo-path]'
const env = {...process.env, GIT_OPTIONAL_LOCKS:'0', GIT_TERMINAL_PROMPT:'0',
  GIT_NO_LAZY_FETCH:'1', GIT_ALLOW_PROTOCOL:'', GIT_NO_REPLACE_OBJECTS:'1'}
for (const key of ['GIT_DIR','GIT_WORK_TREE','GIT_INDEX_FILE','GIT_COMMON_DIR','GIT_OBJECT_DIRECTORY',
  'GIT_ALTERNATE_OBJECT_DIRECTORIES','GIT_CONFIG_COUNT','GIT_CONFIG_PARAMETERS']) delete env[key]

function git(root, args, allowed=[0], input=undefined) {
  const p = spawnSync(program('git'), ['--no-pager','--no-optional-locks','-c','core.fsmonitor=false',
    '-c','core.hooksPath=/dev/null','-C',root,...args],
    {env, input, encoding:'buffer', windowsHide:true, timeout:30000, maxBuffer:16*1024*1024})
  if (p.error || !allowed.includes(p.status)) throw new Error('unable to inspect ' + args[0])
  if (p.status) return null
  return new TextDecoder('utf-8',{fatal:true}).decode(p.stdout)
}

function resolve(root, ref) {
  return git(root, ['rev-parse','--verify','--quiet','--end-of-options',ref+'^{commit}'], [0,1])?.trim()
}

function inventory(root) {
  return git(root,['worktree','list','--porcelain','-z']).split('\0\0').filter(Boolean).map(line=>{
    const row = Object.create(null)
    for (const item of line.split('\0').filter(Boolean)) {
      const i = item.indexOf(' ')
      row[i<0?item:item.slice(0,i)] = i<0 ? true : item.slice(i+1)
    }
    return row
  })
}

function size(root) {
  const dirs=[root]
  let bytes=0
  while (dirs.length) {
    const dir=dirs.pop()
    for (const name of fs.readdirSync(dir)) {
      if (name === '.git') continue
      const item=path.join(dir,name)
      const stat=fs.lstatSync(item)
      if (stat.isSymbolicLink()) continue
      if (stat.isDirectory()) dirs.push(item)
      else if (stat.isFile()) bytes+=stat.size
    }
  }
  return bytes
}

function classify(item, index, base, facts) {
  const root=item.worktree
  const branch=item.branch?.replace(/^refs\/heads\//,'')
  const entry={path:root, head:item.HEAD, branch:branch??null, size:null, age:null,
    merged:'?',dirty:'unknown',remote:'?',pr:'?',chat:'?',bucket:'hold-unknown',reasons:[]}
  const why = entry.reasons
  if (index===0) why.push('main-worktree')
  if (item.detached || !branch) why.push('detached-or-bare')
  if (Object.hasOwn(item,'locked') || Object.hasOwn(item,'prunable')) why.push('locked-or-missing')
  try {
    if (!root || !item.HEAD || !fs.lstatSync(root).isDirectory() || resolve(root,'HEAD')!==item.HEAD)
      throw new Error()
    const dest = git(root,['rev-parse','--show-toplevel']).replace(/\r?\n$/,'')
    if (fs.realpathSync(root)!==fs.realpathSync(dest)) throw new Error()
    entry.size=size(root)
    const timestamp = Number(git(root,['log','-1','--format=%ct','HEAD']).trim())
    entry.age=Math.floor((Date.now()/1000-timestamp)/86400)
    entry.merged=git(root,['merge-base','--is-ancestor',item.HEAD,base],[0,1])===null?'no':'YES'
    if (entry.merged !== 'YES') why.push('not-merged-or-squashed')
    // Do not recurse into nested worktrees or run configured clean filters while reporting status.
    if (git(root,['ls-files','--stage','-z']).split('\0').some(s=>s.startsWith('160000 '))) {
      why.push('submodule')
      return entry
    }
    const tracked=git(root,['ls-files','-z'])
    if (tracked) {
      const attrs=git(root,['check-attr','-z','--stdin','filter'],[0],Buffer.from(tracked)).split('\0')
      if (attrs.pop()!=='' || attrs.length%3!==0 || attrs.length!==(tracked.split('\0').length-1)*3)
        throw new Error('incomplete attributes')
      for (let i=2;i<attrs.length;i+=3) {
        if (!['unspecified','unset'].includes(attrs[i])) {
          why.push('filter-requires-manual-review')
          return entry
        }
      }
    }
    const rows=git(root,['status','--porcelain=v1','--no-renames','-z','--untracked-files=all',
      '--ignored=matching','--ignore-submodules=all']).split('\0').filter(Boolean)
    const unknown=rows.filter(x=>x.startsWith('?? ')).length
    const ignored=rows.filter(x=>x.startsWith('!! ')).length
    const wip=rows.length-unknown-ignored
    entry.dirty = rows.length ? 'wip:'+wip+',scratch:'+unknown+',ignored:'+ignored : 'clean'
    if (wip) why.push('wip')
    if (unknown) why.push('untracked')
    if (ignored) why.push('ignored')
    const remote = branch && resolve(root,'refs/remotes/origin/'+branch)
    entry.remote = !remote?'missing':remote===item.HEAD?'same-local-ref':'different-local-ref'
    if (remote!==item.HEAD) why.push('remote-unconfirmed')
    const matching = facts.filter(x=>x.path===root)
    if (matching.length!==1 || matching[0].head!==item.HEAD || matching[0].base!==base) why.push('missing-or-ambiguous-evidence')
    else {
      const e=matching[0]
      entry.pr = ['merged','open','draft','closed','none'].includes(e.pr)?e.pr:'?'
      entry.chat = typeof e.lastChat==='string'?e.lastChat:'?'
      if (e.pinned!==false || e.active!==false || e.owned!==true) why.push('in-use-or-owner-unknown')
      if (e.fresh!==true) why.push('stale-or-unknown')
      if (entry.pr !== 'merged') why.push('pr-not-confirmed-merged')
      if (entry.chat!=='none') {
        const t=Date.parse(entry.chat)
        if (!/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,3})?Z$/.test(entry.chat) ||
            !Number.isFinite(t) || new Date(t).toISOString().slice(0,19)!==entry.chat.slice(0,19) ||
            Date.now()-t<7*86400000) why.push('recent-or-unknown-chat')
      }
    }
    if (resolve(root,'HEAD')!==item.HEAD) why.push('head-changed')
    if (branch && git(root,['symbolic-ref','-q','--short','HEAD'],[0,1])?.trim()!==branch)
      why.push('branch-changed')
    entry.bucket=why.length?'hold':'review'
  } catch { why.push('inspection-incomplete') }
  return entry
}

function run() {
  const {positionals,values,tokens} = parseArgs({tokens:true,allowPositionals:true,options:{
    base:{type:'string',short:'b'}, json:{type:'boolean'}, help:{type:'boolean',short:'h'}, evidence:{type:'string'}}})
  const options=tokens.filter(t=>t.kind==='option').map(t=>t.name)
  if (new Set(options).size!==options.length || (values.help && (positionals.length || options.length>1)))
    throw new TypeError(help)
  if (values.help) {console.log(help); return}
  if (positionals.length>1 || values.base?.startsWith('-') || values.base==='') throw new TypeError(help)
  const root=path.resolve(positionals[0] ?? '.')
  const choices = values.base?[values.base]:['origin/HEAD','origin/main','origin/master']
  let base
  for (const choice of choices) {
    base=resolve(root,choice)
    if (base) break
  }
  if (!base) throw new Error('base unavailable. Supply -b REF')
  if (values.evidence!==undefined && (!values.evidence || !fs.lstatSync(values.evidence).isFile()))
    throw new TypeError('expected an evidence file')
  const facts=values.evidence?JSON.parse(fs.readFileSync(values.evidence,'utf8').replace(/^\uFEFF/,'')):[]
  if (!Array.isArray(facts) || facts.some(f=>!f || Array.isArray(f) || typeof f!=='object')) throw new TypeError('invalid evidence')
  const items=inventory(root)
  if (!items.length) throw new Error('no worktrees')
  const rows=items.map((item,i)=>classify(item,i,base,facts)).sort((a,b)=>(b.size??-1)-(a.size??-1))
  if (values.json) console.log(JSON.stringify({base,rows}))
  else {
    console.error('local base',base,'/ advisory only / bytes and days')
    console.log('SIZE\tAGE\tMERGED\tDIRTY\tREMOTE\tPR\tLAST_CHAT\tBUCKET\tWORKTREE\tREASONS')
    for (const r of rows) {
      console.log([r.size,r.age,r.merged,r.dirty,r.remote,r.pr,r.chat,r.bucket,r.path,r.reasons.join(',')]
        .map(v=>String(v??'?').replace(/[\x00-\x1f\x7f]/g,ch=>JSON.stringify(ch).slice(1,-1))).join('\t'))
    }
  }
  if (rows.some(r=>r.bucket==='hold-unknown')) process.exitCode=1
}

try { run() }
catch (e) {
  console.error('worktree-audit:',e instanceof SyntaxError?'invalid evidence':e.code || e.message)
  process.exitCode=e instanceof TypeError || e instanceof SyntaxError ? 2 : 1
}
