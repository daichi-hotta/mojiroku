// Claude integration (#199)

/** Registration command for Claude Code. */
export function claudeCodeCommand(mcpPath: string): string {
  const quoted = /^[A-Za-z0-9_./-]+$/.test(mcpPath) ? mcpPath : `'${mcpPath.replace(/'/g, `'\\''`)}'`;
  return `claude mcp add mojiroku ${quoted}`;
}
