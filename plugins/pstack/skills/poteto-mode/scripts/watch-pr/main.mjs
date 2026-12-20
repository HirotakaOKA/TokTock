if (!process.features.typescript) {
  console.error('watch-pr requires Node with built-in TypeScript support (22.18+ on 22.x, or 23.6+).')
  process.exitCode=127
} else {
  try {
    const {main} = await import('./cli.ts')
    process.exitCode = await main(process.argv.slice(2))
  } catch (error) {
    console.error('watch-pr: read failed or invalid result', error.code || 'query error')
    process.exitCode = 7
  }
}
