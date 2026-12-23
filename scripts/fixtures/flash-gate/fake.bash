# shellcheck shell=bash
# What the fake programs share. FAKE is the state directory of one case. A case
# changes a fake by writing a value to a file in FAKE/set.

value() {
    if [[ -e "${FAKE}/set/$1" ]]; then
        printf '%s\n' "$(<"${FAKE}/set/$1")"
    else
        printf '%s\n' "$2"
    fi
}

record() {
    printf '%s\n' "$*" >>"${FAKE}/commands"
}

kernel_log() {
    printf '%s\n' "$1" >>"${FAKE}/kernel-log"
}
