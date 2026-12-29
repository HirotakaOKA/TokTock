import fs from 'node:fs';
import path from 'node:path';
import { validateGraph } from './render-workflow-map.mjs';
const [graphPath,htmlPath,repositoryRoot]=process.argv.slice(2);
if(!graphPath||!htmlPath)throw new Error('Usage: node validate-workflow-map.mjs <graph.json> <output.html> [repository-root]');
const graph=JSON.parse(fs.readFileSync(graphPath,'utf8')); validateGraph(graph);
if(repositoryRoot){
  const absoluteRoot=path.resolve(repositoryRoot);
  for(const node of graph.nodes){
    const sourcePath=path.resolve(absoluteRoot,node.source.path);
    if(!fs.existsSync(sourcePath))throw new Error(`Missing source file for ${node.id}: ${node.source.path}`);
    const lineCount=fs.readFileSync(sourcePath,'utf8').split(/\r?\n/).length;
    if(node.source.line>lineCount)throw new Error(`Source line exceeds file length for ${node.id}: ${node.source.path}:${node.source.line}`);
  }
}
const html=fs.readFileSync(htmlPath,'utf8');
const checks=[
  ['template version',/data-template-version="2\.1\.1"/],['fragment root',/^<div id="papermark-source-map"/],['workflow region',/id="workflow-map"/],['dependency lens',/class="lens/],['inventory page',/data-page="dependencies"/],['inventory scope note',/id="inventory-note"/],['List view',/data-view="list"/],['Graph view',/data-view="graph"/],['copy source',/id="copy-source"/]
];
for(const [name,re] of checks)if(!re.test(html))throw new Error(`Missing ${name}`);
if(/__WORKFLOW_GRAPH_JSON__/.test(html))throw new Error('Unresolved graph marker');
if(/<\/?(?:html|head|body)(?:\s|>)/i.test(html)||/<!doctype/i.test(html))throw new Error('Output must remain an HTML fragment');
if(/(?:fetch|XMLHttpRequest|WebSocket)\s*\(/.test(html))throw new Error('Output contains a network call');
console.log(`ok: ${graph.workflows.length} workflows, ${graph.nodes.length} nodes, ${graph.edges.length} edges`);
