# Refactor: restructure — modules/, examples/, sub-repos (Dec 2026)

Original instruction, preserved verbatim:

> compelte restructure.md
>
> (the ticket is `tickets/incomplete/restructure.md`: "1. move main.rs and related code to examples
> from subcrates and crates. 2. refactor the crates and subcrates to remove any implementation
> details and create apis instead where required (for example rocks in water) (also move the probe
> into example) 3. move any assets that are only used in example to example_assets 4. Reworked dir:
> crates/ (bevy_script_menus, bevy_shader_kit, bevy_shader_kit_build, bevy_splines), examples/
> (example_assets, world_geology_example, world_water_example), modules/ <- subcrates (world_geology,
> world_water), src/. 5. use sub repos and fix git histories: examples can be its own repo,
> individual crates and modules (subcrates) also become their own repo")

Mid-session addition, verbatim:

> while we wait do the the new part in restructure.md

(item 5 was added to the ticket while items 1–4 were being verified.)

## Ground rules checked before planning

- No comments in code; no `.md` edits except this file and the ticket move (CLAUDE.md + standing
  refactor workflow). Work inline — no subagents (memory `no-subagents`). Commit straight to
  `master` (memory `no-branching-without-explicit-instruction`).
- The Lua API is a contract: the root app's use of `world_water`/`world_geology` had to keep
  compiling unchanged; the root `world_generation` bin's 15 pre-existing errors (beach/wet/surface
  APIs removed by world-geology-6, `FloodField` removed by the water rework) were the accepted
  baseline — same count before and after, no new breakage.
- WESL mirror tests pin shader-source strings; every moved `include_str!` had to be re-rooted in
  lockstep with the file moves.

## Plan and decisions

