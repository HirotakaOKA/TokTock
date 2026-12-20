import fs from 'node:fs'
import path from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'

const header = 'ts\tphase\tdecision\twhy\tevidence\tresult'
const usage = 'usage: log <file> <phase> <decision> <why> <evidence> <result> | log --stdin <file>'
const safe = cell => {
  const s = cell.replace(/[\u0001-\u001f\u007f-\u009f\u2028\u2029]/g, ' ')
  return /^[\s\u0000-\u001f\ufeff]*[=+\-@]/u.test(s) ? "'" + s : s
}

async function lock(file) {
  for (let n = 0; n <= 100; n++) {
    try { return fs.openSync(file, 'wx', 0o600) }
    catch (err) {
      if (err.code !== 'EEXIST' || n === 100) throw err
      await wait(20)
    }
  }
}

function prepare(folder) {
  const root = path.parse(folder).root
  let current = root
  for (const name of folder.slice(root.length).split(path.sep).filter(Boolean)) {
    current = path.join(current, name)
    try { fs.mkdirSync(current, { mode: 0o700 }) }
    catch (e) { if (e.code !== 'EEXIST') throw e }
    const stat = fs.lstatSync(current)
    if (!stat.isDirectory() || stat.isSymbolicLink()) throw new Error('unsafe directory')
  }
}

function lastRow(fd, size) {
  let tabs = 0
  let pos = size - 1
  const buffer = Buffer.alloc(4096)
  while (pos > 0) {
    const count = Math.min(buffer.length, pos)
    pos -= count
    if (fs.readSync(fd, buffer, 0, count, pos) !== count) throw new Error('changed log')
    for (let i = count - 1; i >= 0; i--) {
      if (buffer[i] === 10) return tabs === 5
      if (buffer[i] === 9) tabs++
    }
  }
  return tabs === 5
}

async function append(file, cells) {
  const dest = path.resolve(file)
  const guard = dest + '.lock'
  prepare(path.dirname(dest))
  const held = await lock(guard)
  let fd
  try {
    const prev = fs.lstatSync(dest, { throwIfNoEntry: false })
    if (prev && (!prev.isFile() || prev.isSymbolicLink() || prev.nlink !== 1))
      throw new Error('unexpected file type')
    const c = fs.constants
    fd = fs.openSync(dest, c.O_RDWR | c.O_APPEND | (prev ? 0 : c.O_CREAT | c.O_EXCL)
      | (c.O_NOFOLLOW || 0), 0o600)
    const st = fs.fstatSync(fd)
    if (!st.isFile() || st.nlink !== 1 || (prev && (prev.ino !== st.ino || prev.dev !== st.dev)))
      throw new Error('changed destination')
    if (st.size) {
      const start = Buffer.alloc(header.length + 2)
      const end = Buffer.alloc(1)
      fs.readSync(fd, start, 0, start.length, 0)
      fs.readSync(fd, end, 0, 1, st.size - 1)
      if (start.toString().split(/\r?\n/)[0] !== header || end[0] !== 10 || !lastRow(fd,st.size))
        throw new Error('wrong header or incomplete final line')
    }
    const now = new Date().toISOString().slice(0, 19) + 'Z'
    const row = Buffer.from((st.size ? '' : header + '\n') + [now,...cells.map(safe)].join('\t') + '\n')
    if (fs.writeSync(fd, row) !== row.length) throw new Error('short write')
    fs.fsyncSync(fd)
  } finally {
    if (fd !== undefined) fs.closeSync(fd)
    const owner = fs.fstatSync(held)
    fs.closeSync(held)
    const current = fs.lstatSync(guard)
    if (owner.dev !== current.dev || owner.ino !== current.ino) throw new Error('lock replaced')
    fs.unlinkSync(guard)
  }
}

try {
  let [file, ...cells] = process.argv.slice(2)
  if (file === '--stdin') {
    if (cells.length !== 1) throw new Error(usage)
    file = cells[0]
    cells = JSON.parse(fs.readFileSync(0, 'utf8').replace(/^\uFEFF/,''))
  }
  if (!file?.trim() || !Array.isArray(cells) || cells.length !== 5 ||
      cells.some(v => typeof v !== 'string' || v.includes('\0'))) throw new Error(usage)
  await append(file, cells)
} catch (e) {
  console.error('log:', e instanceof SyntaxError ? 'invalid JSON input' : e.code || e.message)
  process.exitCode = 1
}
