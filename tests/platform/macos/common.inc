# Sourced from the project root. Keep the lock through child exit and restoration.
umask 077
mkdir -p target
while ! mkdir target/.screen 2>/dev/null; do
    [ -d target/.screen ] || exit 1
    sleep 1
done
children= opened= front= mountpoint= private_home=
cleanup() {
    status=$?
    trap - EXIT
    trap '' INT HUP TERM
    set +e
    for pid in $opened; do
        # Not our child, so its unique path and the demo flag have to be enough.
        cmd=" $(ps -ww -p "$pid" -o command=) "
        case "$cmd" in *" --demo "*" $t"*) kill -TERM "$pid" ;; esac
    done
    for pid in $children; do
        # Require our direct child, its demo flag and this run's unique path.
        parent=$(ps -p "$pid" -o ppid= | tr -d ' ')
        [ "$parent" = "$$" ] || continue
        cmd=" $(ps -ww -p "$pid" -o command=) "
        case "$cmd" in *" $t/"*|*"=$t/"*) ;; *) status=1; continue;; esac
        case "$cmd" in
            *" --demo "*) kill -TERM "$pid" && wait "$pid" ;;
            *) status=1 ;;
        esac
    done
    if [ -n "$front" ]; then
        osascript -l JavaScript -e "ObjC.import('AppKit'); const a = $.NSRunningApplication.runningApplicationWithProcessIdentifier($front); if (!a.isTerminated && !a.active && !a.activateWithOptions(2)) throw Error('focus')" || status=1
    fi
    if [ -n "$mountpoint" ] && mount | grep -Fq " on $mountpoint ("; then
        hdiutil detach -quiet "$mountpoint" || status=1
    fi
    if [ -n "$private_home" ]; then rm -rf "$private_home" || status=1; fi
    rmdir target/.screen || status=1
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT HUP TERM
t=$(mktemp -d "$PWD/target/${0##*/}.XXXXXX")
echo "$t"
app="$PWD/target/test-app/Operating Layer.app/Contents/MacOS/operating-layer"
export OL_TEST_CLIPBOARD=1

alone() {
    [ "${ALONE:-}" = 1 ] || { echo 'ALONE=1 필요' >&2; exit 77; }
    front=$(osascript -l JavaScript -e "ObjC.import('AppKit'); $.NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier")
    case "$front" in ''|*[!0-9]*) exit 1;; esac
}

start_demo() {
    if [ -z "$private_home" ]; then private_home=$(mktemp -d /private/tmp/ol.XXXXXX); fi
    d="$private_home/Library/Application Support/local.operatinglayer.desktop/demo"
    mkdir -p "$d"
    if [ "$1" = --erase-test ]; then printf 'keep\n' > "$d/keep.txt"; fi
    if [ "$1" = --progress-test ]; then
        # The host otherwise takes full-display screenshots, including unrelated windows.
        set -- /usr/bin/sandbox-exec -p '(version 1)(allow default)(deny process-exec (literal "/usr/sbin/screencapture"))' "$app" --demo "$@"
    else
        set -- "$app" --demo "$@"
    fi
    if [ "${OL_RIGHTS:-}" = 1 ] && [ "$1" = "$app" ]; then
        # Started by the system it has the rights that were given to it, and not those of the terminal.
        shift
        : > "$t/err.txt"
        open -g -n --env HOME="$private_home" --env CFFIXED_USER_HOME="$private_home" --env OL_TEST_CLIPBOARD=1 \
            ${OL_TEST_LOCKED:+--env OL_TEST_LOCKED=1} --stderr "$t/err.txt" "$PWD/target/test-app/Operating Layer.app" --args "$@"
        ticks=40
        until demo=$(pgrep -f "MacOS/operating-layer .*$t") && [ -n "$demo" ]; do
            [ "$ticks" -gt 0 ] || { echo '앱이 켜지지 않았습니다' >&2; exit 1; }
            sleep 0.1
            ticks=$((ticks - 1))
        done
        opened="$demo $opened"
        return
    fi
    HOME="$private_home" CFFIXED_USER_HOME="$private_home" "$@" 2>"$t/err.txt" &
    demo=$!
    children="$demo $children"
}

finish_demo() {
    ticks=$(($1 * 4))
    while kill -0 "$demo" 2>/dev/null; do
        [ "$ticks" -gt 0 ] || { echo '시간 초과' >&2; exit 1; }
        sleep 0.25
        ticks=$((ticks - 1))
    done
    cat "$t/err.txt"
    case " $opened" in
        *" $demo "*) opened=${opened#* } ;;
        *) wait "$demo"; children=${children#* } ;;
    esac
    [ -s "$t/$2" ]
    if [ "$2" = r.json ]; then
        cat "$t/r.json"
        python3 -I - "$t/r.json" "${3:-}" <<'PY'
import json, sys
r = json.load(open(sys.argv[1]))
if (not r and sys.argv[2] != "drop") or (isinstance(r, dict) and r.get('failed')):
    sys.exit(1)
PY
    fi
}

# Visual check only. Never count a missing interaction as passed.
preview() {
    echo "화면만 확인합니다. $2" >&2
    start_demo --gallery "$t" "$(date +%Y-%m-%d)" "$1"
    finish_demo 180 done
    for page in $(printf '%s' "$1" | tr , ' '); do
        [ -s "$t/$page-light.png" ] && [ -s "$t/$page-dark.png" ] || exit 1
    done
    exit 77
}

fixture() {
    id="local.operatinglayer.fixture.$1.${t##*.}"
    fx="$t/$1.app/Contents"
    mkdir -p "$fx/MacOS"
    if [ ! -f "$t/fixture" ]; then
        swiftc -O tests/platform/macos/fixture.swift -o "$t/fixture"
    fi
    cp "$t/fixture" "$fx/MacOS/fixture"
    printf '<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>%s</string><key>CFBundleName</key><string>%s</string><key>CFBundleExecutable</key><string>fixture</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>' "$id" "$1" > "$fx/Info.plist"
    codesign --force --sign - "$t/$1.app"
    frames="$t/$1.json"
    "$fx/MacOS/fixture" "$frames" --demo ${2:-} &
    children="$! $children"
    ticks=60
    until [ -s "$frames" ]; do
        [ "$ticks" -gt 0 ] || exit 1
        sleep 0.1
        ticks=$((ticks - 1))
    done
}
