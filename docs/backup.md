# Backup and restore

`ws backup` copies the database and your library (and any extra files you
list) to an [rclone](https://rclone.org) remote: another disk, a server, or a
cloud drive. You set the remote up once with `rclone config`; the workshop
never touches rclone's own configuration.

## Configure

Add a `[backup]` table to your config:

```toml
[backup]
remote = "your-remote:backups/manuscript-workshop"   # <remote>:<directory>
paths = ["notes"]          # extra files or directories to copy, relative to `root`
# root = "."               # what `paths` are relative to; default: the config file's directory
```

`--remote` on the command line overrides `remote`. The root of a remote
(`your-remote:`) is refused as a target. A `paths` entry may contain one `*`
in its last component (`notes*`, `*.md`); entries that match nothing are
skipped with a message.

## What a backup does

1. Writes a consistent copy of the database to
   `<data_dir>/snapshots/workshop-<UTC timestamp>.db` with SQLite's online
   backup, so the workshop can keep running.
2. Keeps the newest 14 snapshots locally.
3. Syncs the snapshots directory to the remote (so the remote also holds
   exactly the newest 14).
4. Copies the library directory and every `paths` entry to the remote. Copies
   never delete: a file you remove locally stays on the remote until you remove
   it there.

```sh
ws backup
ws backup --remote other-remote:somewhere
```

It is safe to run from a scheduler (cron, systemd timer, Task Scheduler).

## Restore

```sh
ws restore --from your-remote:backups/manuscript-workshop --to restored
```

`--to` must not exist or must be empty: restore never writes into a populated
directory, and it downloads into a temporary directory first, so a failed
restore leaves nothing behind. It prints the newest database snapshot. To use
it:

1. Stop the workshop.
2. Move the live `<data_dir>/workshop.db` (with its `-wal` and `-shm` files)
   aside.
3. Copy the restored snapshot to `<data_dir>/workshop.db`.
4. Copy the restored library back if you lost it.
5. Start the workshop.

## Check your backups

Restore into a scratch directory now and then and open the snapshot, for
example with `sqlite3 <snapshot> 'select count(*) from annotations'`.
