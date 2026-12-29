import fs from 'node:fs';
import path from 'node:path';

const [repositoryRoot, graphPath, outputPath] = process.argv.slice(2);
if (!repositoryRoot || !graphPath || !outputPath) {
  throw new Error('Usage: node build-symbol-index.mjs <repository-root> <workflow-graph.json> <inventory.json>');
}

const root = path.resolve(repositoryRoot);
const graph = JSON.parse(fs.readFileSync(graphPath, 'utf8'));
const excluded = new Set(['node_modules', '.git', 'dist', 'build', '.next', 'coverage', 'generated', 'vendor']);
const extensions = new Set(['.ts', '.tsx', '.js', '.jsx', '.mjs', '.cjs']);
const files = [];

function walk(directory) {
  for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
    if (entry.isDirectory() && excluded.has(entry.name)) continue;
    const absolute = path.join(directory, entry.name);
    if (entry.isDirectory()) walk(absolute);
    else if (extensions.has(path.extname(entry.name))) files.push(absolute);
  }
}
walk(root);

const relative = (absolute) => path.relative(root, absolute).replace(/\\/g, '/');
const lineAt = (text, offset) => text.slice(0, offset).split(/\r?\n/).length;
const symbolId = (sourcePath, name, line) => `${sourcePath}:${line}:${name}`;
const symbols = [];
const symbolByFileAndName = new Map();
const importsByFile = new Map();

function matchingBrace(text, start) {
  let depth = 0, quote = '', escaped = false;
  for (let i = start; i < text.length; i++) {
    const c = text[i];
    if (quote) {
      if (escaped) escaped = false;
      else if (c === '\\') escaped = true;
      else if (c === quote) quote = '';
      continue;
    }
    if (c === '"' || c === "'" || c === '`') { quote = c; continue; }
    if (c === '{') depth++;
    if (c === '}' && --depth === 0) return i;
  }
  return text.length - 1;
}

