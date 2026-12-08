# Patched dependencies

- **xattr 0.2.3** (via gpui 0.2.2 → gpui_http_client → zed-async-tar). Recent `libc` releases
  removed `ENOATTR` on Linux and Android, where it has always been the same value as `ENODATA`.
  The only change is in `src/sys/mod.rs`. macOS and Windows build the same as upstream.
  Remove this patch when gpui moves to a newer xattr.

- **librespot-core 0.8.0** (Spotify). Upstream ends the whole program (`exit(1)`) when the
  account isn't Premium; for LumiFi that would close the player. The only change is in
  `check_catalogue` in `src/session.rs`: it logs instead, and LumiFi reads the account type
  itself and signs out with a message. And in `src/dealer/manager.rs`, the dealer can be started
  again after a failed start or a `close` (upstream leaves it without a builder).
