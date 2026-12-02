# Security policy

## Reporting a vulnerability

Please report security problems privately. Do not open a public issue, pull request or discussion for them.

Use GitHub's private vulnerability reporting: **[Report a vulnerability](https://github.com/sudiptacmd/kaleidb/security/advisories/new)**.

Include, if you can:

- The Kaleidb version you installed, and your operating system.
- The component involved: the desktop app, `kaleidb-mcp`, an installer, or the release pipeline.
- Steps to reproduce, and what you expected compared with what happened.
- The impact you see, for example data exposure, a write that bypassed an access level, or code execution.

Please give us a reasonable chance to fix the problem before you disclose it publicly. We will acknowledge the report, keep you updated on progress, and credit you in the advisory if you want that.

## Supported versions

Kaleidb is in pre-release. Security fixes are made for the latest release only, and older releases are not patched. Update to the newest release from the [releases page](https://github.com/sudiptacmd/kaleidb/releases), or use the in-app **Check for updates**.

| Version | Security fixes |
|---|---|
| Latest release (currently 0.1.0, pre-release) | Yes |
| Older releases | No |

## Scope

In scope:

- The Kaleidb desktop app (`src`, `src-tauri`) and the core library (`crates/kaleidb-core`).
- The MCP server (`crates/kaleidb-mcp`), including its enforcement of each connection's AI access level and read-only flag.
- The release artifacts and the update mechanism: signed updates, installers and package manifests.

Out of scope:

- Vulnerabilities in the databases, AI providers, operating systems or third-party packages themselves. Report those upstream. If Kaleidb uses them in an unsafe way, that is in scope.
- Problems that need an attacker who already has write access to your user account or your Kaleidb data directory.
- Issues that depend on turning off Kaleidb's own safeguards, such as using a connection set to `write` access with an agent you do not trust.

## How Kaleidb handles your data

This section describes the current behavior so you can judge the risk for your setup.

**Network traffic.** Kaleidb has no telemetry or analytics code. Outbound connections are limited to:

- the database servers you configure, in the drivers you use;
- the updater, which checks for a newer release when Kaleidb starts (on by default; turn off "Check for updates automatically" in Settings) and when you choose **Check for updates**. It reads a manifest on this repository's GitHub releases;
- an AI provider, only if you turn on Ask AI and choose one: Anthropic, OpenAI or Gemini with your own API key, or a local Ollama server (by default `http://localhost:11434`). You can change the base URL in Settings. Requests go from the app directly to that provider.

Fonts are bundled with the app and are not fetched from the network.

**Passwords.** Connection passwords are stored in the operating system's keychain. If no keychain is available (common on Linux without a Secret Service provider), the password is stored in the local `kaleidb.db` file in plain text, protected only by file permissions (`0600` on Unix). The app shows a warning in that case. See [docs/INSTALL.md](docs/INSTALL.md#linux-passwords-are-stored-in-the-local-database) for how to move passwords into the keychain.

**Local data.** Connections, query history, saved queries and workbooks are stored in `kaleidb.db` in the platform data directory (or `$KALEIDB_HOME`). Anyone who can read that file can read the history and any plain-text fallback secrets, so protect your user account.

**AI agents.** An MCP client can only reach connections whose AI access is not `off`. `read` allows read-only queries. `approve` holds each write until you accept it in the app. `write` lets the agent run writes directly, and destructive statements still need an explicit confirmation flag. Production connections are read-only by default. Use `read` for production and `approve` for staging unless you have a specific reason not to.

**Supply chain.** Installers are built by GitHub Actions from a release tag. Each release lists SHA-256 checksums in its notes, and the Homebrew and Scoop manifests are generated from the same installer files. Version 0.1.0 installers are not code-signed or notarized yet. Verify checksums as described in [docs/INSTALL.md](docs/INSTALL.md#verify-the-download-sha-256).

## Coordinated disclosure

We prefer to publish a fix and a GitHub security advisory together, and to describe the issue clearly enough for users to decide whether to update. Thank you for helping keep Kaleidb and its users safe.
