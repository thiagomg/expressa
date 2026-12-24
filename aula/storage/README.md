# Project-file storage

Shared by the editor and server. Requires Rust 1.89 or newer for standard-library
file locking. This crate has no GTK, protobuf, or interpreter dependency.

`read` returns bytes and a SHA-256 content revision calculated from those exact
bytes. `save` requires `Expected::Missing` (exclusive creation) or the previously
read `Expected::Revision`. `Unversioned` is rejected. Identical contents have the
same revision; this is a content comparison, not a monotonic edit counter.

Writes stage a complete file beside the destination, synchronize it, check the
baseline again, and publish it through an atomic filesystem operation. Updates
never remove the original as a prerequisite to replacement. Unix mode bits and
effective write access are checked, and mode changes observed during staging are
respected. Windows updates use [ReplaceFileW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew)
to preserve the destination's DACL and named streams, with a native backup retained
or restored on exceptional replacement errors.

Each destination has a persistent advisory lock under `expressa/locks/` in the
user's cache. Windows uses `%LOCALAPPDATA%`. Unix uses an absolute
`$XDG_CACHE_HOME`, defaulting to `~/.cache` on Linux and `~/Library/Caches`
on macOS. The lock ID hashes the cache location, canonical parent directory
and destination name. It stays stable across creation and atomic replacement.
Keep the cache available and writable, and do not clear it during saves.
Processes using different caches or older versions do not share these locks.

Local saves can overlap for different files. A process-wide write guard excludes
saves during editor rename/delete operations. The server also serializes save,
rename and delete requests. The legacy name `.expressa-save.lock` and the
`.expressa-save-` prefix remain reserved and hidden from project listings.
Local project scans, server startup and saves remove empty legacy lock files
when an exclusive lock is available. Busy files are retried on later visits.
Symlinks and nonempty files are preserved.

Staging files stay beside the destination for atomic publication. Ordinary
failures remove them through RAII. At startup the server tries the lock ID
embedded in each staging filename and removes the file only if the existing
lock is available. It leaves unrecognized files, legacy staging files and Windows
recovery backups alone. External writers can still race the final check.
Directory replacement and filesystems lacking locking or atomic rename
semantics can also defeat coordination.

Publication is the commit point. A directory synchronization or backup-cleanup
failure after that point returns `Saved.warning`, not a false pre-commit error.
Callers must keep the new revision and report the warning. Conflict and other
pre-publication errors leave document state unsaved.

Run `cargo test -p expressa-aula-storage --locked`. Tests include injected failures,
exclusive creation, stale revisions, competing threads/processes, permission changes,
and preservation of binary conflict output. The ignored `writer_process` test is a
subprocess helper actually invoked by the competing-processes test. The Windows
test additionally checks explicit ACLs and NTFS named streams. The Linux/Windows
workflow is `.github/workflows/storage.yml`; native Windows execution is required
to validate its platform-specific behavior.
