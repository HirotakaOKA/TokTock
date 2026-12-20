// Also on Windows, resolve an external tool only from explicit, absolute PATH entries.
// The operator still has to trust those entries and the selected installation.
import fs from 'node:fs'
import path from 'node:path'

export function candidates(name, search, cwd, platform = process.platform) {
  if (!['gh', 'git', 'java'].includes(name)) throw new Error('Unknown tool')
  const windows = platform === 'win32'
  const paths = windows ? path.win32 : path.posix
  const result = []
  for (const component of search.split(paths.delimiter)) {
    const dir = windows ? component.replace(/^"([^"]+)"$/, '$1') : component
    if (!paths.isAbsolute(dir) || (windows && !/^[a-z]:[\\/]/i.test(dir))) continue
    if (!paths.relative(cwd, dir)) continue
    result.push(paths.join(dir, windows ? name + '.exe' : name))
  }
  return result
}

export function program(name) {
  const cwd = fs.realpathSync(process.cwd())
  for (const file of candidates(name, process.env.PATH || '', cwd)) {
    try {
      const real = fs.realpathSync(file)
      if (!path.relative(cwd, path.dirname(real)) || !fs.statSync(real).isFile()) continue
      fs.accessSync(real, fs.constants.X_OK)
      return file
    } catch {
      // A missing PATH item is normal.
    }
  }
  throw new Error('Missing trusted ' + name + ' on the absolute PATH')
}
