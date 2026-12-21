// Claude との接続（Issue #199）で使う小さな整形。

/** Claude Code に登録するコマンド。パスに空白などがあれば単一引用符で囲む。 */
export function claudeCodeCommand(mcpPath: string): string {
  const quoted = /^[A-Za-z0-9_./-]+$/.test(mcpPath) ? mcpPath : `'${mcpPath.replace(/'/g, `'\\''`)}'`;
  return `claude mcp add mojiroku ${quoted}`;
}