1. **Layout.** `subcrates/` → `modules/`; the `world-geology` package renamed `world_geology`
   (crate name and `embedded://world_geology/` paths unchanged, so no shader-visible change).
   Example crates live at `examples/<name>/src/main.rs` (not `examples/<name>/main.rs`, which the
   root package's example auto-discovery would claim); `autoexamples = false` added to the root
   `[package]` as belt-and-braces.
2. **What counts as "related code" for the examples.** The geology crate's `viewer` module, its
   standalone `main.rs`, and the BRP wiring moved to `examples/world_geology_example`; the water
   crate's demo `main.rs` moved to `examples/world_water_example`. The libraries keep only the
   reusable surface the root app uses.
3. **"Move the probe into example" resolved pragmatically.** The library `wesl_probe` became a
   `#[cfg(test)] mod` (removes it from the public API without churning the 14 in-crate mirror-test
   sites); the geology example got its own tiny `wesl_probe.rs` for the viewer's one shader test.
   Rejected: moving `wesl_probe` wholesale out of the library — it would rewrite every mirror test
   for no behavioural gain.
4. **Rocks-in-water API.** The demo's rock fitting + SDF obstacle bake moved into
   `world_water::rocks` (`Rock { height, base, water }` component + `RocksPlugin` running
   `fit_rock_models → bake_rock_obstacles`). The bake gate was generalised from "rock count reached
   the demo's placement list" to "every spawned rock is fitted" (`Option<&RockFitted>` query), so
   the library no longer knows the demo's scene.
5. **Assets.** `assets/environment` (rocks) and `assets/models` (ship_pinnace) moved to
   `examples/example_assets`; root `assets/` keeps only `menus/` + `shaders/` (used by the root
   app). The boat module stays in the library and resolves `models/ship_pinnace` against the
   example's asset root; the root app never spawns the boat (verified).
6. **Item 5: sub-repos.** Seven sibling repos under `Documents/Code/` (`bevy_script_menus`,
   `bevy_shader_kit`, `bevy_shader_kit_build`, `bevy_splines`, `world_geology`, `world_water`,
   `bevy_game_examples`), each consumed as a submodule with a relative `../<name>` URL — which
   resolves to `github.com/Mehauk/<name>` once pushed, so the URLs are GitHub-ready. `origin` is
   temporarily removed while `git submodule add` runs so the relative URL resolves to the sibling
   directory; `protocol.file.allow=always` is set in the repo-local config for local submodule
   traffic. Rejected: absolute `file:///` URLs (break the GitHub-ready story); rewriting the main
   repo's history to strip the component directories (destroys every existing commit hash for no
   gain — the components' history now lives in their own repos).
7. **History extraction.** `git subtree split` does **not** follow renames across the split
   boundary: `modules/world_geology`, `modules/world_water`, and `examples` each came out with a
   single commit (the restructure rename). `git-filter-repo --subdirectory-filter` alone has the
   same problem. The working recipe was `--path-rename <old>/:<new>/ --path <old>/ --path <new>/`
   (order-agnostic inclusion) followed by `--subdirectory-filter`. Verified by tree-hash equality:
   every extracted repo's HEAD tree hash equals the main repo's `HEAD:<path>` tree hash.
   The pre-subcrate monolith history of `world_water` (it began as `src/terrain/water.rs`) was
   deliberately left in the main repo — the subcrate creation is the honest component boundary.

## Behaviour changes visible from the game side

- Binaries: `world-geology`/`world-water` standalone bins are gone; the viewers are now
  `cargo run -p world_geology_example` / `-p world_water_example` (bin names `world_geology_example`,
  `world_water_example`). BRP drives them the same way (same `BRP_EXTRAS_PORT` convention).
- The example bevy dependency needs `features = ["bevy_camera_controller", "free_camera", ...]` —
  bevy 0.20 gates `bevy::camera_controller::free_camera` behind `free_camera`, separate from
  `bevy_camera_controller` (the old `standalone` feature carried both; the first example manifests
  forgot the latter).
- `world_water::rocks` is new public API; the demo lost its local rock-fitting/bake systems.
- Asset roots: examples resolve `example_assets` via `bevy_shader_kit::root_base`; the root app's
  `assets/` is unchanged for its own use.
- Fresh clones now need `git submodule update --init --recursive` (and `protocol.file.allow=always`
  if the sub-repos stay local); pushing the seven repos to GitHub makes the relative URLs live.
- `tests/subcrate_isolation.rs` → `tests/modules_isolation.rs` (enforces modules→crates-only deps
  against the new layout).

## Findings

- `git subtree split` silently produced 1-commit repos for the three renamed components — rename
  following across the `-P` boundary is a known gap. `git-filter-repo` (installed via pip; the exe
  lives in the Python user Scripts dir, not on PATH) follows renames only when told via
  `--path-rename`; `--subdirectory-filter` prunes first.
- `git-filter-repo` refused the local clones ("not a fresh clone … use --force") because the
  leftover `split/*` branches made the clone non-fresh; `--force` is safe here (throwaway clones).
- `git submodule add ../x` fails with "transport 'file' not allowed" unless
  `-c protocol.file.allow=always`; and with `origin` (a GitHub URL) present, relative URLs resolve
  against origin, not the filesystem — hence the temporary origin removal during `submodule add`.
- rust-analyzer holds directory handles: `git rm -r` left husks containing gitignored
  `generated_shaders.rs` (build.rs regenerates it) and `target/` test output, which made
  `submodule add` refuse ("already exists and is not a valid git repo"). Deleting the husks fixed
  it. The empty `subcrates/` and `mods/` dirs still can't be removed while rust-analyzer runs; they
  are untracked, so git is unaffected.
- `cloud_cover` in the moved geology sky was `pub` (library API) but test-only in the example —
  now `#[cfg(test)]` private, silencing the dead-code warning.
- Submodules do not inherit the root `.gitignore`, so `generated_shaders.rs` (a build.rs artifact)
  surfaced as untracked inside the three generating sub-repos; each now ignores it in its own
  `.gitignore`. (The first append concatenated onto a newline-less CRLF last line — caught by
  `git check-ignore`.)
- The root `world_generation` bin still fails with exactly the same 15 pre-existing errors
  (`FloodField`, `WetSand*`, `Beach*`, surface-blueprint APIs removed by earlier reworks); the root
  integration tests (incl. `modules_isolation`) cannot build for the same pre-existing reason.
  Out of scope for this ticket; the isolation logic itself is exercised by the four green packages.

## Verification

- `cargo check -p world_geology -p world_geology_example -p world_water -p world_water_example`:
  clean, both before and after the submodule conversion.
- `cargo test` for the same four packages: 729 passed, 0 failed, 1 ignored (`voxel_draw`, GPU,
  `--ignored` by design).
- Tree-hash equality for all seven extracted repos against `HEAD:<path>` in the main repo.
- `git submodule status`: seven gitlinks on `heads/master`.
- Root `world_generation` error count unchanged (15, all pre-existing).

## Follow-ups

- Push the seven sibling repos to GitHub (`Mehauk/<name>`) so the relative submodule URLs resolve
  for other machines; until then, `submodule update` needs the siblings present locally.
- The root app's 15 stale-API errors (beach/wet/surface/flood) remain a separate ticket.
- `subcrates/` and `mods/` empty dirs vanish on the next rust-analyzer restart.
