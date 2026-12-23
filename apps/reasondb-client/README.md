# ReasonDB Desktop Client (Tauri)

> **Primary web UI is Rust:** `crates/reasondb-webui` (`reasondb-webui` binary).  
> Run it with `make client-dev` or `cargo run -p reasondb-webui`.  
> This package remains the **optional desktop** shell (Tauri + React) for packaged macOS/Windows releases.

The React client for ReasonDB. It runs in the browser as a static site and on the desktop with Tauri 2.0. See the [hosted web client guide](../../docs/guides/hosted-web-client.mdx) for deployment.

## Features

- **Connections**: save several servers, test one before saving, keep API keys for the session or in this browser
- **Query editor**: RQL highlighting, completion and validation that follow the server's parser
- **Results**: tables for rows and groups, plans for `EXPLAIN`, row counts for `UPDATE` and `DELETE`, raw JSON
- **Trace**: how a `REASON` query narrowed the documents and reached its answer, or why it abstained
- **Data browser**: tables, documents and their nodes, with metadata editing and ingestion
- **CSV export** of the rows on screen
- Light and dark themes

## Tech Stack

| Technology | Purpose |
|------------|---------|
| [Tauri 2.0](https://v2.tauri.app/) | Desktop framework |
| [React 19](https://react.dev/) | UI framework |
| [TypeScript](https://www.typescriptlang.org/) | Type safety |
| [Tailwind CSS 4](https://tailwindcss.com/) | Styling |
| [Phosphor Icons](https://phosphoricons.com/) | Icon library |
| [Radix UI](https://www.radix-ui.com/) | Accessible components |
| [Zustand](https://zustand-demo.pmnd.rs/) | State management |

## Development

### Prerequisites

- Node.js 18+
- Rust 1.70+
- Tauri CLI: `cargo install tauri-cli`

### Setup

```bash
# Install dependencies
npm install

# Run development server (frontend only)
npm run dev

# Run Tauri development
npm run tauri dev

# Build for production
npm run tauri build
```

### Testing

```bash
# Run all tests
npm test

# Run tests with coverage
npm run test:coverage

# Type check and lint
npm run typecheck
npm run lint
```

## Project Structure

```
apps/reasondb-client/
├── src/
│   ├── components/      # UI components
│   ├── hooks/           # Custom hooks
│   ├── lib/             # API client, RQL completion, formatting
│   ├── providers/       # Theme and Monaco
│   └── stores/          # Zustand stores
├── src-tauri/           # Desktop shell
└── public/              # Static hosting config
```

The editor grammar lives in `packages/rql-editor`. Its tests read `crates/reasondb-core/src/rql/lexer.rs` and fail when the two disagree.

## Keyboard Shortcuts

| Shortcut | Action |
|----------|--------|
| `Cmd/Ctrl+Enter` | Run the statement at the cursor, or every selected statement |
| `Ctrl+Space` | Show completions |

## License

Source-available under the [ReasonDB License v1.0](../../LICENSE).
