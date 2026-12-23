# Season 1 spawn editor

Edit species and spawn areas for Lorencia and Noria. The connected editor reads and publishes complete PostgreSQL revisions. A world loads the latest revision at its next start. This tool manages the configuration. Instantiating monsters and running respawn timers belong to [stage 4](../../docs/specs/planes/2026-12-23-editor-de-zonas.md).

## Open the connected editor

Use the repository root, Python 3.11 or newer, the repository Rust toolchain and a PostgreSQL 18 development database. Set `DATABASE_URL` as in the [development setup](../../README.md#try-it). Confirm the target database before applying migrations. Migration 0010 seeds revision 1 from the bundled repack conversion. Preserve any customized files before switching an existing installation.

```sh
sqlx migrate run --source crates/storage/migrations
cargo build --locked -p mu-world --example spot_editor
python3 -B tools/spot-editor/serve.py
```

With a migrated database, `just spot-editor` runs the last two commands. Open the complete private link printed in the terminal on the same machine. Stop the launcher with Ctrl+C when finished. Anyone with access to that session can publish. Keep the token private. The launcher listens on a random loopback port and passes requests to the Rust program. The browser never receives the database credentials. The game server needs no HTTP listener.

The default generation is `generations/season-1` with the `repack-1.02i` profile. Set `MU_GENERATION_DIR` to the absolute path of the installed Season 1 folder before starting the launcher if it differs. Use the same maps and NPCs as the target worlds. Restart the editor after changing either on disk. Publication validates against that installation. Each world also validates against its own files at startup.

## Edit and publish

1. Select a map and a zone. Click repeatedly inside overlapping rectangles to cycle through them. Use the zone list for individual selections. Scroll to zoom, hold Shift and drag to pan, press F to focus or 0 to fit.
2. Draw with D. Use V to select, drag a corner to resize, or nudge with the arrow keys. Endpoints are inclusive and can be reversed. A zone needs a cell with terrain attribute zero. The shaded rectangle describes possible births. It does not show live positions.
3. Choose a species, count, roam distance and facing. FE preserves the repack's fixed byte 254. FF rolls per birth. Edit species stats to change all zones that inherit them. Set max life or respawn time locally to override a single area, or clear either field to inherit again.
4. Download a JSON backup before closing the tab. Drafts live in memory. Undo and redo retain up to 100 edits. A backup includes the species, zones and source revision. Restoring a file replaces the whole draft after confirmation.
5. Review the changes and publish. PostgreSQL commits both lists together. The capacity check includes NPCs. A competing publication preserves your draft and rejects the write. Download your draft, reload the editor, import the backup and compare against the new revision. There is no automatic merge. A second publication is required to apply it.
6. To roll back, choose an earlier publication in History and publish it as a new revision. If a revision cannot be edited, the recovery dialogue can open an earlier one. If publication times out, check History before retrying. Previous revisions remain available.

## Work offline

```sh
python3 -B tools/spot-editor/build.py
```

Open `target/mu-spot-editor.html` in a modern browser. It contains the original conversion, terrain and editor in one file. Transfer a JSON backup to the connected editor to publish. The optional TOML exchange covers only zones and supports the importer's flat syntax. Comments are discarded. Stable IDs are assigned in order to legacy rows with no ID. Keep the JSON file for species changes. Imports and publication requests are limited to 2 MiB.

## Verify

Run `just spot-check` against a migrated development database or use these commands. The last check reads revision 1 regardless of later publications.

```sh
node --test tools/spot-editor/*.test.mjs
python3 -B -m unittest discover -s tools/spot-editor
cargo build --locked -p mu-world --example spot_editor
python3 -B tools/spot-editor/check_seed.py
```

The Node tests use Node 22 or newer. The browser and the launcher require no Node installation.
