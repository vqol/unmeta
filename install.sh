#!/bin/bash
# builds unmeta and installs it: the app + the command line tool, and everything those need. mac and linux, windows has install.ps1.
# run it again to update
# usage: ./install.sh [--yes] [--small]     yes = no questions, small = without java, jadx and ghidra (2 GB, they make the source code)
# whatever's here already gets used and not downloaded again, unmeta too when it's the newest
# or without having the code: curl -fsSL https://raw.githubusercontent.com/vqol/unmeta/main/install.sh | bash
# macs still come with bash 3.2, so nothing newer than that in here. it also needs ${name} in front of anything that's not plain ascii

no() { echo "✗ $1" >&2; exit 1; }

# the emulator's build reads c headers with clang's library, and that one needs clang's own headers. there can be one without the other
libclang() {
    local f h
    [ -n "$LIBCLANG_PATH" ] && return
    for h in /usr/lib*/clang/*/include/stdbool.h /usr/lib*/llvm*/lib*/clang/*/include/stdbool.h /usr/lib/llvm/*/lib*/clang/*/include/stdbool.h; do
        [ -e "$h" ] || continue
        for f in /usr/lib*/llvm*/lib*/libclang[-.]*so* /usr/lib/llvm/*/lib*/libclang[-.]*so* /usr/lib*/libclang[-.]*so* /usr/lib/*-linux-gnu/libclang[-.]*so*; do
            [ -e "$f" ] && return
        done
    done
    return 1
}

# so the window can play sounds
alsa() { command -v pkg-config >/dev/null && pkg-config --exists alsa; }

# what the system itself has to have. everything else gets its own folder and nobody has to be admin for it
basics() {
    if [ "$(uname -s)" = Darwin ]; then
        # without these, git on a mac is only a popup
        xcode-select -p >/dev/null 2>&1 && return
        xcode-select --install >/dev/null 2>&1
        echo "a window just asked to install apple's command line tools. say yes, this goes on by itself when that's done.."
        until xcode-select -p >/dev/null 2>&1; do sleep 3; done
        return
    fi
    local c missing= root= get
    for c in git curl tar make cc c++; do command -v $c >/dev/null || missing="$missing $c"; done
    libclang || missing="$missing libclang"
    alsa || missing="$missing alsa"
    [ -n "$missing" ] || return 0
    if command -v apt-get >/dev/null; then get="apt-get update -q && apt-get install -y -q git curl ca-certificates tar build-essential libclang-dev pkg-config libasound2-dev"
    elif command -v dnf >/dev/null; then get="dnf install -y git curl tar make gcc gcc-c++ clang pkgconf-pkg-config alsa-lib-devel"
    elif command -v pacman >/dev/null; then 
        # a fresh one has no list of packages yet. an old list isn't touched, arch breaks when only some things get updated
        get="ls /var/lib/pacman/sync/*.db >/dev/null 2>&1 || pacman -Sy; pacman -S --needed --noconfirm git curl tar base-devel clang alsa-lib"
    elif command -v zypper >/dev/null; then get="zypper --non-interactive install git curl tar gzip make gcc gcc-c++ clang-devel pkg-config alsa-devel"
    else no "needs these, and doesn't know how to get them on this system:$missing"; fi
    echo "getting what's missing from your system:$missing"
    if [ "$(id -u)" != 0 ]; then
        command -v sudo >/dev/null || no "needs these, and there's no sudo to install them with:$missing"
        root=sudo; echo "that needs your password, sudo asks for it"
    fi
    $root sh -c "$get" </dev/null || no "couldn't install those. try it yourself, then run this again:$missing"
    # those two aren't commands, they have a check of their own
    for c in $missing; do case $c in libclang | alsa) $c ;; *) command -v $c >/dev/null ;; esac || no "still no $c, install that first"; done
}

# not next to the code? then get the code first, and go on with the install.sh in there
if [ -z "${BASH_SOURCE[0]}" ] || [ ! -f "$(dirname "${BASH_SOURCE[0]}")/desktop/Cargo.toml" ]; then
    # the rest of this file is still coming in, and curl complains when nobody reads it
    [ -n "${BASH_SOURCE[0]}" ] || cat >/dev/null
    from=https://github.com/vqol/unmeta to="$HOME/.unmeta"
    basics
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
basics
os=$(uname -s) yes= small= notes=() there=()
for a in "$@"; do case "$a" in --yes) yes=1 ;; --small) small=1 ;; *) no "there's no $a, only --yes and --small" ;; esac; done
path0=$PATH
have="${HOME:?}/.unmeta-tools"   # what we got ourselves
export PATH="$HOME/.cargo/bin:$have/cmake/bin:$have/cmake/CMake.app/Contents/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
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
    for name in check build install extras; do
        if ((i < step)); then s+="$green$name$off"; elif ((i == step)); then s+="$bold$name$off"; else s+="$low$name$off"; fi
        ((i < 3)) && s+="    "; i=$((i + 1))
    done
    put "$s" 35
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
    # newer gcc leaves the emulator's biggest atomics to a library of its own. not everybody has that one, and older ones don't need it
    if [ "$os" = Linux ] && echo 'int main(void) { return 0; }' | cc -x c - -o "$log.try" -latomic 2>/dev/null; then export RUSTFLAGS="$RUSTFLAGS -C link-arg=-latomic"; fi
    rm -f "$log.try"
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

# is version $1 at least $2?
newer() {
    local a b c d x; IFS=. read -r a b x <<<"$1"; IFS=. read -r c d x <<<"$2"
    a=${a%%[!0-9]*} b=${b%%[!0-9]*}
    [ -n "$a" ] && { ((a > c)) || ((a == c && ${b:-0} >= d)); }
}

# where everything goes
bin="$HOME/.local/bin" app="$HOME/.local/bin/unmeta-app" apps=
if [ "$os" = Darwin ]; then
    apps=/Applications; [ -w $apps ] || apps="$HOME/Applications"
    app="$apps/unmeta.app"
fi

# which code this is, or nothing when somebody changed it
code() { [ -e .git ] && [ -z "$(git status --porcelain --untracked-files=no 2>/dev/null)" ] && git rev-parse HEAD 2>/dev/null; }

# is exactly this one installed? then there's nothing to build
newest() {
    local c; c=$(code) && [ -n "$c" ] && [ "$(cat "$have/.unmeta-is" 2>/dev/null)" = "$c" ] && [ -x "$bin/unmeta" ] && [ -e "$app" ]
}

tools() {
    say "looking for what it needs"
    local rust=1.90 v
    command -v cmake >/dev/null && there+=(cmake)
    v=$(cargo --version 2>/dev/null); v=${v#cargo }
    [ -n "$v" ] && newer "$v" $rust && there+=(rust)
    [ ${#there[@]} != 0 ] && { say "here already: ${there[*]}"; [ $fancy ] && for ((k = 0; k < 25; k++)); do tick; done; }
    if ! command -v cmake >/dev/null; then
        size=0
        case "$os-$(uname -m)" in
            Darwin-*) url=macos-universal sum=be9f3faeeaf7921cc2d77cea711dd5e6f72c63af2810cacd9205b3ce8d1593c9 ;;
            Linux-x86_64) url=linux-x86_64 sum=3cb3dd247b6a1de2d0f4b20c6fd4326c9024e894cebc9dc8699758887e566ca7 ;;
            Linux-aarch64) url=linux-aarch64 sum=a343c6294f770742904e6a6792e0956b5ff8212abfb63cac99237de2e210fa0f ;;
            *) die "needs cmake, and there's none ready for this kind of computer" ;;
        esac
        url="https://cmake.org/files/v3.31/cmake-3.31.10-$url.tar.gz"
        fetch cmake 3.31.10 0 0; hash -r
        command -v cmake >/dev/null || die "couldn't get cmake" "what it said is in $log"
    fi
    if [ -n "$v" ] && ! newer "$v" $rust && command -v rustup >/dev/null; then
        # theirs is too old. this one goes next to it, what they use stays how it is
        wait_for "getting a newer rust" rustup toolchain install 1.97.0 --profile minimal || die "couldn't get a newer rust, yours is ${v%% *}" "what it said is in $log"
        export RUSTUP_TOOLCHAIN=1.97.0
    elif [ -z "$v" ] || ! newer "$v" $rust; then
        # one from the system's packages can be too old, rustup's goes first then
        export RUSTUP_INIT_SKIP_PATH_CHECK=yes
        # downloaded first, so half a script never runs
        wait_for "getting rust" curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o "$log.rustup" \
            && wait_for "getting rust" sh "$log.rustup" -y --profile minimal
        local code=$?; rm -f "$log.rustup"; hash -r
        [ $code = 0 ] && command -v cargo >/dev/null || die "couldn't install rust" "what it said is in $log"
    fi
}

# ---- putting it where it goes

mac_app() { # program, where
    local new="$2/.unmeta-new.app" to="$2/unmeta.app"
    if [ -e "$to" ] && ! grep -q io.github.vqol.unmeta "$to/Contents/Info.plist" 2>/dev/null; then
        die "$to is there already and it's not this unmeta" "move it somewhere else and run this again"
    fi
    desktop/mac.sh "$1" "$new" && rm -rf "$to" && mv "$new" "$to"
}

place() {
    step=2; say "putting it in place"
    local from="${CARGO_TARGET_DIR:-target}/release"
    # next to it first, then a rename. copying over a program that's open breaks it
    mkdir -p "$bin" && cp "$from/unmeta" "$bin/.unmeta-new" && mv -f "$bin/.unmeta-new" "$bin/unmeta" || die "couldn't write to $bin"
    if [ "$os" = Darwin ]; then
        mkdir -p "$apps"
        mac_app "$from/unmeta-app" "$apps" || die "couldn't write to $apps"
    else
        local share="${XDG_DATA_HOME:-$HOME/.local/share}"
        mkdir -p "$share/applications" "$share/icons/hicolor/256x256/apps"
        cp "$from/unmeta-app" "$bin/.unmeta-new" && mv -f "$bin/.unmeta-new" "$app" || die "couldn't write to $bin"
        cp android/res/drawable-nodpi/mark.png "$share/icons/hicolor/256x256/apps/unmeta.png"
        printf '[Desktop Entry]\nType=Application\nName=unmeta\nComment=Unlock encrypted apps\nExec="%s" %%F\nIcon=unmeta\nCategories=Development;\n' "$app" >"$share/applications/unmeta.desktop"
    fi
    mkdir -p "$have" && code >"$have/.unmeta-is"
}

# ---- the big ones that turn code back into source code. unmeta works without them, so nothing in here stops the install

# a file out of somebody's release on github: url, sum, size
asset() { # owner/repo, tag, what the name looks like
    local l key=(); url= sum= size=
    [ -n "$GITHUB_TOKEN" ] && key=(-H "Authorization: Bearer $GITHUB_TOKEN")
    # they come one after the other, with the address last
    while IFS= read -r l; do
        case "$l" in
            '"size"'*) size=${l##*[: ]} ;;
            '"digest"'*) sum=${l##*sha256:}; sum=${sum%\"} ;;
            '"browser_download_url"'*) url=${l#*: }; url=${url//\"/}; [[ ${url##*/} =~ ^$3$ ]] && return; url= sum= ;;
        esac
    done < <(curl -fsSL --retry 3 "${key[@]+"${key[@]}"}" "https://api.github.com/repos/$1/releases/tags/$2" | grep -oE '"(size|digest|browser_download_url)": *("[^"]*"|[0-9]+)' | sed 's/": */": /')
    return 1
}

