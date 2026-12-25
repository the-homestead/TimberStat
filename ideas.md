# Ideas

- Mobile Support? Android & IOS ?  https://github.com/itsbalamurali/gpui-mobile
- Mass file rename, support with our syntax or regex, supports template tags 
- Optional MCP server, so AI apps can use TimberStat. Official SDK: https://github.com/modelcontextprotocol/rust-sdk
  - Opt-in only: a separate `timberstat-mcp` program, unticked in the installer, off by default in Settings, limited to folders the user picks. Runs over stdio, so no network port
  - Stage 1, read-only: scan, search, largest files, duplicates, compare scans, cleanup suggestions, list programs
  - Stage 2, reversible: Recycle Bin, rename, move, create archives. TimberStat shows its own approval window
  - Stage 3, risky: uninstall and leftover cleanup. Never permanent delete or force removal
  - Stage 4: see and control the open app
  - Watch out for: file names and paths go to the connected AI, file names can carry text meant to trick it, and it must never trigger an admin prompt
