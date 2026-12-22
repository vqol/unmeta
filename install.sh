#!/bin/bash
# builds unmeta and installs it: the app + the command line tool. mac and linux. run it again to update
# usage: ./install.sh [--yes]     yes = don't ask, just get what's missing
# or without having the code: curl -fsSL https://raw.githubusercontent.com/vqol/unmeta/main/install.sh | bash
# macs still come with bash 3.2, so nothing newer than that in here. it also needs ${name} in front of anything that's not plain ascii

# not next to the code? then get the code first, and go on with the install.sh in there
if [ -z "${BASH_SOURCE[0]}" ] || [ ! -f "$(dirname "${BASH_SOURCE[0]}")/desktop/Cargo.toml" ]; then
    # the rest of this file is still coming in, and curl complains when nobody reads it
    [ -n "${BASH_SOURCE[0]}" ] || cat >/dev/null
    from=https://github.com/vqol/unmeta to="$HOME/.unmeta"
    no() { echo "✗ $1" >&2; exit 1; }
    # without these, git on a mac is only a popup
    if [ "$(uname -s)" = Darwin ] && ! xcode-select -p >/dev/null 2>&1; then
        xcode-select --install >/dev/null 2>&1
        no "needs apple's command line tools. a window just asked to install them, say yes and run this again when it's done"
    fi
    command -v git >/dev/null || no "needs git, install that first"
    export GIT_TERMINAL_PROMPT=0
    if [ -e "$to" ]; then
        [ "$(git -C "$to" config remote.origin.url 2>/dev/null | sed 's/\.git$//')" = "$from" ] || no "$to is there already and it's not unmeta. move it somewhere else and run this again"
        [ -z "$(git -C "$to" status --porcelain)" ] || no "something in $to was changed, so it's not getting updated. run $to/install.sh to install it like that"
        echo "getting the newest unmeta.."
        git -C "$to" fetch -q --depth 1 origin main && git -C "$to" checkout -q --detach FETCH_HEAD || no "couldn't update $to"
    else
        echo "getting unmeta.."
        # gh knows who you are, for as long as the repo is private
        git clone -q --depth 1 "$from" "$to" 2>/dev/null || { command -v gh >/dev/null && gh repo clone "$from" "$to" -- -q --depth 1; } || no "couldn't download it from $from"
    fi
    # what's coming in is this file, not the keyboard
    if (: </dev/tty) 2>/dev/null; then exec bash "$to/install.sh" "$@" </dev/tty; else exec bash "$to/install.sh" "$@" </dev/null; fi
fi
cd "$(dirname "$0")" || exit 1
os=$(uname -s); yes=; [ "$1" = --yes ] && yes=1
path0=$PATH
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
log=$(mktemp "${TMPDIR:-/tmp}/unmeta-install.XXXXXX")

# ---- the logo. it's assets/logo.svg, one letter for every half a character. . = nothing there
mark=(
    .......auup.........
    .....mggqqgu........
    .....gqvkkvqqaap....
    ...maqkddddkvvqgu...
    .fggvkddddddddkvga..
    .gqkdddddhwdddddvg..
    agkdddddeixdddddkgf.
    uqdwwwwwiiihwwwwkg..
    uvdwwwsxiiiiswwwma..
    pqdwwxrrrrrrriwwmuf.
    .umwworrrrrrrrwwwaa.
    .pmllljrbbbrjlllwmg.
    .gmlllllbbbslllllag.
    .gmlllllobrllllltua.
    .gancccccjccccntagf.
    .pgpnncccccccnpuuf..
    ..agaptnccccnppf....
    ...fpppatnntpg......
    .......puaaugf......
    ........fpapf.......
)
colors=('174;205;246' '8;28;109' '69;117;246' '81;202;251' '26;112;150' '127;159;221' '209;237;253' '48;153;202' '8;67;111' '36;86;183' '120;219;251' '63;141;250' '131;192;250' '99;136;248' '23;65;152' '161;187;239' '180;235;252' '9;47;113' '39;116;191' '122;157;249' '192;221;249' '151;229;252' '64;176;251' '17;86;136')
# same ones for terminals that only know 256, like the one on older macs
colors256=(153 17 69 81 24 110 195 68 23 25 117 69 111 69 24 147 153 17 31 111 153 117 75 24)
# the word: which quarters of a character are filled in. straight parts fill whole ones, so they stay in one piece
word=(
    00000000000000000000000000000000000000ef000000000
    ef000fd0ffefffd0ffefffcefffd08ef3fd40ffff58e73bf4
    ff000ff0ff000ff0ff000ff000ff0ffcccff00ff000ccccff
    ff000ff0ff000ff0ff000ff000ff0ff0000000ff00ff000ff
    bfdc7ff0ff000ff0ff000ff000ff03fdcef100bfc4bfdc7ff
)
quarters=(' ' ▘ ▝ ▀ ▖ ▌ ▞ ▛ ▗ ▚ ▐ ▜ ▄ ▙ ▟ █)

