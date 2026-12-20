if (!process.features.typescript) {
  console.error("statechart requires Node with built-in TypeScript support (22.18+ on 22.x, or 23.6+).")
  process.exitCode=127
} else {
  try { await import('./statechart.ts') }
  catch { console.error('Unable to load statechart. Check the installed files and Node version.'); process.exitCode=2 }
}
