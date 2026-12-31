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

# Lets the program with this name run until something stops it, if slow names it.
be_slow() {
    [[ "$1" == "$(value slow "")" ]] || return 0
    [[ ! -e "${FAKE}/set/stubborn" ]] || trap '' TERM
    printf '%s\n' "$$" >"${FAKE}/slow-process"
    read -r -t 60 <> <(:) || true
}

await_slow_program() {
    [[ -e "${FAKE}/set/slow" ]] || return 0
    for _ in {1..100}; do
        [[ ! -s "${FAKE}/slow-process" ]] || return 0
        read -r -t 0.1 <> <(:) || true
    done
}

record() {
    printf '%s\n' "$*" >>"${FAKE}/commands"
}

kernel_log() {
    printf '%s\n' "$1" >>"${FAKE}/kernel-log"
}