# ---- the screen. everything on it gets drawn again every time, in the middle, so it doesn't matter when it changes size

fancy=; [ -t 1 ] && [ -z "$NO_COLOR" ] && [ "${TERM:-dumb}" != dumb ] && fancy=1
true=; case "$COLORTERM" in truecolor | 24bit) true=1 ;; esac
off=; bold=; dim=; red=; green=; low=
if [ $fancy ]; then off=$'\e[0m'; bold=$'\e[1m'; dim=$'\e[38;5;245m'; red=$'\e[38;5;203m'; green=$'\e[38;5;81m'; low=$'\e[38;5;239m'; fi

W=0 H=0 LW=0 LH=0 frame=0 changed=1
step=0 part=0 shown=0 words= failed= question= hint=
secret=99 busy= wave=-1 waveX=0 waveY=0 details= feed=() keys= TOP=0

# a color for the terminal. $1 = 38 for the letter, 48 for behind it, $2 = "r;g;b" or a number
paint() { if [ $true ]; then REPLY=$'\e['"$1;2;$2m"; else REPLY=$'\e['"$1;5;$2m"; fi; }

# the logo's blue at $1 out of $2
fade() {
    local t=$(($1 * 1000 / ($2 > 1 ? $2 - 1 : 1)))
    if [ ! $true ]; then local c=(81 81 75 75 69 63 63); paint 38 "${c[t * 6 / 1000]}"; return; fi
    # #5ee7f7, #36a6ff, #4a55f2
    if ((t < 500)); then paint 38 "$((94 - 40 * t / 500));$((231 - 65 * t / 500));$((247 + 8 * t / 500))"
    else t=$((t - 500)); paint 38 "$((54 + 20 * t / 500));$((166 - 81 * t / 500));$((255 - 13 * t / 500))"; fi
}

