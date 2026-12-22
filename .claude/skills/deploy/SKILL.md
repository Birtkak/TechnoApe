---
name: deploy
description: Deploy the server and the friends' client to the home server with tools/deploy.sh.
disable-model-invocation: true
---

# Deploy to the home server (ADR 0130)

This restarts the live server friends play on. Only run it when the developer asks.

1. Commit first: `deploy.sh` builds the **committed** source, not the working tree.
2. `bash tools/deploy.sh [all|server|client]`:
   - builds in Docker on the box and restarts the container (`docker stop` saves first by sending `stop` to the
     server's stdin);
   - builds the friends' client (`target/friends`, any AVX2 CPU) into a zip. A double-clicked friends' build
     updates itself from the page before play (ADR 0297).
   - `page` swaps only the web page under the running build (a restart, no new client); `backup` installs the hourly
     copy of the world (no restart; restoring is described in `deploy/backup.sh`).
3. Check: `python -I deploy/web_test.py`. The page (port 7780 on the box's Tailscale address; `HOST` in
   `tools/deploy.sh`) shows the server's output and the download.
