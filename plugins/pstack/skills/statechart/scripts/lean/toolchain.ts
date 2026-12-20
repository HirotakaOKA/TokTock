import { SUPPORTED_LEAN } from "./ir.ts";

export function parseLeanToolchain(raw: string): string {
  const line = raw
    .split(/\r?\n/)
    .map((entry) => entry.trim())
    .find((entry) => entry.length > 0 && !entry.startsWith("#"));
  if (!line) throw new Error("lean-toolchain is empty.");
  const colon = line.lastIndexOf(":");
  const tag = colon === -1 ? line : line.slice(colon + 1);
  if (!tag) throw new Error(`Cannot read Lean version from lean-toolchain entry ${line}.`);
  return tag.startsWith("v") ? tag : `v${tag}`;
}

export function assertSupportedLean(version: string): string {
  if (version !== SUPPORTED_LEAN)
    throw new Error(
      `Unsupported Lean toolchain ${version}. statechart supports only ${SUPPORTED_LEAN}.`,
    );
  return version;
}