for (const absolute of files) {
  const sourcePath = relative(absolute);
  const text = fs.readFileSync(absolute, 'utf8');
  const imports = new Map();
  for (const match of text.matchAll(/import\s+(?:type\s+)?\{([^}]+)\}\s+from\s+['"]([^'"]+)['"]/g)) {
    for (const part of match[1].split(',')) {
      const [imported, local = imported] = part.trim().split(/\s+as\s+/);
      if (local) imports.set(local.trim(), { imported: imported.trim(), specifier: match[2] });
    }
  }
  importsByFile.set(sourcePath, imports);
  const candidates = [];
  for (const match of text.matchAll(/(?:export\s+)?(?:async\s+)?function\s+([A-Za-z_$][\w$]*)\s*\([^)]*\)\s*\{/g)) candidates.push({ name: match[1], kind: 'function', offset: match.index, brace: text.indexOf('{', match.index) });
  for (const match of text.matchAll(/(?:export\s+)?const\s+([A-Za-z_$][\w$]*)\s*=/g)) {
    const tail=text.slice(match.index+match[0].length,match.index+match[0].length+4000);
    const arrow=tail.indexOf('=>');
    const semicolon=tail.indexOf(';');
    if(arrow<0||(semicolon>=0&&semicolon<arrow))continue;
    const brace=text.indexOf('{',match.index+match[0].length+arrow+2);
    if(brace>=0)candidates.push({ name: match[1], kind: 'function', offset: match.index, brace });
  }
  for (const match of text.matchAll(/(?:export\s+)?class\s+([A-Za-z_$][\w$]*)[^\{]*\{/g)) candidates.push({ name: match[1], kind: 'class', offset: match.index, brace: text.indexOf('{', match.index) });
  for (const candidate of candidates) {
    const line = lineAt(text, candidate.offset);
    const end = matchingBrace(text, candidate.brace);
    const body = text.slice(candidate.brace + 1, end);
    const id = symbolId(sourcePath, candidate.name, line);
    const symbol = { id, name: candidate.name, kind: candidate.kind, source: { path: sourcePath, line }, calls: [], workflowIds: [] };
    const seen = new Set();
    for (const call of body.matchAll(/(?<![.\w$])([A-Za-z_$][\w$]*)\s*\(/g)) {
      const name = call[1];
      if (!['if','for','while','switch','catch','function','return','typeof'].includes(name) && !seen.has(name)) { seen.add(name); symbol.calls.push({ name }); }
    }
    symbols.push(symbol);
    const key = `${sourcePath}#${candidate.name}`;
    if (!symbolByFileAndName.has(key)) symbolByFileAndName.set(key, id);
  }
}

function resolveImport(fromPath, specifier) {
  let base;
  if (specifier.startsWith('.')) base = path.posix.normalize(path.posix.join(path.posix.dirname(fromPath), specifier));
  else if (specifier.startsWith('@documenso/')) {
    const [, packageName, ...rest] = specifier.split('/');
    base = path.posix.join('packages', packageName, ...rest);
  } else if (specifier.startsWith('~/')) base = path.posix.join('apps/remix/app', specifier.slice(2));
  else return null;
  const choices = [...extensions].flatMap(ext => [`${base}${ext}`, `${base}/index${ext}`]);
  return choices.find(candidate => files.some(file => relative(file) === candidate)) || null;
}

const edges = [];
for (const symbol of symbols) {
  const imports = importsByFile.get(symbol.source.path) || new Map();
  for (const call of symbol.calls) {
    let target = symbolByFileAndName.get(`${symbol.source.path}#${call.name}`);
    if (!target && imports.has(call.name)) {
      const imported = imports.get(call.name);
      const targetFile = resolveImport(symbol.source.path, imported.specifier);
      if (targetFile) target = symbolByFileAndName.get(`${targetFile}#${imported.imported}`);
    }
    if (target && target !== symbol.id) edges.push({ from: symbol.id, to: target, type: 'CALLS' });
  }
}

const symbolById = new Map(symbols.map(s => [s.id, s]));
const normalize = (value) => value.replace(/[^A-Za-z0-9_$]/g, '').replace(/(?:Route|Handler)$/,'').toLowerCase();
for (const node of graph.nodes) {
  const candidates = symbols.filter(s => s.source.path === node.source.path);
  const labelName = node.label.match(/[A-Za-z_$][\w$]*/)?.[0] || '';
  const matched = candidates.find(s => normalize(s.name) === normalize(labelName)) || candidates.find(s => Math.abs(s.source.line - node.source.line) <= 3);
  if (matched) matched.workflowIds.push(...node.workflowIds);
}
let changed = true;
while (changed) {
  changed = false;
  for (const edge of edges) {
    const caller = symbolById.get(edge.from), callee = symbolById.get(edge.to);
    for (const workflowId of caller.workflowIds) if (!callee.workflowIds.includes(workflowId)) { callee.workflowIds.push(workflowId); changed = true; }
  }
}
for (const symbol of symbols) symbol.workflowIds = [...new Set(symbol.workflowIds)].sort();

const callers = Object.fromEntries(symbols.map(s => [s.id, []]));
for (const edge of edges) callers[edge.to].push(edge.from);
const inventory = {
  generatedAt: new Date().toISOString(),
  scope: { filesScanned: files.length, symbolsDiscovered: symbols.length, resolvedCallEdges: edges.length, language: 'JavaScript/TypeScript lexical index' },
  symbols: symbols.map(({ calls, ...symbol }) => ({ ...symbol, callerIds: callers[symbol.id], calleeIds: edges.filter(e => e.from === symbol.id).map(e => e.to) })),
  edges
};
fs.writeFileSync(outputPath, JSON.stringify(inventory, null, 2), 'utf8');
console.log(`${outputPath}: ${symbols.length} symbols, ${edges.length} resolved calls`);
