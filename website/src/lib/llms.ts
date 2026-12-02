import { ACCESS_LEVELS, DESCRIPTION, ENGINES, FAQ, FEATURES, KEY_FACTS, MCP_SNIPPETS, MCP_TOOLS, NAME, RELEASES, REPO, VERSION, abs, brew, scoop, AUTHOR } from '../data/site';
import { COMPARISONS, ASOF } from '../data/compare';
import { RELEASES_LOG } from '../data/changelog';

export const pages: [string, string, string][] = [
  ['/', 'Kaleidb home', 'Overview, key facts, live demo, install and FAQ'],
  ['/features/', 'Features', 'Every feature with a short answer: grid, editing, query editor, builder, ER, charts, MongoDB, Redis, vectors, AI, MCP, safety'],
  ['/mcp/', 'MCP server for AI agents', 'Setup for Claude Code, Claude Desktop, Cursor and opencode; tools; access levels; safety'],
  ['/download/', 'Download and install', 'Windows, macOS and Linux installers, Homebrew, Scoop, and first-launch steps for unsigned builds'],
  ['/demo/', 'Live demo', 'The real app running in the browser on sample data'],
  ['/docs/', 'Quick-start docs', 'Connect, edit, query, Ask AI and keyboard shortcuts'],
  ...COMPARISONS.map((c) => [`/compare/${c.slug}/`, `Kaleidb vs ${c.name}`, c.short] as [string, string, string]),
  ['/changelog/', 'Changelog', 'Release notes'],
];

export function llmsTxt(): string {
  return `# ${NAME}

> ${DESCRIPTION} Kaleidb is a small native app (Rust core, Tauri 2, Svelte 5) for Windows, macOS and Linux. It is free and open source under the Apache-2.0 license.

## Key facts

${KEY_FACTS.map(([k, v]) => `- ${k}: ${v}`).join('\n')}
- Author: ${AUTHOR.name} (${AUTHOR.url})
- Source code: ${REPO}
- Downloads: ${RELEASES}
- Install with Homebrew: \`${brew}\`
- Install with Scoop: \`scoop bucket add kaleidb ${REPO}\` then \`scoop install kaleidb\`

## Pages

${pages.map(([p, t, d]) => `- [${t}](${abs(p)}): ${d}`).join('\n')}

## Optional

- [Full text of this site for LLMs](${abs('/llms-full.txt')}): features, FAQ, MCP setup and comparisons in one markdown file
- [Source code and issues](${REPO}): GitHub repository
- [MCP server reference](${REPO}/tree/main/crates/kaleidb-mcp): kaleidb-mcp tools and flags
`;
}

export function llmsFull(): string {
  const f = FEATURES.map((x) => `### ${x.q}\n\n${x.body}\n\nMore: ${abs('/features/')}#${x.id}`).join('\n\n');
  const faq = FAQ.map((x) => `### ${x.q}\n\n${x.a}`).join('\n\n');
  const eng = ENGINES.map((e) => `- ${e.name} (${e.group}): ${e.note}`).join('\n');
  const cmp = COMPARISONS.map((c) => `### Kaleidb vs ${c.name}\n\n${c.answer}\n\nAs of ${ASOF}:\n\n| | Kaleidb | ${c.name} |\n|---|---|---|\n${c.rows.map((r) => `| ${r.k} | ${r.us} | ${r.them} |`).join('\n')}\n\nChoose ${c.name} if: ${c.chooseThem}\n\nChoose Kaleidb if: ${c.chooseUs}\n\nFull page: ${abs(`/compare/${c.slug}/`)}`).join('\n\n');
  const rel = RELEASES_LOG.map((r) => `### ${r.version} (${r.date})\n\n${r.summary}\n\n${r.items.map((i) => `- ${i}`).join('\n')}`).join('\n\n');
  return `# ${NAME}: full site text

> ${DESCRIPTION}

Canonical site: ${abs('/')}. Version ${VERSION}. License: Apache-2.0. Author: ${AUTHOR.name}. Source: ${REPO}.

## Key facts

${KEY_FACTS.map(([k, v]) => `- ${k}: ${v}`).join('\n')}

## Supported databases

${eng}

SQL Server, DuckDB and ClickHouse are planned and not available yet.

## Features

${f}

## MCP server for AI agents

Kaleidb ships kaleidb-mcp, a stdio Model Context Protocol server that exposes saved connections to AI agents under per-connection access rules. Guide: ${abs('/mcp/')}

Claude Code:

\`\`\`sh
${MCP_SNIPPETS.claudeCode}
\`\`\`

Claude Desktop (claude_desktop_config.json) and Cursor (~/.cursor/mcp.json):

\`\`\`json
${MCP_SNIPPETS.json}
\`\`\`

opencode (opencode.json):

\`\`\`json
${MCP_SNIPPETS.opencode}
\`\`\`

### Access levels

${ACCESS_LEVELS.map(([l, n, d]) => `- ${l} (${n}): ${d}`).join('\n')}

### Tools

${MCP_TOOLS.map(([t, d]) => `- ${t}: ${d}`).join('\n')}

## Install

- Downloads: ${RELEASES} (Windows .msi/.exe, macOS .dmg for Apple Silicon and Intel, Linux .AppImage/.deb/.rpm)
- Homebrew: \`${brew}\`
- Scoop:

\`\`\`
${scoop}
\`\`\`

The v0.1.0 installers are unsigned. Windows SmartScreen: choose More info, then Run anyway. macOS: right-click the app and choose Open, or run \`xattr -dr com.apple.quarantine /Applications/Kaleidb.app\`. Linux AppImage: \`chmod +x\` the file, then run it. Details: ${abs('/download/')}

## Frequently asked questions

${faq}

## Comparisons

${cmp}

## Release notes

${rel}
`;
}
