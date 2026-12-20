#!/usr/bin/env node
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";
import { stopWorker } from "./kill.ts";
import { shortName } from "./lean/ir.ts";
import { messageOf } from "./run.ts";

const USAGE = `Usage: statechart SPEC.tla [--config FILE] [--view FILE --trust-view] [--out DIR]
       statechart FILE.lean THEOREM [--allow-lake] [--view FILE --trust-view] [--tactics] [--out DIR]

Checks SPEC.tla with TLC and draws its state graph as Mermaid, or elaborates FILE.lean and
compiles THEOREM's lemma dependency graph and proof tree to Mermaid flowcharts.
  --config FILE  TLC config (TLA+ only). Default: SPEC.cfg beside the spec.
  --view FILE    A module supplying plain-English labels, titles, and grouping.
                 TLA+ exports: state(vars), step(action, from, to), group(vars), colors, title.
                 state() returns a string for a flat chart, an array for parent states, or an
                 object for regions. colors gives each group blue, orange, purple, yellow,
                 teal, tan, or pink.
                 Lean exports: title, lemma(info), group(info), branch(info), caseLabel(tag, info).
  --trust-view   Run code from the reviewed local --view module. Requires --view.
  --allow-lake   Allow reviewed Lake package setup in a scratch copy (Lean only).
  --tactics      Show raw Lean tactic lines inside proof-tree boxes (Lean only).
  --out DIR      Output folder (must be new or empty).
                 TLA+ default: SPEC-chart. Lean default: <short-theorem>-proof beside FILE.lean.
Exit code: 0 when every rule holds or the proof is clean, 1 when a rule breaks or the proof has
an audit finding (sorry, error, open goal, native computation, or non-standard axiom), 2 on
tool/check error, 130 or 143 on SIGINT or SIGTERM. Only 0 and 1 confirm a complete result. Inspect the folder after any interruption or write error.`;

if (process.argv.length === 3 && ["--help", "-h"].includes(process.argv[2])) {
  console.log(USAGE);
  process.exit(0);
}

let stop: NodeJS.Signals | undefined;
const stopped = new Promise<void>((resolve) => {
  for (const name of ["SIGINT", "SIGTERM"] as const)
    process.on(name, () => {
      stop ??= name;
      resolve();
    });
});

type ParsedCommand =
  | {
      mode: "tla";
      specFile: string;
      configFile: string;
      viewFile: string | undefined;
      out: string;
    }
  | {
      mode: "lean";
      leanFile: string;
      theorem: string;
      viewFile: string | undefined;
      tactics: boolean;
      out: string;
    };

const sanitizeDirName = (name: string) => name.replace(/[^A-Za-z0-9._-]+/g, "_");

let command: ParsedCommand;
let allowLake = false;
try {
  const args = parseArgs({
    allowPositionals: true,
    tokens: true,
    options: {
      "trust-view": { type: "boolean" },
      "allow-lake": { type: "boolean" },
      config: { type: "string" },
      view: { type: "string" },
      out: { type: "string" },
      tactics: { type: "boolean" },
    },
  });
  const seen = new Set<string>();
  for (const token of args.tokens) {
    if (token.kind !== "option") continue;
    if (seen.has(token.name)) throw new Error("Duplicate --" + token.name + ".");
    seen.add(token.name);
  }
  const flags = args.values;
  if (flags.view !== undefined && (!flags.view.trim() || !flags["trust-view"]))
    throw new Error("View files execute code. Inspect the module, then pass --trust-view only for a trusted local view.");
  if (flags.view === undefined && flags["trust-view"]) throw new Error("Missing --view FILE.");
  if (flags.out !== undefined && !flags.out.trim()) throw new Error("Empty --out.");
  allowLake = flags["allow-lake"] === true;
  const first = args.positionals[0];
  const isLean = first !== undefined && first.endsWith(".lean");
  if (isLean) {
    if (flags.config !== undefined) throw new Error("--config applies only to TLA+ specs.");
    if (args.positionals.length !== 2 || !args.positionals[1].trim()) throw new Error("Give FILE.lean and THEOREM.");
    const [leanFile, theorem] = args.positionals;
    const out =
      flags.out ??
      path.join(path.dirname(leanFile), `${sanitizeDirName(shortName(theorem))}-proof`);
    command = {
      mode: "lean",
      leanFile,
      theorem,
      viewFile: flags.view,
      tactics: flags.tactics === true,
      out,
    };
  } else {
    if (allowLake) throw new Error("--allow-lake applies only to Lean files.");
    if (flags.tactics === true) throw new Error("--tactics applies only to Lean files.");
    if (args.positionals.length !== 1) throw new Error("Give one SPEC.tla.");
    const [specFile] = args.positionals;
    if (!specFile.endsWith(".tla"))
      throw new Error("Expected a local .tla file.");
    const configFile = flags.config ?? specFile.replace(/\.tla$/, ".cfg");
    const out = flags.out ?? specFile.replace(/\.tla$/, "-chart");
    command = { mode: "tla", specFile, configFile, viewFile: flags.view, out };
  }
} catch (error) {
  console.error(`${messageOf(error)}\n\n${USAGE}`);
  process.exit(2);
}

const codeOf = (error: unknown) =>
  error instanceof Error && "code" in error ? error.code : undefined;