# java's own people have a list for this
java_asset() {
    local l o=linux a=x64; url= sum= size=
    [ "$os" = Darwin ] && o=mac
    case "$(uname -m)" in arm64 | aarch64) a=aarch64 ;; esac
    while IFS= read -r l; do
        case "$l" in
            '"checksum"'*) sum=${l#*: \"}; sum=${sum%\"} ;;
            '"link"'*) url=${l#*: \"}; url=${url%\"} ;;
            '"size"'*) size=${l##*[: ]}; case "$url" in *.tar.gz) return ;; esac ;;
        esac
    done < <(curl -fsSL --retry 3 "https://api.adoptium.net/v3/assets/latest/25/hotspot?os=$o&architecture=$a&image_type=jdk" | grep -oE '"(size|checksum|link)": *("[^"]*"|[0-9]+)' | sed 's/": */": /')
    return 1
}

# url, sum and size -> its own folder. the bar goes from $3 to $4 with it
fetch() { # name, version, from, to
    local new="${have:?}/.new" at n top f
    [ "$(cat "$have/$1/.unmeta-version" 2>/dev/null)" = "$2" ] && { part=$4; return 0; }
    rm -rf "${have:?}/.new"; mkdir -p "$new/in" || return 1
    f="$new/${url##*/}"
    say "getting $1"
    curl -fsSL --retry 3 -o "$f" "$url" >"$log" 2>&1 </dev/null & job=$!
    while kill -0 $job 2>/dev/null; do
        if [ ! $fancy ]; then sleep 0.2; continue; fi
        if ((frame % 6 == 0)); then
            at=$(wc -c <"$f" 2>/dev/null) || at=0; at=$((at))
            ((at > 0 && size > 0)) && words="getting $1, $((at / 1000000)) of $((size / 1000000)) MB" part=$(($3 + ($4 - $3) * (at / 1000) / (size / 1000 + 1)))
        fi
        tick
    done
    wait $job; n=$?; job=
    [ $n = 0 ] || return 1
    if command -v sha256sum >/dev/null; then n=$(sha256sum "$f"); else n=$(shasum -a 256 "$f"); fi
    [ -n "$sum" ] && [ "${n%% *}" = "$sum" ] || { echo "$1 isn't the file it should be: ${n%% *} instead of $sum" >"$log"; return 1; }
    case "$f" in
        *.zip)
            # not everybody has unzip, but everybody who builds has cmake and that can do it
            if command -v unzip >/dev/null; then wait_for "unpacking $1" unzip -q "$f" -d "$new/in"
            else wait_for "unpacking $1" sh -c 'cd "$1" && cmake -E tar xf "$2"' - "$new/in" "$f"; fi ;;
        *) wait_for "unpacking $1" tar xzf "$f" -C "$new/in" ;;
    esac || return 1
    # most have one folder with everything in it
    top="$new/in"; set -- "$1" "$2" "$3" "$4" "$top"/*; [ $# = 5 ] && [ -d "$5" ] && top=$5
    echo "$2" >"$top/.unmeta-version" && rm -rf "${have:?}/${1:?}" && mv "$top" "$have/$1"; n=$?
    rm -rf "${have:?}/.new"
    part=$4; return $n
}

# a java that's here already, in home. it has to be a whole jdk, ghidra compiles our script with it
find_java() {
    local h
    for h in "$have/java" "$have/java/Contents/Home" "$JAVA_HOME" "$(java -XshowSettings:properties -version 2>&1 </dev/null | sed -n 's/^ *java.home = //p')" \
        "$(/usr/libexec/java_home -v 25+ 2>/dev/null)" /opt/homebrew/opt/openjdk*/libexec/openjdk.jdk/Contents/Home /usr/local/opt/openjdk*/libexec/openjdk.jdk/Contents/Home /usr/lib/jvm/*; do
        [ -n "$h" ] && [ -x "$h/bin/javac" ] && newer "$(sed -n 's/^JAVA_VERSION="\(.*\)"/\1/p' "$h/release" 2>/dev/null)" 25.0 && { home=$h; return; }
    done
    return 1
}

find_jadx() {
    local p; home=
    [ -x "$have/jadx/bin/jadx" ] && return
    p=${JADX:-$(command -v jadx)} && [ -x "$p" ] || return 1
    # follow it to where it really is, and only when that looks like jadx
    while [ -L "$p" ]; do case "$(readlink "$p")" in /*) p=$(readlink "$p") ;; *) p=$(dirname "$p")/$(readlink "$p") ;; esac; done
    p=$(cd "$(dirname "$p")/.." && pwd); [ -d "$p/lib" ] && [ -x "$p/bin/jadx" ] && home=$p
    return 0
}

find_ghidra() {
    local h p; home=
    p=$(command -v ghidraRun); while [ -L "$p" ]; do case "$(readlink "$p")" in /*) p=$(readlink "$p") ;; *) p=$(dirname "$p")/$(readlink "$p") ;; esac; done
    for h in "$have/ghidra" "$GHIDRA_INSTALL_DIR" "${p%/*}" /opt/homebrew/opt/ghidra/libexec /usr/local/opt/ghidra/libexec /home/linuxbrew/.linuxbrew/opt/ghidra/libexec /opt/ghidra* /Applications/ghidra* "$HOME"/ghidra*; do
        [ -n "$h" ] && [ -x "$h/support/analyzeHeadless" ] && { home=$h; return; }
    done
    return 1
}

find_adb() {
    local d; home=
    command -v adb >/dev/null && return
    for d in "$ADB" "$have/adb/adb" "$ANDROID_HOME/platform-tools/adb" "$ANDROID_SDK_ROOT/platform-tools/adb" "$HOME/Library/Android/sdk/platform-tools/adb" "$HOME/Android/Sdk/platform-tools/adb"; do [ -n "$d" ] && [ -x "$d" ] && return; done
    return 1
}

# is it here? then unmeta gets to know where, an app doesn't see what a terminal sees
mine() { # name
    home=; "find_$1" || return 1
    there+=("$1")
    case "$home" in '' | "$have"/*) ;; *) mkdir -p "$have" && { [ -L "$have/$1" ] || [ ! -e "$have/$1" ]; } && ln -sfn "$home" "$have/$1" ;; esac
    return 0
}

extras() {
    local jadx=v1.5.7 ghidra=Ghidra_12.2_build again="for now. run this again to try again" home n
    step=3 part=0 shown=0; say "looking for the rest"
    if ! mine adb; then
        n=linux sum=214548146cadb2ca3508143d8a1d4be4c59de5bb837253e3ede89ed74cf450d1 size=9571024
        [ "$os" = Darwin ] && n=darwin sum=df21339b9371fef9b19264404338dc686f59a88a1dce634b963da344909001d6 size=16597626
        url=https://dl.google.com/android/repository/platform-tools_r37.0.3-$n.zip
        # google only makes one for intel and amd on linux
        if [ "$os-$(uname -m)" = Linux-aarch64 ]; then notes+=("google has no adb for this kind of chip. your system's packages do, that's for getting apps off a phone")
        else fetch adb 37.0.3 0 50 || notes+=("couldn't get adb, so no apps from a phone $again"); fi
    fi
    [ $small ] && return
    # these two always get looked for, so the list at the end is right
    local own_jadx= own_ghidra=; mine jadx && own_jadx=1; mine ghidra && own_ghidra=1
    if ! mine java; then
        if ! java_asset || ! fetch java "${url##*/}" 50 280; then notes+=("couldn't get java, so no source code $again"); return; fi
    fi
    if [ ! $own_jadx ] && ! { asset skylot/jadx $jadx 'jadx-[0-9.]+\.zip' && fetch jadx $jadx 280 400; }; then notes+=("couldn't get jadx, so no .java files $again"); fi
    if [ ! $own_ghidra ]; then
        if ! { asset NationalSecurityAgency/ghidra $ghidra 'ghidra_.*_PUBLIC_.*\.zip' && fetch ghidra $ghidra 400 1000; }; then notes+=("couldn't get ghidra, so no .cs files $again"); fi
    fi
    ghidra_part || notes+=("couldn't build ghidra's part for this kind of chip, so no .cs files $again")
    rm -rf "${have:?}/.new"
}

