# MinNix CLI

[ภาษาไทย](README.th.md)

A coding agent for your terminal from MinNu Cloud. It reads and edits files and runs commands inside your project folder, using models served through `https://ai.minnu.cloud`.

## Install

Windows (PowerShell):

```
irm https://raw.githubusercontent.com/Morpic-Design-Development/MinNixIDE/main/install.ps1 | iex
```

macOS / Linux:

```
curl -fsSL https://raw.githubusercontent.com/Morpic-Design-Development/MinNixIDE/main/install.sh | sh
```

The script downloads the latest release from GitHub Releases, checks its SHA-256, and installs `minnix` to `%LOCALAPPDATA%Programsminnix` (Windows) or `~/.local/bin` (macOS/Linux). Set `MINNIX_INSTALL_DIR` to change the folder.

## Update

`minnix` checks for a new release once a day and shows a notice. Run `minnix update` to download it, verify its SHA-256 and replace the current binary. Set `MINNIX_NO_UPDATE_CHECK=1` to turn the check off. Running the install command again also updates.

## Build from source

Requires [Rust](https://rustup.rs) (cargo).

```
git clone <repo> MinNixIDE
cd MinNixIDE
cargo build --release
```

The binary is `target/release/minnix` (`minnix.exe` on Windows). Copy it onto your PATH, or run `cargo install --path .`.

## Sign in

```
minnix login
```

The command prints a link and a code, then opens your browser. Type the code on the page and approve it. You need to be signed in to the MinNu website and have MinNix LM trial access. The CLI stores the token in `<config>/minnix/credentials.json` (Windows: `%APPDATA%\minnix`, Linux: `~/.config/minnix`) with user-only file permissions, and never prints it.

- `minnix whoami` shows the signed-in account.
- `minnix logout` revokes the token on the server and deletes the local file.
- Point the CLI at another server with the `MINNIX_BASE_URL` environment variable (for example `http://localhost:4327`).

## Usage

```
cd your-project
minnix                                      # interactive mode; the current folder is the workspace
minnix -p "Summarize this project's structure"   # ask once and exit
```

In a terminal `minnix` opens a full-screen UI (header, scrollable chat, bordered input, workspace footer). Edit and shell permission prompts appear as a box with the diff or command.

| Key | Action |
|-----|--------|
| Enter | send |
| Shift+Enter, Alt+Enter, Ctrl+J | new line (many terminals cannot tell Shift+Enter from Enter; use Alt+Enter or Ctrl+J there) |
| PageUp / PageDown, mouse wheel | scroll the chat (it follows the newest output again at the bottom) |
| Esc, or Ctrl+C while working | interrupt the current turn |
| Ctrl+C on empty input, Ctrl+D | quit (Ctrl+C with text clears the input) |
| y / n / a | allow once / deny / allow for this session in a permission box |
| Ctrl+A / Ctrl+E / Ctrl+U | line start / line end / clear input |

Mouse capture lets the wheel scroll; hold Shift to select text, or set `MINNIX_NO_MOUSE=1`.

Use `minnix --plain` or `MINNIX_PLAIN=1` for the classic line-based prompt. It is also used automatically when stdin or stdout is not a terminal, and for `-p`.

Commands: `/context` `/compact` `/clear` `/history` `/delete` `/help` `/exit`. In plain mode Ctrl+C cancels the current turn without quitting.

`minnix` refuses to start in system folders (Windows, Program Files, ProgramData, a drive root, your home folder, `/usr`, `/etc` ...) and exits with code 2. `cd` into a project first, or pass `--allow-any-dir` (or set `MINNIX_ALLOW_ANY_DIR=1`).

Use `--effort low|medium|high` to set the reasoning effort.

If the project root has a `MINNIX.md` (or `AGENTS.md`), its contents are added to the system prompt as project instructions.

## Tools and permissions

| Tool | Permission |
|---|---|
| `read_file`, `list_dir`, `glob`, `grep` | Runs without asking (`grep` and `glob` respect `.gitignore`) |
| `edit_file`, `write_file` | Asks first and shows a diff preview |
| `run_shell` | Asks before every command and shows the full command |

Answer `y` (yes, this time), `n` (no) or `a` (allow for this session; for shell this applies to that exact command, for edits to all file writes).

Every path must stay inside the workspace folder (`..` and symlinks pointing outside are rejected). Tool output is cut at about 30,000 characters.

In `-p` mode the CLI never prompts and refuses edits and shell commands unless you pass `--allow-edits` or `--allow-shell`.

## History

Every chat is saved after each reply as one JSON file per session:

- Windows: `%APPDATA%\minnix\sessions\<project>\<id>.json`
- Linux: `~/.local/share/minnix/sessions/<project>/<id>.json`
- macOS: `~/Library/Application Support/minnix/sessions/<project>/<id>.json`

`<project>` is a hash of the folder path, so each folder has its own list. Tokens and credentials are never stored there. `-p` one-shot mode saves nothing.

- `minnix --resume` continues the latest chat of the current folder; `minnix --resume <id>` continues a specific one.
- `/history` lists this folder's chats; `/delete <id>` or `/delete all` deletes them after a y/N confirmation. `/clear` starts a new chat and keeps the old one.
- `minnix history` lists this folder's chats, `minnix history --all` every project, `minnix history --clear` deletes all saved chats of all projects after you type y.
- Set `MINNIX_NO_HISTORY=1` to turn saving off completely.

## Context window

After every reply the CLI shows a status line such as `บริบท 12% · 7.9k / 65.5k` (from `usage.total_tokens` against the server's `contextLimit`). When usage reaches 80%, or the server answers `context_length`, the CLI summarizes the older half of the history and continues automatically. It never separates a tool call from its result and keeps your latest request. Run `/compact` to do it yourself.

## License

Apache License 2.0 from v0.2.0, see [LICENSE](LICENSE) and [NOTICE](NOTICE). v0.1.0 and earlier were released under CC0 1.0. The MinNix name and logo are trademarks, see [TRADEMARKS.md](TRADEMARKS.md).