try {
  function requireFile(file: string, label: string) {
    if (!file.trim() || !fs.lstatSync(file, { throwIfNoEntry: false })?.isFile())
      throw new Error(label + " must be a regular local file, not a link. Check the input path.");
  }
  if (command.mode === "tla") {
    requireFile(command.specFile, "The TLA+ spec");
    requireFile(command.configFile, "The TLC config (--config FILE)");
  } else {
    requireFile(command.leanFile, "The Lean input");
  }
  if (command.viewFile) requireFile(command.viewFile, "The view");

  const { out } = command;
  const checkPath = () => {
    const absolute = path.resolve(out);
    if (absolute === path.parse(absolute).root || absolute === process.cwd())
      throw new Error("Use a separate output folder.");
    let part = absolute;
    while (part !== path.dirname(part)) {
      const st = fs.lstatSync(part, { throwIfNoEntry: false });
      if (st?.isSymbolicLink()) throw new Error("Output must not follow a symbolic link.");
      part = path.dirname(part);
    }
  };
  checkPath();
  let entries: string[] = [];
  let dest: string;
  try {
    entries = fs.readdirSync(out);
    dest = fs.realpathSync(out);
  } catch (error) {
    if (codeOf(error) !== "ENOENT")
      throw new Error(
        `${out} cannot be the output folder. ${messageOf(error)}. Pass --out with a new folder.`,
        { cause: error },
      );
    if (fs.lstatSync(out, { throwIfNoEntry: false }))
      throw new Error(
        `${out} cannot be the output folder. It is a broken link. Pass --out with a new folder.`,
        { cause: error },
      );
    dest = path.resolve(out);
  }
  if (entries.length)
    throw new Error(
      `${out} is not empty. It has ${entries.sort()[0]}. The command writes only to a new or empty folder. Pass --out with a new folder.`,
    );

  const initial = fs.lstatSync(dest, { throwIfNoEntry: false, bigint: true });
  const unchanged = () => {
    checkPath();
    const now = fs.lstatSync(dest, { throwIfNoEntry: false, bigint: true });
    if (initial?.dev !== now?.dev || initial?.ino !== now?.ino ||
        (now && (!now.isDirectory() || fs.readdirSync(dest).length)))
      throw new Error("Output changed during verification. Inspect it and use a new folder.");
  };
  let base = path.dirname(dest);
  while (!fs.existsSync(base)) base = path.dirname(base);
  const stage = fs.mkdtempSync(path.join(base, `.${path.basename(dest)}.statechart-`));
  const done = path.join(stage, "done");
  let tmp: string | undefined;
  let exitCode: number;
  try {
    tmp = fs.mkdtempSync(path.join(os.tmpdir(), "statechart-"));
    const workerArgs =
      command.mode === "lean"
        ? [
            "lean",
            stage,
            command.leanFile,
            command.theorem,
            command.tactics ? "1" : "0",
            ...(command.viewFile ? [command.viewFile] : []),
          ]
        : [
            "tla",
            stage,
            command.specFile,
            command.configFile,
            ...(command.viewFile ? [command.viewFile] : []),
          ];
    const worker = spawn(
      process.execPath,
      [path.join(import.meta.dirname, "worker.ts"), ...workerArgs],
      {
        detached: true,
        stdio: ["ignore", "inherit", "inherit"],
        env: { ...process.env, TMPDIR: tmp, TEMP: tmp, TMP: tmp, PSTACK_VIEW: command.viewFile ? path.resolve(command.viewFile) : "", PSTACK_LAKE: allowLake ? "authorized" : "" },
      },
    );
    const exited = new Promise<number>((resolve) => {
      worker.once("error", () => resolve(2));
      worker.once("exit", (code) => resolve(code ?? 2));
    });
    await Promise.race([stopped, exited]);
    const running = worker.exitCode === null && worker.signalCode === null;
    if (worker.pid !== undefined && running && stop) await stopWorker(worker);
    const verdict = await exited;
    if (stop) {
      console.error(`${stop} stopped the check, so the command wrote nothing.`);
      exitCode = 128 + os.constants.signals[stop];
    } else if (worker.signalCode) {
      console.error(`${worker.signalCode} killed the check, so the command wrote nothing.`);
      exitCode = 2;
    } else if ((verdict === 0 || verdict === 1) && fs.existsSync(done)) {
      const report = fs.readFileSync(path.join(done, "report.md"));
      unchanged();
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      unchanged();
      if (process.platform === "win32" && initial) {
        const names = fs.readdirSync(done).sort((a,b) => Number(a === "report.md") - Number(b === "report.md"));
        try {
          for (const name of names)
            fs.copyFileSync(path.join(done, name), path.join(dest, name), fs.constants.COPYFILE_EXCL);
        } catch (error) {
          throw new Error("Output incomplete. Inspect the folder before retrying. " + messageOf(error), { cause: error });
        }
      } else {
        fs.renameSync(done, dest);
      }
      process.stdout.write(report);
      console.log(`\nWrote ${out}`);
      exitCode = verdict;
    } else exitCode = 2;
  } finally {
    fs.rmSync(stage, { recursive: true, force: true });
    if (tmp) fs.rmSync(tmp, { recursive: true, force: true });
  }
  process.exit(exitCode);
} catch (error) {
  console.error(messageOf(error));
  process.exit(2);
}
