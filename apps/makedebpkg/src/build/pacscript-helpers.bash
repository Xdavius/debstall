# SPDX-License-Identifier: GPL-3.0-or-later
# Target-only compatibility helpers; no host installation or interaction.
fancy_message() {
    local kind=${1:?} message=${2-} label
    shift 2
    case $kind in
        info) label=INFO;; warn) label=WARNING;; error) label=ERROR;; sub) label='>';;
        *) label=UNKNOWN;;
    esac
    case ${LANGUAGE:-${LC_ALL:-${LANG:-en}}} in
        fr*) case $kind in warn) label=AVERTISSEMENT;; error) label=ERREUR;; esac;;
    esac
    case $kind in
        info|sub) printf '[%s] ' "$label"; printf "$message\n" "$@";;
        *) { printf '[%s] ' "$label"; printf "$message\n" "$@"; } >&2;;
    esac
}
has_command() { local path; path=$(command -v -- "${1:?}") && [[ -x $path ]]; }
is_function() { declare -F -- "${1:?}" >/dev/null; }
is_array() { local declaration; declaration=$(declare -p -- "${1:?}" 2>/dev/null) && [[ $declaration == 'declare -a '* ]]; }
array.contains() {
    local -n _makedebpkg_array=${1:?}
    local _makedebpkg_item
    for _makedebpkg_item in "${_makedebpkg_array[@]}"; do [[ $_makedebpkg_item != "${2-}" ]] || return 0; done
    return 1
}
is_apt_package_installed() {
    local query=${1:?} package operator='' wanted='' current status
    package=$query
    if [[ $query =~ ^([^\<\>\=]+)(\<\=|\>\=|\<\<|\>\>|\=|\<|\>)(.+)$ ]]; then
        package=${BASH_REMATCH[1]}; operator=${BASH_REMATCH[2]}; wanted=${BASH_REMATCH[3]}
    fi
    status=$(dpkg-query -W -f='${db:Status-Status}' -- "$package" 2>/dev/null) || return 1
    [[ $status == installed ]] || return 1
    [[ -n $operator ]] || return 0
    current=$(dpkg-query -W -f='${Version}' -- "$package") || return 1
    case $operator in '<') operator=lt;; '>') operator=gt;; '<=') operator=le;; '>=') operator=ge;; '=') operator=eq;; esac
    dpkg --compare-versions "$current" "$operator" "$wanted"
}
is_package_installed() {
    is_apt_package_installed "$@" || return 1
    local version
    version=$(dpkg-query -W -f='${Version}' -- "${1%%[<>=]*}") || return 1
    [[ $version == *-makedebpkg[0-9]* || $version == *+makedebpkg[0-9]* || $version == *-pacscript* || $version == *-pacstall* ]]
}
download() {
    local source=${1:?} destination=${2:-${1##*/}}
    curl --fail --location --proto '=https' --proto-redir '=https' --output "$destination" -- "$source"
}
# Common message aliases used by PKGBUILD-style recipes.
msg() { fancy_message info "$@"; }
msg2() { fancy_message sub "$@"; }
warning() { fancy_message warn "$@"; }
error() { fancy_message error "$@"; }
die() { fancy_message error "$@"; exit 1; }
