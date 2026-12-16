# Strategy

Two repos, one chain: **SimplicityHL knows → the LSP shows → the extension shows what the LSP sends.**

| Layer | Owns |
| --- | --- |
| [SimplicityHL](https://github.com/BlockstreamResearch/SimplicityHL), [smplx](https://github.com/BlockstreamResearch/smplx) | Every rule: errors, fixes, cost, file formats, project config |
| simplicityhl-lsp | Translating the compiler's answers into the protocol |
| [simplicityhl-vscode](https://github.com/BlockstreamResearch/simplicityhl-vscode) | What the protocol can't carry: language ids, file associations, TextMate grammars, finding/launching the LSP, telling the user what's missing |

## Goal

Get SimplicityHL code right while writing it, not after running it. For the file being edited, without
running anything, you see:

- every error the compiler would report, and how to fix it
- how changes affect other code (which other files it breaks)
- its worst-case cost
- what each call does

## Target architecture

**The compiler knows, the LSP shows** (the TypeScript approach). SimplicityHL exposes an API for
everything the LSP shows: errors, symbols, references, cost. The LSP only translates it to the protocol.

Rejected:

1. **Mixed**: the parts the LSP re-implements drift from the compiler, like `resolution.rs` relying on
   the private `unit_<N>` names.
2. **Rust approach**: a second parser and type checker in the LSP. Two implementations that must agree,
   and they often don't. Too much for three maintainers.

The price: the LSP waits for SimplicityHL releases. LSP-side logic is allowed only as a stopgap,
removed once the compiler provides the answer.

## Projects

Each file is checked the way `simplex build` checks its package: with the nearest `Simplex.toml`, its
target and the unstable features of the project and all its dependencies. Without one, the `target`
setting applies and every unstable feature is on: the editor can't know the `-Z` flags, so it doesn't
guess errors.

## Compatibility

A new LSP must work with an old extension. Add settings freely. To rename or remove one, keep the old
name working for two minor releases and mark it deprecated in the CHANGELOG. The exception: a release
the extension requires as its minimum LSP version may remove a setting at once.
