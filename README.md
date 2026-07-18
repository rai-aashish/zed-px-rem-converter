# PX ↔ REM Converter — a Zed extension

Convert CSS values between `px` and `rem` in place, bidirectionally, with a
configurable base. Direction is detected automatically per value.

```
16px      → 1rem
24px      → 1.5rem
14px      → 0.875rem
1rem      → 16px
1.5rem    → 24px
```

Conversion is delivered as an **in-editor code action**: put the cursor on a
value, open the code-actions menu, and pick **"Convert 24px → 1.5rem"**. It works
in any [supported file](#supported-files) — CSS, HTML `style=""`, Tailwind
arbitrary values (`p-[16px]`), JS/TS style objects, even comments.

---

## Install

The code action is powered by the `px-rem-lsp` binary, which Zed launches from
your `PATH`:

```bash
cargo install --path crates/px-rem-lsp
```

Then load the extension: run **`zed: install dev extension`** and select this
directory. After rebuilding, run **`zed: reload extensions`**.

---

## Usage

1. Place the cursor on — or select — a value like `24px` or `1.5rem`.
2. Open code actions: **`editor: toggle code actions`** (or [bind a key](#keybindings)).
3. Pick **"Convert 24px → 1.5rem"** — the value is replaced in place.

The menu also offers two **file-wide** actions whenever the file has matching
values, regardless of cursor position:

- **Convert all px → rem in file (N)**
- **Convert all rem → px in file (N)**

Each token converts by its own unit; unrelated text (`color: red;`, `box16px`)
is never touched, and nothing is offered when the cursor isn't on a value.

---

## Configuration

All settings live under `lsp.px-rem-lsp.settings` and apply live (no restart):

| Setting              | Default | Description                                                    |
| -------------------- | ------- | -------------------------------------------------------------- |
| `base_px`            | `16`    | Pixels per rem. At `16`, `16px = 1rem`; at `10`, `20px = 2rem`. |
| `enabled_languages`  | —       | Allowlist: offer the action *only* in these. Empty list is ignored. |
| `disabled_languages` | —       | Denylist: suppress the action in these.                        |

Language entries match by **language name** *or* **file extension**,
case-insensitive — `"Markdown"` and `"md"` both work.

### Globally (all projects)

In `~/.config/zed/settings.json`:

```json
{
  "lsp": {
    "px-rem-lsp": {
      "settings": {
        "base_px": 16,
        "disabled_languages": ["Markdown", "YAML"]
      }
    }
  }
}
```

### Per project

Commit Zed project settings in `.zed/settings.json` — same
`lsp.px-rem-lsp.settings` shape, and it overrides your global settings:

```json
{ "lsp": { "px-rem-lsp": { "settings": { "base_px": 10, "enabled_languages": ["CSS", "SCSS", "Less"] } } } }
```

Or, for just the base, drop a `.px-rem-converter.json` at the repo root:

```json
{ "base_px": 10 }
```

**`base_px` precedence (highest first):** `lsp.px-rem-lsp.settings.base_px` →
`.px-rem-converter.json` → default `16`.

---

## Supported files

Registered for stylesheets (`CSS`, `SCSS`, `Sass`, `Less`), markup & templating
(`HTML`, `ERB`, `PHP`, `Vue`, `Svelte`, `Astro`, `Handlebars`, `Twig`, `Liquid`,
`Blade`, `Pug`), JS/TS (`JavaScript`, `JSX`, `TypeScript`, `TSX`), config & data
(`JSON`, `JSONC`, `JSON5`, `YAML`, `TOML`), docs (`Markdown`, `MDX`),
general-purpose languages (`Python`, `Ruby`, `Go`, `Rust`, `Java`, `Kotlin`,
`Swift`, `Dart`, `C`, `C++`, `C#`, `Lua`, `Elixir`, `HEEX`) for px/rem in strings
and comments, and `Plain Text` for everything else.

Languages you don't have installed are ignored. Settings can only *narrow* this
list — to add a language, append it to `languages` in `extension.toml` and run
**`zed: reload extensions`**.

---

## Keybindings

Extensions can't register their own actions, so bind Zed's built-in code-actions
action:

```jsonc
// keymap.json
[{ "context": "Editor", "bindings": { "ctrl-alt-r": "editor::ToggleCodeActions" } }]
```

With the cursor on a value, this opens the menu with the "Convert …" entry ready.

---

## Development

```bash
cargo test -p px-rem-core -p px-rem-lsp
```

```
.
├── extension.toml            # Zed manifest: language-server registration
├── Cargo.toml                # extension crate (cdylib) + workspace root
├── src/lib.rs                # Zed glue: launch px-rem-lsp, forward settings
└── crates/
    ├── px-rem-core/          # pure, editor-agnostic logic (unit-tested)
    │   └── src/{convert,parse,settings}.rs
    └── px-rem-lsp/           # language server: px ↔ rem code actions
        └── src/{main,text}.rs
```

`px-rem-core` holds all conversion logic; both the wasm extension and the
language server depend on it, so behaviour lives in exactly one place. Build the
wasm manually with `cargo build --release --target wasm32-wasip2 -p px-rem-converter`.

---

## License

[MIT](./LICENSE) © 2026 Aashish Rai
