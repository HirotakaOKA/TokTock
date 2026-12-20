import { Buffer } from "node:buffer";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { inspect } from "node:util";
import { checkView } from "./frontends/view.ts";
import { checkLeanView } from "./lean/frontends/view.ts";
import { compileLean } from "./lean/pipeline.ts";
import { extractFacts } from "./lean/run.ts";
import { compile } from "./pipeline.ts";
import { check, messageOf } from "./run.ts";

const [mode, stage, ...rest] = process.argv.slice(2);

try {
  if (!["tla", "lean"].includes(mode)) throw new Error("Use statechart --help.");
  const moduleFile = rest[mode === "lean" ? 3 : 2];
  if (moduleFile && process.env.PSTACK_VIEW !== path.resolve(moduleFile))
    throw new Error("Use --view FILE --trust-view after inspecting the module.");
  const draft = path.join(stage, "draft");
  const create = (name: string) => {
    if (!/^(?:(?:chart|proof|lemmas)\.mmd|facts\.json|report\.md|tlc(?:-[A-Za-z0-9_]+)?\.out)$/.test(name))
      throw new Error("Unexpected statechart filename.");
    return fs.openSync(path.join(draft, name), "wx");
  };
  let exit: number;

  if (mode === "lean") {
    const [leanFile, theorem, tacticsFlag, viewFile] = rest;
    const view = checkLeanView(
      viewFile ? await import(pathToFileURL(path.resolve(viewFile)).href) : {},
      inspect,
    );
    const facts = await extractFacts({ file: leanFile, theorem });
    const compiled = compileLean(facts, { view, tactics: tacticsFlag === "1" });
    exit = compiled.exit;
    fs.mkdirSync(draft);
    for (const [name, content] of compiled.files) {
      const fd = create(name);
      try {
        fs.writeFileSync(fd, Buffer.from(content));
        fs.writeFileSync(fd, "\n");
      } finally {
        fs.closeSync(fd);
      }
    }
  } else {
    const [specFile, configFile, viewFile] = rest;
    const view = checkView(
      viewFile ? await import(pathToFileURL(path.resolve(viewFile)).href) : {},
      inspect,
    );
    const compiled = compile(await check(specFile, configFile), view);
    exit = compiled.exit;
    fs.mkdirSync(draft);
    for (const [name, parts] of compiled.files) {
      const fd = create(name);
      try {
        for (const part of parts)
          fs.writeFileSync(fd, typeof part === "string" ? Buffer.from(part) : part);
        fs.writeFileSync(fd, "\n");
      } finally {
        fs.closeSync(fd);
      }
    }
  }

  fs.renameSync(draft, path.join(stage, "done"));
  process.exit(exit);
} catch (error) {
  console.error(messageOf(error));
  process.exit(2);
}