# the logo as characters with their color, in cell[]. next to each other, on top of each other, or just the word, whatever fits
arrange() {
    local s x y a b f abc=abcdefghijklmnopqrstuvwx pal mx=0 wx=24 wy=3
    s=$(stty size </dev/tty 2>/dev/null) || s="24 80"
    H=${s% *} W=${s#* }; ((H > 0 && W > 0)) || { H=24 W=80; }
    if ((W >= 77 && H >= 24)); then LW=73 LH=10
    elif ((W >= 53 && H >= 30)); then LW=49 LH=16 mx=14 wx=0 wy=11
    elif ((W >= 53)); then LW=49 LH=5 mx=-1 wx=0 wy=0
    else LW=0 LH=0; fi
    # hot: til which frame there's something behind it. glint: what it looks like when the light goes over it
    # filled in = the background, not a block: those have gaps between them when the terminal puts space between its lines
    local on=$'\e[7m' un=$'\e[27m'
    cell=() glint=() hot=(); for ((x = 0; x < LW * LH; x++)); do cell[x]=' ' glint[x]=' ' hot[x]=0; done
    if ((LW > 0 && mx >= 0)); then
        if [ $true ]; then pal=("${colors[@]}"); else pal=("${colors256[@]}"); fi
        for ((y = 0; y < 10; y++)); do for ((x = 0; x < 20; x++)); do
            a=${mark[y * 2]:x:1} b=${mark[y * 2 + 1]:x:1} s=
            [ "$a$b" = .. ] && continue
            [ "$b" = . ] || { f=${abc%%$b*}; paint 38 "${pal[${#f}]}"; s=$REPLY; }
            if [ "$a" = . ]; then s+='▄'
            elif [ "$b" = . ]; then f=${abc%%$a*}; paint 38 "${pal[${#f}]}"; s="${REPLY}${on}▄"
            else f=${abc%%$a*}; paint 48 "${pal[${#f}]}"; s+="${REPLY}▄"; fi
            cell[y * LW + mx + x]="${s}${off}"
            case "$a$b" in .*) s='▄' ;; *.) s="${on}▄" ;; *) s="${on} " ;; esac
            glint[y * LW + mx + x]="${bold}${s}${off}"
        done; done
    fi
    if ((LW > 0)); then
        for ((y = 0; y < 5; y++)); do for ((x = 0; x < 49; x++)); do
            a=$((16#${word[y]:x:1})); ((a)) || continue
            s=${quarters[a]}; (((a & 3) == 3)) && s="${on}${quarters[15 - a]}${un}"
            cell[(y + wy) * LW + wx + x]=$s glint[(y + wy) * LW + wx + x]=$s
        done; done
    fi
    # the line is as wide as the logo
    SW=$((LW ? LW : W - 4)); ((SW < 10)) && SW=10
    blue=(); for ((x = 0; x < SW; x++)); do fade $x $SW; blue[x]=$REPLY; done
    logo
    changed=
    printf '\e[2J'
}

# secret = how far it's decrypted. everything right of that is still scrambled.
# after that it's something to play with: touch it and scrambled bytes show up, only behind it, the logo itself stays
logo() {
    local hex=0123456789abcdef x y s i d g=$((frame % 70 * 3 - 20)) a b
    drawn=() busy=
    for ((y = 0; y < LH; y++)); do
        s=
        for ((x = 0; x < LW; x++)); do
            i=$((y * LW + x))
            if ((x >= secret + 6)); then s+="$low${hex:RANDOM % 16:1}$off"; continue; fi
            if ((wave >= 0)); then
                a=$((x > waveX ? x - waveX : waveX - x)) b=$((y > waveY ? (y - waveY) * 2 : (waveY - y) * 2))
                d=$((a > b ? a + b / 2 : b + a / 2))
                ((d <= wave && d > wave - 4)) && hot[i]=$((frame + 1 + RANDOM % 5))
            fi
            if ((x >= secret)); then s+="${hex:RANDOM % 16:1}"
            elif ((hot[i] > frame)) && busy=1 && [ "${cell[i]}" = ' ' ]; then
                if [ $failed ]; then s+="$red${hex:RANDOM % 16:1}$off"
                elif ((hot[i] - frame > 2)); then s+="${blue[x * SW / LW]}${hex:RANDOM % 16:1}$off"
                else s+="$dim${hex:RANDOM % 16:1}$off"; fi
            elif ((x + y >= g && x + y < g + 3)); then s+=${glint[i]}
            else s+=${cell[i]}; fi
        done
        drawn[y]=$s
    done
    if ((wave >= 0)); then busy=1; wave=$((wave + 4)); ((wave > LW + 24)) && wave=-1; fi
}

splash() { waveX=$1 waveY=$2 wave=0; }

# a mouse over the logo. it comes as "row 3, column 7 of the screen"
touch_at() { # column, row, clicked
    local x=$(($1 - 1 - (W - LW) / 2)) y=$(($2 - 1 - TOP)) i j
    ((LH > 0 && x >= -3 && x < LW + 3 && y >= -1 && y <= LH)) || return
    [ $3 ] && splash $x $y
    for ((j = y - 1; j <= y + 1; j++)); do for ((i = x - 3; i <= x + 3; i++)); do
        ((j >= 0 && j < LH && i >= 0 && i < LW)) && hot[j * LW + i]=$((frame + 3 + RANDOM % 9))
    done; done
}

# whatever was pressed since last time. bash 3.2 can't wait less than a second for a key, dd can
listen() {
    keys=; [ $mouse ] || return
    local all rest one
    all=$(dd bs=4096 count=1 2>/dev/null </dev/tty)
    while [[ $all =~ $'\e'\[\<([0-9]+)\;([0-9]+)\;([0-9]+)([Mm]) ]]; do
        one=${BASH_REMATCH[0]}; rest=${BASH_REMATCH[4]}
        if [ "$rest" = M ] && ((BASH_REMATCH[1] < 3)); then touch_at ${BASH_REMATCH[2]} ${BASH_REMATCH[3]} 1
        else touch_at ${BASH_REMATCH[2]} ${BASH_REMATCH[3]} ""; fi
        all=${all%%"$one"*}${all#*"$one"}
    done
    # arrows and such start with this, they're not letters
    case "$all" in *$'\e'*) all= ;; esac
    keys=$all
    [ -z "$all" ] || [ -n "$question" ] && return
    case "$all" in
        *l* | *L*) if [ $details ]; then details=; else details=1; fi ;;
        *) ((LW > 0)) && splash $((RANDOM % LW)) $((RANDOM % LH)) ;;
    esac
}