# ghidra only comes ready for intel and amd, and not for macs at all. everybody else builds that part themselves, it has a script for it
ghidra_part() {
    local chip g="$have/ghidra"
    case "$os-$(uname -m)" in
        Darwin-arm64) chip=mac_arm_64 ;;
        Darwin-*) chip=mac_x86_64 ;;
        Linux-aarch64) chip=linux_arm_64 ;;
        *) return 0 ;;
    esac
    [ -d "$g" ] || return 0
    [ -n "$(find "$g/" -path "*/os/$chip/decompile" 2>/dev/null)" ] && return 0
    # somebody else's isn't ours to change
    [ ! -L "$g" ] && find_java || return 1
    wait_for "building ghidra's part for this chip, a few minutes" env JAVA_HOME="$home" GRADLE_USER_HOME="$have/.new/gradle" \
        sh -c 'cd "$1/support/gradle" && sh ./gradlew --no-daemon buildNatives' - "$g" && [ -n "$(find "$g/" -path "*/os/$chip/decompile")" ]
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
    # login bash reads just the first of these that exists
    if [ "$rc" = "$HOME/.bash_profile" ] && [ ! -e "$rc" ]; then
        if [ -e "$HOME/.bash_login" ]; then rc="$HOME/.bash_login"
        elif [ -e "$HOME/.profile" ]; then rc="$HOME/.profile"; fi
    fi
    if ! grep -qsxF "$line" "$rc"; then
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
if newest; then there+=(unmeta); else tools; build; place; fi
on_path "$bin"
extras
part=1000; [ $fancy ] && while ((shown < 1000)); do tick; done
step=4; say installed
rm -f "$log"
open=; [ "$os" = Darwin ] && [ -t 0 ] && [ ! $yes ] && ask "installed. open it now?" && open=1
[ $fancy ] && [ ! $open ] && for ((i = 0; i < 25; i++)); do tick; done
leave
printf '\n%s✓%s unmeta is installed' "$green" "$off"
echo; echo "  app       $(echo "$app" | sed "s|^$HOME|~|")"
echo "  command   unmeta app.apk out"
[ ${#there[@]} = 0 ] || { l=$(printf ', %s' "${there[@]}"); echo "  had it    ${l#, }"; }
# adb was here already? then there can be phones it knows
case " ${there[*]-} " in *" adb "*)
    l=$("$bin/unmeta" adb known 2>/dev/null | head -10 | sed 's/$/, /' | tr -d '\n'); [ -n "$l" ] && echo "  phones    ${l%, }" ;;
esac
for a in "${notes[@]+"${notes[@]}"}"; do printf '%s  %s%s\n' "$dim" "$a" "$off"; done
[ -n "$hint" ] && printf '%s  %s%s\n' "$dim" "$hint" "$off"
echo
[ $open ] && open "$app"
exit 0
