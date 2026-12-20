import { setTimeout as delay } from "node:timers/promises";
import { parseArgs as parseNode } from "node:util";
import {
  GhGitHubReader,
  WatcherQueryError,
  discoverStack,
  resolveContext,
} from "./github.ts";
import {
  runQueued,
  runSimple,
  statusQueryVerdict,
  verdictFactory,
  type WatchClock,
} from "./policy.ts";
import { renderJson, renderPretty } from "./render.ts";
import type * as T from "./types.ts";
import { nonEmpty, parsePrNumber } from "./types.ts";
export interface CliOptions {
  readonly base?: string;
  readonly owner: string | null;
  readonly repo: string | null;
  readonly pr: T.PrNumber | null;
  readonly mode: T.WatchMode;
  readonly stackPrs: readonly T.PrNumber[];
  readonly statusOnly: boolean;
  readonly pretty: boolean;
  readonly polling: T.PollingOptions;
}
const usage = `watch-pr --live --owner OWNER --repo REPO (--pr N | --queued-stack --stack-prs N,N)
  [--stack | --queued-stack --base TRUNK] [--interval SECONDS] [--sweep-interval SECONDS]
  [--timeout SECONDS] [--max-query-errors N] [--allow-draft] [--status-only] [--pretty]
Queries GitHub via an existing authorized gh installation. No writes. STATUS is observation only.
Use a bounded timeout for unattended runs. A fixed queue is ordered bottom to top.`;
function positive(text: string, zero = false): number {
  if (!/^[0-9]+(?:[.][0-9]+)?$/.test(text) || !Number.isFinite(Number(text)) ||
      Number(text) > 2147483 || (Number(text) < 0.01 && !(zero && Number(text) === 0)))
    throw new Error("invalid duration");
  return Number(text);
}
function pr(text: string) {
  if (!/^#?[0-9]+$/.test(text)) throw new Error("invalid PR number");
  return parsePrNumber(Number(text.replace(/^#/,"")));
}
export function parseArgs(argv: readonly string[], live: boolean): CliOptions {
  const { values: v, tokens } = parseNode({ args: [...argv], tokens: true,
    options: {
      base:{type:"string"},live:{type:"boolean"}, owner:{type:"string"},repo:{type:"string"},pr:{type:"string"},
      stack:{type:"boolean"}, "queued-stack":{type:"boolean"}, "stack-prs":{type:"string"},
      interval:{type:"string"}, "sweep-interval":{type:"string"}, timeout:{type:"string"},
      "max-query-errors":{type:"string"}, "status-only":{type:"boolean"},
      "allow-draft":{type:"boolean"}, pretty:{type:"boolean"}
    }});
  const opts = tokens.filter(t => t.kind === "option").map(t => t.name);
  if (new Set(opts).size !== opts.length || (v.stack && v["queued-stack"]) ||
      (v["stack-prs"] !== undefined && !v["queued-stack"])) throw new Error("ambiguous options");
  const ids = v["stack-prs"] === undefined ? [] : v["stack-prs"].split(",").map(s => pr(s.trim()));
  const seed = v.pr === undefined ? null : pr(v.pr);
  if (new Set(ids).size !== ids.length || (seed && ids.length && seed !== ids[0])) throw new Error("ambiguous PRs");
  const limit = Number(v["max-query-errors"] ?? "5");
  if (!Number.isSafeInteger(limit) || limit <= 0) throw new Error("query budget");
  if (live && (!v.live || !v.owner || !v.repo || !(seed || ids.length) ||
      !/^[A-Za-z0-9][A-Za-z0-9-]*$/.test(v.owner) || !/^[A-Za-z0-9_.-]+$/.test(v.repo) ||
      /^\.{1,2}$/.test(v.repo))) throw new Error("missing live scope");
  if (v.base !== undefined && (!v.base.trim() || v.base !== v.base.trim() || v.stack))
    throw new Error("use --base for a single PR or a fixed queue");
  if (live && v["queued-stack"] && (!v.base || !ids.length)) throw new Error("missing frozen queue or base");
  return {base:v.base,owner:v.owner ?? null,repo:v.repo ?? null,pr:seed,stackPrs:ids,
    mode:v["queued-stack"] ? "queued-stack" : v.stack ? "stack" : "single",
    statusOnly:!!v["status-only"], pretty:!!v.pretty, polling:{
      interval:positive(v.interval ?? "60"),sweepInterval:positive(v["sweep-interval"] ?? "300"),
      timeout:positive(v.timeout ?? "0",true),maxQueryErrors:v["status-only"]?1:limit,allowDraft:!!v["allow-draft"]}};
}
export interface CliRuntime {
  readonly reader: T.GitHubReader;
  readonly clock: WatchClock;
  readonly stdout: (value: string) => void;
  readonly stderr: (value: string) => void;
}
function realRuntime(): CliRuntime {
  return {
    reader: new GhGitHubReader(),
    clock: {
      now: () => performance.now() / 1_000,
      observedAt: () => new Date().toISOString(),
      sleep: async (seconds) => {
        await delay(seconds * 1_000);
      },
    },
    stdout: (value) => process.stdout.write(value.replace(/[\x00-\x08\x0b-\x1f\x7f-\x9f]/g, " ")),
    stderr: (value) => process.stderr.write(value),
  };
}
export async function main(
  argv: readonly string[],
  runtime: CliRuntime = realRuntime()
): Promise<number> {
  let options: CliOptions;
  try {
    if (argv.length === 1 && ["--help","-h"].includes(argv[0])) { runtime.stdout(usage+"\n"); return 0; }
    options = parseArgs(argv, runtime.reader instanceof GhGitHubReader);
  } catch (error) {
    runtime.stderr(usage + "\n");
    return 64;
  }
  if (runtime.reader instanceof GhGitHubReader) {
    runtime.reader.expectedBase = options.base;
    runtime.reader.single = options.mode === "single";
  }
  const render = options.pretty ? renderPretty : renderJson;
  const emit = (verdict: T.ProgressVerdict): void =>
    runtime.stdout(render(verdict));
  let contexts: T.NonEmpty<T.PrContext>;
  try {
    const seed = await resolveContext({
      reader: runtime.reader,
      owner: options.owner,
      repo: options.repo,
      pr: options.pr ?? options.stackPrs[0] ?? null,
    });
    contexts =
      nonEmpty(options.stackPrs.map((number) => ({ ...seed, number }))) ??
      (options.mode === "single"
        ? [seed]
        : await discoverStack(runtime.reader, seed));
  } catch (error) {
    if (!(error instanceof WatcherQueryError)) throw error;
    const verdict = statusQueryVerdict(
      verdictFactory(runtime.clock, options.mode),
      1,
      error.failure
    );
    runtime.stdout(render(verdict));
    return verdict.exitCode;
  }
  const dependencies = { reader: runtime.reader, clock: runtime.clock, emit };
  const verdict =
    options.mode === "queued-stack" && !options.statusOnly
      ? await runQueued({ dependencies, contexts, options: options.polling })
      : await runSimple({
          dependencies,
          contexts,
          mode: options.mode,
          statusOnly: options.statusOnly,
          options: options.polling,
        });
  runtime.stdout(render(verdict));
  return verdict.exitCode;
}
