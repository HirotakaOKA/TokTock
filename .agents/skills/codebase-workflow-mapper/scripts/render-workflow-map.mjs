import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const allowedKinds = new Set(['workflow','component','hook','function','method','class','route','middleware','event','state','table','query','policy','external-service','test','branch','gap','command']);
const allowedSystems = new Set(['client','server','database','worker','external','tooling']);
const allowedEdges = new Set(['CALLS','RENDERS','TRIGGERS','HANDLES_REQUEST','READS','WRITES','SENDS_TO','RECEIVES_FROM','UPDATES_STATE','TESTS','AUTHORIZED_BY']);

export function validateGraph(g) {
  const errors=[];
  if (!g?.repository?.name || !g?.repository?.revision) errors.push('repository name and revision are required');
  const coverage=g?.repository?.coverage;
  if (!coverage || !['complete','representative-subset'].includes(coverage.mode)) errors.push('valid repository.coverage is required');
  if (!Array.isArray(g.workflows)||!g.workflows.length) errors.push('at least one workflow is required');
  if (!Array.isArray(g.nodes)||!g.nodes.length) errors.push('nodes must be a non-empty array');
  if (!Array.isArray(g.edges)) errors.push('edges must be an array');
  const ids=new Set();
  for(const n of g.nodes||[]){
    if(!n.id||ids.has(n.id)) errors.push(`duplicate or absent node id: ${n.id}`); else ids.add(n.id);
    if(!allowedKinds.has(n.kind)) errors.push(`unsupported node kind: ${n.kind}`);
    if(!allowedSystems.has(n.system)) errors.push(`unsupported node system: ${n.system}`);
    if(!n.source?.path||path.isAbsolute(n.source.path)||/^([a-z]+:|\\|\/)/i.test(n.source.path)) errors.push(`invalid source path: ${n.id}`);
    if(!Number.isInteger(n.source?.line)||n.source.line<1) errors.push(`invalid source line: ${n.id}`);
  }
  const workflowIds=new Set();
  for(const w of g.workflows||[]){
    if(!w.id||workflowIds.has(w.id)) errors.push(`duplicate or absent workflow id: ${w.id}`); else workflowIds.add(w.id);
    if(!Array.isArray(w.stages)||!w.stages.length) errors.push(`workflow has no stages: ${w.id}`);
    for(const s of w.stages||[]) for(const id of [...(s.operationNodeIds||[]),...(s.branchNodeIds||[])]) if(!ids.has(id)) errors.push(`stage ${s.id} references absent node ${id}`);
  }
  const edgeIds=new Set();
  for(const e of g.edges||[]){
    if(!e.id||edgeIds.has(e.id)) errors.push(`duplicate or absent edge id: ${e.id}`); else edgeIds.add(e.id);
    if(!ids.has(e.from)||!ids.has(e.to)) errors.push(`edge ${e.id} has absent endpoint`);
    if(!allowedEdges.has(e.type)) errors.push(`unsupported edge type: ${e.type}`);
  }
  if(coverage && coverage.mappedWorkflowCount!==g.workflows?.length) errors.push('mappedWorkflowCount does not match workflows length');
  if(errors.length) throw new Error(errors.join('\n'));
}

function category(type,toKind){
  if(type==='AUTHORIZED_BY')return 'auth'; if(['READS','WRITES'].includes(type))return 'data';
  if(['SENDS_TO','RECEIVES_FROM'].includes(type))return 'external'; if(['TRIGGERS','HANDLES_REQUEST','UPDATES_STATE'].includes(type))return 'async';
  if(type==='TESTS')return 'test'; if(toKind==='gap')return 'gap'; return 'control';
}
function compact(g){
  const nodes=Object.fromEntries(g.nodes.map(n=>[n.id,{label:n.label,kind:n.kind,system:n.system,source:n.source,detail:n.detail||''}]));
  return {repository:{...g.repository,generatedAt:g.repository.generatedAt||new Date().toISOString()},externalContext:g.externalContext||[],workflows:g.workflows.map(w=>({id:w.id,label:w.label,summary:w.summary,stages:w.stages.map(s=>[s.label,s.system,[...(s.operationNodeIds||[])],[...(s.branchNodeIds||[])]])})),nodes,edges:g.edges.map(e=>({from:e.from,to:e.to,type:e.type,category:category(e.type,nodes[e.to]?.kind)})),inventory:g.inventory||null};
}
function safeJson(v){return JSON.stringify(v).replace(/&/g,'\\u0026').replace(/</g,'\\u003c').replace(/>/g,'\\u003e').replace(/\u2028/g,'\\u2028').replace(/\u2029/g,'\\u2029');}

export function render(graph,template){validateGraph(graph);const marker='/*__WORKFLOW_GRAPH_JSON__*/';if((template.match(/\/\*__WORKFLOW_GRAPH_JSON__\*\//g)||[]).length!==1)throw new Error('Template must contain exactly one graph marker');const out=template.replace(marker,safeJson(compact(graph)));if(out.includes(marker))throw new Error('Unresolved graph marker');return out;}

if(process.argv[1]===fileURLToPath(import.meta.url)){
  const [input,output,inventoryPath]=process.argv.slice(2); if(!input||!output)throw new Error('Usage: node render-workflow-map.mjs <graph.json> <output.html> [inventory.json]');
  const here=path.dirname(fileURLToPath(import.meta.url));
  const graph=JSON.parse(fs.readFileSync(input,'utf8'));
  if(inventoryPath) graph.inventory=JSON.parse(fs.readFileSync(inventoryPath,'utf8'));
  const template=fs.readFileSync(path.join(here,'..','assets','workflow-map-template.html'),'utf8');
  fs.writeFileSync(output,render(graph,template),'utf8');
  console.log(output);
}
