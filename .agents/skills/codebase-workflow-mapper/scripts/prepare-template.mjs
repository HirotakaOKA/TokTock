import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const target = path.join(here, '..', 'assets', 'workflow-map-template.html');
let html = fs.readFileSync(target, 'utf8');
html = html.replace(/const graph=\{repository:[\s\S]*?const nodeWorkflow=\{\};/, 'const graph=/*__WORKFLOW_GRAPH_JSON__*/;\n      const nodeWorkflow={};');
if (!html.includes('/*__WORKFLOW_GRAPH_JSON__*/')) throw new Error('Could not install graph marker');
fs.writeFileSync(target, html, 'utf8');
