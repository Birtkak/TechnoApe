#!/usr/bin/env bash
# Puts the game on the home server (ADR 0130): `bash tools/deploy.sh` does both halves, so they match;
# `server` builds the committed source in Docker there and restarts the container, `client` builds the friends' client and
# uploads it with data/ and the launcher as the zip the web page (http://$HOST:7780) hands out.
# `page` swaps only the page (deploy/web.py) under the server build already there: a restart, no new client needed.
# `backup` installs the hourly copy of the world (deploy/backup.sh); no restart.
# HOST is the server's Tailscale address: it works from anywhere the tailnet does.
set -euo pipefail
cd "$(dirname "$0")/.."
HOST="${HOST:-100.124.84.125}"
DIR=/mnt/user/appdata/technoape
what="${1:-all}"
[[ "$what" == all || "$what" == server || "$what" == client || "$what" == page || "$what" == backup ]] || { echo "usage: tools/deploy.sh [all|server|client|page|backup]" >&2; exit 2; }
version="$(git rev-parse --short HEAD) $(date '+%Y-%m-%d %H:%M')"

run="docker stop technoape-server >/dev/null 2>&1; docker rm -f technoape-server >/dev/null 2>&1
    docker run -d --name technoape-server --network host --restart unless-stopped       --stop-timeout 60 --label net.unraid.docker.webui=http://$HOST:7780/ \
      -v $DIR/data:/data -v /etc/localtime:/etc/localtime:ro technoape-server"

if [[ "$what" == page ]]; then
  git archive HEAD deploy/web.py | ssh "root@$HOST" "set -e; rm -rf $DIR/page; mkdir -p $DIR/page; tar -xm -C $DIR/page
    printf 'FROM technoape-server\nCOPY deploy/web.py /web.py\n' > $DIR/page/Dockerfile
    docker build -t technoape-server $DIR/page > $DIR/build.log 2>&1 || { tail -40 $DIR/build.log; exit 1; }
    set +e; $run"
fi

if [[ "$what" == backup ]]; then
  # cron reads Unraid's own folder on the flash drive, so the job outlives a reboot
  git archive HEAD deploy/backup.sh | ssh "root@$HOST" "set -e; tar -xm --strip-components=1 -C $DIR
    echo '7 * * * * /bin/bash $DIR/backup.sh >/dev/null 2>&1' > /boot/config/plugins/dynamix/technoape-backup.cron
    update_cron; bash $DIR/backup.sh"
fi

if [[ "$what" == all || "$what" == server ]]; then
  # the committed source only: no saves, bakes or build output
  git archive HEAD Cargo.toml Cargo.lock .cargo crates data deploy | ssh "root@$HOST" "rm -rf $DIR/src && mkdir -p $DIR/src && tar -xm -C $DIR/src"
  ssh "root@$HOST" "cd $DIR/src && docker build -f deploy/Dockerfile -t technoape-server . > $DIR/build.log 2>&1 || { tail -40 $DIR/build.log; exit 1; }
    $run"
fi

if [[ "$what" == all || "$what" == client ]]; then
  # the friends' build: any CPU with AVX2 (2013 on) and no Visual C++ runtime to install, not this PC's own CPU
  export PATH="$HOME/Tools/rust/cargo/bin:$PATH" CARGO_HOME="$HOME/Tools/rust/cargo" RUSTUP_HOME="$HOME/Tools/rust/rustup"
  source tools/dlss.sh
  RUSTFLAGS="-C target-cpu=x86-64-v3 -C target-feature=+crt-static" cargo build --profile play -p client "${DLSS[@]}" --target-dir target/friends
  stage=out/deploy/TechnoApe
  rm -rf out/deploy && mkdir -p "$stage"
  cp target/friends/play/technoape.exe "$stage/TechnoApe.exe"
  dlss_beside "$stage"
  cp crates/ffx/LICENSE.MIT "$stage/FSR3-LICENSE.txt"
  cp -r data "$stage/data"
  echo "$version" > "$stage/version.txt"
  cp "$stage/version.txt" out/deploy/version.txt
  python -I -c "import shutil; shutil.make_archive('out/deploy/TechnoApe', 'zip', 'out/deploy', 'TechnoApe')"
  ssh "root@$HOST" "mkdir -p $DIR/data/client"
  # the zip under another name first: a download in flight never gets half a file
  scp -q out/deploy/TechnoApe.zip "root@$HOST:$DIR/data/client/TechnoApe.zip.new"
  ssh "root@$HOST" "mv $DIR/data/client/TechnoApe.zip.new $DIR/data/client/TechnoApe.zip"
  # the version after its zip: a launcher never sees a version whose zip is not there yet
  scp -q out/deploy/version.txt "root@$HOST:$DIR/data/client/version.txt"
fi
echo "deployed $what ($version): http://$HOST:7780"
