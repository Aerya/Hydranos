#!/bin/sh
# Runs packaging/install.sh in a temporary folder, without root or docker, with
# stand-ins for the commands that need them. /etc/hydranos belongs to the
# service account, which can put a link there: what the installer does as root
# must not name a file inside that folder, and what it does there it does as
# the service account.
#
#   sh packaging/test-install-links.sh
set -eu

here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fail=0
check() { # check <what> <expected> <actual>
    if [ "$2" = "$3" ]; then echo "ok   $1 = $3"; else echo "FAIL $1: expected $2, got $3"; fail=1; fi
}

mkdir -p "$work/bin" "$work/stage"
log="$work/as-root.log"
export INSTALL_TEST_LOG="$log" INSTALL_TEST_CFG="$work/etc/hydranos"
real_chmod=$(command -v chmod)

# Every command that takes a path is logged when it runs as root and names
# something inside the config folder. INSTALL_TEST_AS is set by runuser.
for c in install chown chmod sed cp mv tee touch; do
    real=$(command -v "$c")
    cat > "$work/bin/$c" <<STUB
#!/bin/sh
if [ -z "\${INSTALL_TEST_AS:-}" ]; then
    for a in "\$@"; do
        case "\$a" in "\$INSTALL_TEST_CFG"/*) echo "$c \$*" >> "\$INSTALL_TEST_LOG"; break ;; esac
    done
fi
case $c in
    chown) exit 0 ;;
    install)
        # No other account to give files to here: drop -o and -g.
        n=\$#
        while [ "\$n" -gt 0 ]; do
            a=\$1; shift; n=\$((n - 1))
            case "\$a" in -o|-g) shift; n=\$((n - 1)) ;; *) set -- "\$@" "\$a" ;; esac
        done ;;
esac
exec $real "\$@"
STUB
done
cat > "$work/bin/id" <<'STUB'
#!/bin/sh
[ "${1:-}" = -u ] && echo 0
exit 0
STUB
cat > "$work/bin/runuser" <<'STUB'
#!/bin/sh
[ "$1" = -u ] && [ "$2" = hydranos ] && [ "$3" = -- ] || { echo "runuser $*" >&2; exit 1; }
shift 3
# What the service account may not change, it may not change here either.
if [ "$1" = chmod ] && [ -L "$3" ]; then
    echo "chmod: changing permissions of '$3': Operation not permitted" >&2
    exit 1
fi
INSTALL_TEST_AS=hydranos exec "$@"
STUB
printf '#!/bin/sh\nexit 0\n' > "$work/bin/systemctl"
"$real_chmod" 755 "$work/bin"/*

cp "$here/hydranos.service" "$work/stage/"
sed -e "s#^PREFIX=.*#PREFIX=$work/opt#" -e "s#^CFG=.*#CFG=$work/etc/hydranos#" \
    -e "s#^DATA=.*#DATA=$work/data#" -e "s#^UNIT=.*#UNIT=$work/hydranos.service#" \
    "$here/install.sh" > "$work/stage/install.sh"
printf '#!/bin/sh\n' > "$work/stage/hydranos"
printf '#!/bin/sh\n' > "$work/stage/hydranos-update"
printf 'data_dir = "./data"\napi_key = ""\n' > "$work/stage/default.toml.example"

run() { : > "$log"; (cd "$work/stage" && PATH="$work/bin:$PATH" sh ./install.sh) > "$work/out" 2>&1; }
cfg="$work/etc/hydranos/default.toml"

echo "== first install"
if run; then rc=0; else rc=$?; cat "$work/out"; fi
check "exit status" 0 "$rc"
check "commands run as root on a file of the config folder" "" "$(cat "$log")"
check "mode of default.toml" 600 "$(stat -c %a "$cfg")"
check "data_dir" "data_dir = \"$work/data\"" "$(grep '^data_dir' "$cfg")"
check "rest of the example" 1 "$(grep -c '^api_key = ""' "$cfg")"

echo "== upgrade"
"$real_chmod" 644 "$cfg"
echo 'api_key = "kept"' >> "$cfg"
if run; then rc=0; else rc=$?; cat "$work/out"; fi
check "exit status" 0 "$rc"
check "commands run as root on a file of the config folder" "" "$(cat "$log")"
check "mode of default.toml" 600 "$(stat -c %a "$cfg")"
check "config kept" 1 "$(grep -c '^api_key = "kept"' "$cfg")"

echo "== upgrade, default.toml being a link to a file of root's"
printf 'witness\n' > "$work/witness"
"$real_chmod" 644 "$work/witness"
rm "$cfg"
ln -s "$work/witness" "$cfg"
if run; then rc=0; else rc=$?; cat "$work/out"; fi
check "exit status" 0 "$rc"
check "commands run as root on a file of the config folder" "" "$(cat "$log")"
check "mode of the file the link names" 644 "$(stat -c %a "$work/witness")"
check "content of the file the link names" witness "$(cat "$work/witness")"

exit $fail
