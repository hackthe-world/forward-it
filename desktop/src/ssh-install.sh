set -eu
umask 077
work=$(mktemp -d /var/lib/forward-it.XXXXXXXXXX)
trap 'rm -rf -- "$work"' EXIT
trap 'exit 1' HUP INT TERM
[ "$(stat -c %u:%g:%a "$work")" = 0:0:700 ] || { echo 'Unsafe staging directory ownership or mode.' >&2; exit 1; }
cat > "$work/bundle.tar"
printf '%s  %s\n' "$1" "$work/bundle.tar" | sha256sum -c - >/dev/null
tar -xf "$work/bundle.tar" -C "$work"
[ "$(stat -c %u:%g:%a "$work/install-relay.sh")" = 0:0:700 ] || { echo 'Unsafe installer ownership or mode.' >&2; exit 1; }
existing=no
if test -e /var/lib/forward-it/relay/frps.json; then existing=yes; fi
[ "$existing" = "$2" ] || { echo 'Relay configuration changed. Review setup again.' >&2; exit 1; }
if [ "$3" = upgrade ]; then
    bash "$work/install-relay.sh" --upgrade
else
    bash "$work/install-relay.sh" --config "$work/config"
fi
