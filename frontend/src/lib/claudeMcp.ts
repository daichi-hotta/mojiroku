// Claude integration (#199)

/** Registration command for Claude Code. */
export function claudeCodeCommand(mcpPath: string): string {
  return `claude mcp add mojiroku ${quoted(mcpPath)}`;
}

function quoted(path: string): string {
  // Windows: cmd.exe and PowerShell both know double quotes, which no file name can contain.
  if (/^[A-Za-z]:\\/.test(path)) return /^[A-Za-z0-9_.:\\-]+$/.test(path) ? path : `"${path}"`;
  return /^[A-Za-z0-9_./-]+$/.test(path) ? path : `'${path.replace(/'/g, `'\\''`)}'`;
}
