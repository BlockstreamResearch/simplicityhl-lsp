# Changelog

## Unreleased

- Added highlighting of parameters, variables, types, enums, modules, and names after `witness::` and `param::`
- Stabilized checks of `.wit` and added validation of `.args` files against their program
- Fixed completion and signature help losing functions while a file doesn't parse or type check
- Fixed signature help not finding calls split across lines
- Fixed saving a file not re-analyzing the open files that import it

## 0.11.0 - 2026-12-16

- Added Bitcoin and Core support, with the `target` setting
- Added `--version` and `--help`
- Changed the target and unstable features to come from `Simplex.toml`
- Changed every unstable feature to be on outside a Simplex project
- Changed function completions to insert parameter names
- Removed the `experimentalFeatures` setting
- Fixed completion suggesting disabled jets
- Fixed `project.dependencies` not replacing a manifest dependency that fails to resolve

## 0.10.0 - 2026-12-04

- Added opt-in `raw_hash` support
- Added expression completions on blank lines
- Fixed unstable features being enabled when not turned on

## 0.9.1 - 2026-11-04

- Fixed formatting when `simfmt.toml` sets `verbose`

## 0.9.0 - 2026-11-03

- Added formatting support
- Added an error when a dependency's source directory is outside its package

## 0.8.0 - 2026-10-13

- Changed to SimplicityHL 0.8 and Simplex 0.1
- Changed the minimum Rust version to 1.91

## 0.7.5 - 2026-09-11

- Added support for `branch` in git dependencies

## 0.7.4 - 2026-08-25

- Fixed finding git dependencies installed by the latest Simplex

## 0.7.3 - 2026-08-19

- Changed diagnostics to show in the file they belong to, with related locations

## 0.7.2 - 2026-08-17

- Fixed import resolution
- Fixed go-to-definition in imported files

## 0.7.1 - 2026-07-31

- Added completions for `use` paths and public items

## 0.7.0 - 2026-07-28

- Added opt-in imports and enums support
- Added `Simplex.toml` project and dependency discovery
- Fixed diagnostics staying after a file is closed

Earlier versions: see the git history.