# one line. $1 = what, $2 = how wide that is on screen
put() { local x=$(((W - $2) / 2)); ((x < 0)) && x=0; page+=("$(printf '%*s' $x '')$1"); }

draw() {
    [ $fancy ] || return
    ((frame % 25 == 0)) && [ "$(stty size </dev/tty 2>/dev/null)" != "$H $W" ] && changed=1
    [ $changed ] && arrange
    local i n w s right top name hex=0123456789abcdef
    ((LH > 0)) && if [ -n "$busy" ] || ((wave >= 0 || secret < LW || frame % 70 < 34)); then logo; fi
    page=()
    if ((LH > 0)); then for s in "${drawn[@]}"; do put "$s" $LW; done; else put "${bold}unmeta$off" 6; fi
    page+=('' '')
    s= i=0
    for name in check build install; do
        if ((i < step)); then s+="$green$name$off"; elif ((i == step)); then s+="$bold$name$off"; else s+="$low$name$off"; fi
        ((i < 2)) && s+="    "; i=$((i + 1))
    done
    put "$s" 25
    # the part that isn't done yet has a light going through it, so you can tell it's alive
    # it slides to where it should be, jumping looks broken
    ((shown < part)) && shown=$((shown + 1 + (part - shown) / 6))
    n=$((shown * SW / 1000)) s=
    for ((i = 0; i < SW; i++)); do
        w=$(((i + SW * 9 - frame % SW) % SW))
        if ((i == n - 1 && n < SW)) && [ ! $failed ]; then s+="$off${bold}━$off"; elif ((i < n)); then s+="${blue[i]}━"; elif [ $failed ]; then s+="${red}━"
        elif ((w < 3)); then s+=$'\e[38;5;247m━'; elif ((w < 7)); then s+=$'\e[38;5;242m━'; else s+=$'\e[38;5;236m━'; fi
    done
    page+=(''); put "$s$off" $SW; page+=('')
    # what it's doing on the left, how far on the right. a question takes the whole line
    if [ -n "$question" ]; then right="[Y/n]" name=$question; else right="$((shown / 10))%" name=$words; fi
    name=${name:0:SW-7}
    s="$dim"; [ -n "$question" ] && s="$bold"; [ $failed ] && s="$red"
    put "$s$name$off$(printf '%*s' $((SW - ${#name} - ${#right})) '')$dim$right$off" $SW
    if [ $details ]; then
        page+=('')
        for ((i = 0; i < 5; i++)); do
            name=${feed[i]:0:SW-2}; s=$low; ((i > 1)) && s=$'\e[38;5;242m'; ((i > 3)) && s=$dim
            put "$s$name$off$(printf '%*s' $((SW - ${#name})) '')" $SW
        done
    fi
    if [ $mouse ] && [ ! $failed ] && ((H > ${#page[@]} + 3)); then
        s="l  details"; ((LH > 0)) && s="poke the logo      l  details"
        page+=('' ''); put "$low$s$off" ${#s}
    fi
    # in one go, or it flickers
    top=$(((H - ${#page[@]}) / 2)); ((top < 0)) && top=0
    TOP=$top
    s=$'\e[H'; for ((i = 0; i < top; i++)); do s+=$'\e[K\n'; done
    for ((i = 0; i < ${#page[@]} && i + top < H; i++)); do ((i)) && s+=$'\n'; s+="${page[i]}"$'\e[K'; done
    printf '%s\e[J' "$s"
}

tick() { frame=$((frame + 1)); listen; draw; sleep 0.04; }

job=
leave() {
    [ $mouse ] && { printf '\e[?1003l\e[?1006l'; stty "$mouse" </dev/tty; mouse=; }
    [ $fancy ] && [ $screen ] && printf '\e[?25h\e[?7h\e[?1049l%s' "$off"; screen=
}
bye() { leave; [ -n "$job" ] && kill "$job" 2>/dev/null; }
screen= mouse=   # mouse = how the terminal was set before we listened to it
trap bye EXIT
trap 'exit 130' INT TERM
trap changed=1 WINCH

say() { words=$1; if [ $fancy ]; then draw; else echo "$1"; fi; }

die() {
    [ $fancy ] && [ $screen ] && { failed=1 question=
        # locked again
        splash $((LW / 2)) $((LH / 2)); for ((k = 0; k < 22; k++)); do ((k == 9)) && for ((i = 0; i < LW * LH; i++)); do hot[i]=99999999; done; tick; done; }
    leave
    printf '\n%s✗ %s%s\n' "$red" "$1" "$off"; shift
    for l in "$@"; do printf '  %s\n' "$l"; done
    echo; exit 1
}

ask() {
    [ $yes ] && return 0
    [ -t 0 ] || return 1
    local a=; question=$1
    if [ $mouse ]; then
        while :; do tick; case "$keys" in [yYnN]* | $'\n'* | $'\r'*) a=$keys; break ;; esac; done
    else printf '%s [Y/n] ' "$1"; read -r a; fi
    question=; [ $mouse ] && draw
    case "$a" in n* | N*) return 1 ;; esac
}

# something slow with nothing to count
wait_for() { # what, command...
    say "$1"; shift
    "$@" >"$log" 2>&1 </dev/null & job=$!
    while kill -0 $job 2>/dev/null; do if [ $fancy ]; then tick; else sleep 0.2; fi; done
    wait $job; local code=$?; job=; return $code
}

# what cargo's on, in words
doing() {
    case "$1" in
        *unicorn*) words="building the emulator, this one takes a while" ;;
        *unmeta*) words="building unmeta" ;;
        *) words="building ${1%%,*}" ;;
    esac
}

# the last few it started on, for when they want to see it
more() {
    local l; feed=()
    while IFS= read -r l; do feed+=("${l#   }"); done < <(tail -c 4000 "$log" | tr '\r' '\n' | sed -n 's/^ *Compiling \([^ ]* v[^ ]*\).*/   \1/p' | tail -5)
}

build() {
    # unicorn's build gives up without pkg-config, and a mac doesn't come with one. all it wants to know is if unicorn
    # is installed already, and "false" says no to everything
    command -v pkg-config >/dev/null || export PKG_CONFIG=false
    # cargo counts for us when it thinks somebody's looking
    CARGO_TERM_PROGRESS_WHEN=always CARGO_TERM_PROGRESS_WIDTH=100 CARGO_TERM_COLOR=never CARGO_PROFILE_RELEASE_STRIP=symbols \
        cargo build --release --locked -p unmeta -p unmeta-desktop >"$log" 2>&1 </dev/null & job=$!
    local last code
    step=1; say "downloading what it's made of"
    [ $fancy ] || echo "building, a few minutes the first time"
    while kill -0 $job 2>/dev/null; do
        if [ ! $fancy ]; then sleep 0.2; continue; fi
        if ((frame % 4 == 0)); then
            last=$(tail -c 2000 "$log" | tr '\r' '\n' | grep -E '[0-9]+/[0-9]+: ' | tail -1)
            [ $details ] && more
            if [[ $last =~ ([0-9]+)/([0-9]+):\ (.*) ]]; then
                code=$((BASH_REMATCH[1] * 1000 / (BASH_REMATCH[2] + 1))); ((code > part)) && part=$code
                doing "${BASH_REMATCH[3]}"
            fi
        fi
        tick
    done
    wait $job; code=$?; job=
    if [ $code != 0 ]; then
        words="that didn't work"
        local said=(); while IFS= read -r last; do said+=("$last"); done < <(tr '\r' '\n' <"$log" | grep -vE '^ *(Building|Compiling|Downloaded|Downloading) |^ *$' | tail -15)
        die "couldn't build it" "${said[@]}" "" "everything it said is in $log"
    fi
    part=1000; [ $fancy ] && { splash $((LW / 2)) $((LH / 2)); while ((shown < 1000)); do tick; done; }
}

# ---- what it needs

tools() {
    say "looking for what it needs"
    if [ "$os" = Darwin ]; then
        if ! xcode-select -p >/dev/null 2>&1; then
            xcode-select --install >/dev/null 2>&1
            die "needs apple's command line tools" "a window just asked to install them. say yes, and run this again when it's done"
        fi
    elif ! command -v cc >/dev/null; then
        die "needs a c compiler" "debian / ubuntu: sudo apt install build-essential cmake" "fedora: sudo dnf install gcc gcc-c++ cmake" "arch: sudo pacman -S base-devel cmake"
    fi
    if ! command -v cmake >/dev/null; then
        if [ "$os" = Darwin ] && command -v brew >/dev/null; then
            ask "cmake is missing. get it with homebrew?" || die "can't build without cmake"
            wait_for "getting cmake" brew install cmake || die "homebrew couldn't install cmake" "what it said is in $log"
        elif [ "$os" = Darwin ]; then die "needs cmake" "get homebrew from https://brew.sh, then run this again"
        else die "needs cmake" "debian / ubuntu: sudo apt install cmake" "fedora: sudo dnf install cmake" "arch: sudo pacman -S cmake"; fi
    fi
    if ! command -v cargo >/dev/null; then
        ask "rust is missing. get it from rustup.rs?" || die "can't build without rust"
        # downloaded first, so half a script never runs
        wait_for "getting rust" curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o "$log.rustup" \
            && wait_for "getting rust" sh "$log.rustup" -y --profile minimal
        local code=$?; rm -f "$log.rustup"; hash -r
        [ $code = 0 ] && command -v cargo >/dev/null || die "couldn't install rust" "what it said is in $log"
    fi
}

# ---- putting it where it goes

mac_app() { # program, where
    local new="$2/.unmeta-new.app" to="$2/unmeta.app" v
    if [ -e "$to" ] && ! grep -q io.github.vqol.unmeta "$to/Contents/Info.plist" 2>/dev/null; then
        die "$to is there already and it's not this unmeta" "move it somewhere else and run this again"
    fi
    v=$(sed -n 's/^version = "\(.*\)"/\1/p' desktop/Cargo.toml | head -1)
    rm -rf "$new"; mkdir -p "$new/Contents/MacOS" "$new/Contents/Resources" && cp "$1" "$new/Contents/MacOS/unmeta-app" || return 1
    cat >"$new/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>io.github.vqol.unmeta</string>
<key>CFBundleName</key><string>unmeta</string>
<key>CFBundleExecutable</key><string>unmeta-app</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$v</string>
<key>CFBundleVersion</key><string>$v</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
P
    # only looks, so it's fine when this doesn't work
    local set="$new/icon.iconset" s
    mkdir -p "$set"
    for s in 16 32 128 256; do
        sips -z $s $s android/res/drawable-nodpi/mark.png --out "$set/icon_${s}x$s.png"
        sips -z $((s * 2)) $((s * 2)) android/res/drawable-nodpi/mark.png --out "$set/icon_${s}x$s@2x.png"
    done >/dev/null 2>&1
    iconutil -c icns "$set" -o "$new/Contents/Resources/icon.icns" >/dev/null 2>&1
    rm -rf "$set" "$to" && mv "$new" "$to"
}

place() {
    step=2; say "putting it in place"
    local from="${CARGO_TARGET_DIR:-target}/release" bin="$HOME/.local/bin" apps
    # next to it first, then a rename. copying over a program that's open breaks it
    mkdir -p "$bin" && cp "$from/unmeta" "$bin/.unmeta-new" && mv -f "$bin/.unmeta-new" "$bin/unmeta" || die "couldn't write to $bin"
    if [ "$os" = Darwin ]; then
        apps=/Applications; [ -w $apps ] || { apps="$HOME/Applications"; mkdir -p "$apps"; }
        mac_app "$from/unmeta-app" "$apps" || die "couldn't write to $apps"
        app="$apps/unmeta.app"
    else
        local share="${XDG_DATA_HOME:-$HOME/.local/share}"
        app="$bin/unmeta-app"
        mkdir -p "$share/applications" "$share/icons/hicolor/256x256/apps"
        cp "$from/unmeta-app" "$bin/.unmeta-new" && mv -f "$bin/.unmeta-new" "$app" || die "couldn't write to $bin"
        cp android/res/drawable-nodpi/mark.png "$share/icons/hicolor/256x256/apps/unmeta.png"
        printf '[Desktop Entry]\nType=Application\nName=unmeta\nComment=Unlock encrypted apps\nExec="%s" %%F\nIcon=unmeta\nCategories=Development;\n' "$app" >"$share/applications/unmeta.desktop"
    fi
    on_path "$bin"
    step=3; say installed
}

# so plain `unmeta` works. one line in the shell's own settings, and only when it isn't there yet
on_path() {
    case ":$path0:" in *":$1:"*) return ;; esac
    local rc line='export PATH="$HOME/.local/bin:$PATH"'
    case "${SHELL##*/}" in
        zsh) rc="${ZDOTDIR:-$HOME}/.zshrc" ;;
        # mac terminals start bash as a login shell, that one doesn't read .bashrc
        bash) rc="$HOME/.bashrc"; [ "$os" = Darwin ] && rc="$HOME/.bash_profile" ;;
        fish) rc="${XDG_CONFIG_HOME:-$HOME/.config}/fish/config.fish"; line='fish_add_path "$HOME/.local/bin"' ;;
        *) rc="$HOME/.profile" ;;
    esac
    hint="open a new terminal first, this one doesn't know the command yet"
    if ! grep -qsxF "$line" "$rc"; then
        # a new .bash_profile would hide an old .profile
        [ "$rc" = "$HOME/.bash_profile" ] && [ ! -e "$rc" ] && [ -e "$HOME/.profile" ] && rc="$HOME/.profile"
        mkdir -p "$(dirname "$rc")" && printf '\n# unmeta\n%s\n' "$line" >>"$rc" || { hint="couldn't change $rc. put this in there yourself: $line"; return; }
    fi
}

if [ $fancy ]; then
    # its own screen, so what was in the terminal comes back after
    screen=1; printf '\e[?1049h\e[?25l\e[?7l'
    if [ -t 0 ] && mouse=$(stty -g </dev/tty 2>/dev/null); then stty -icanon -echo min 0 time 0 </dev/tty; printf '\e[?1003h\e[?1006h'; fi
    for ((secret = -6; secret < 76; secret += 3)); do tick; done
    secret=99 busy=1
fi
tools
build
place
rm -f "$log"
open=; [ "$os" = Darwin ] && [ -t 0 ] && [ ! $yes ] && ask "installed. open it now?" && open=1
[ $fancy ] && [ ! $open ] && for ((i = 0; i < 25; i++)); do tick; done
leave
printf '\n%s✓%s unmeta is installed' "$green" "$off"
echo; echo "  app       $(echo "$app" | sed "s|^$HOME|~|")"
echo "  command   unmeta game.apk out"
[ -n "$hint" ] && printf '%s  %s%s\n' "$dim" "$hint" "$off"
echo
[ $open ] && open "$app"
exit 0
