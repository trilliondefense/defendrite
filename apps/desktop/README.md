# Workbench: Desktop Agent Harness

## ⚡ Quick Start

### Prerequisites

- [Rust Engine Toolchain](https://rust-lang.org) (Latest stable version)
- [Node.js](https://nodejs.org) (v18+ or modern alternative packagers like `pnpm`/`bun`)

### Setup Commands

1. **Install Frontend Dependencies:**

   ```bash
   cd apps/desktop
   pnpm install
   ```

2. **Launch the Desktop Environment Dev Loop:**

   ```bash
   pnpm run tauri:dev
   ```

---

#### Sample MCP Configuration :

This is just a sample configuration, change and add more servers as needed.
Also make sure that all servers are reachable where the desktop app is running.

```bash
{
  "servers": [
    {
      "name": "filesystem",
      "enabled": true,
      "transport": "stdio",
      "command": "filesystem",
      "args": [],
      "env": {},
      "url": null
    },
    {
      "name": "osint",
      "enabled": true,
      "transport": "streamable_http",
      "command": "",
      "args": [],
      "env": {},
      "url": "url_to_osint_mcp_server"
    },
  ]
}
```
