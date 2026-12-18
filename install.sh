#!/bin/bash

#  ____  _____ ____ ____ _____  _    _     _
# |  _ \| ____| __ ) ___|_   _|/ \  | |   | |
# | | | |  _| |  _ \___ \ | | / _ \ | |   | |
# | |_| | |___| |_) |__) || |/ ___ \| |___| |___
# |____/|_____|____/____/ |_/_/   \_\_____|_____|
#
# Copyright (C) 2020-present
#
# This file is part of Debstall, based on Pacstall.
#
# Debstall is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, version 3 of the License
#
# Debstall is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
# GNU General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with Debstall. If not, see <https://www.gnu.org/licenses/>.

export METADIR="/var/lib/debstall/metadata"
export LOGDIR="/var/log/debstall/error_log"
export SCRIPTDIR="/usr/share/debstall"
builder_dir=/usr/share/makedebpkg
export PACDIR="/tmp/debstall-work"
export MAN8DIR="/usr/share/man/man8"
export MAN5DIR="/usr/share/man/man5"
export BASH_COMPLETION_DIR="/usr/share/bash-completion/completions"
export FISH_COMPLETION_DIR="/usr/share/fish/vendor_completions.d"
export REPO="https://raw.githubusercontent.com/Xdavius/debstall/main"
update_channel=''
updating=false
installer_dir=''
if [[ -f ${BASH_SOURCE[0]:-} ]]; then
    installer_dir="$(dirname -- "$(realpath -- "${BASH_SOURCE[0]}")")"
fi
if [[ ${1:-} == --update ]]; then
    updating=true
    REPO="${2:?Missing update source}"
    update_channel="${3:-}"
elif [[ -n $installer_dir && -x $installer_dir/apps/debstall-sh/bin/debstall-sh && -f $installer_dir/apps/debstall-sh/po/LINGUAS ]]; then
    REPO="file://$installer_dir"
fi
export DEBSTALL_USER="${SUDO_USER:-$(id -un)}"

# declare verbose debug output
declare -gx PS4=$'\E[0;10m\E[1m\033[1;31m\033[1;37m[\033[1;35m${BASH_SOURCE[0]##*/}:\033[1;34m${FUNCNAME[0]:-NOFUNC}():\033[1;33m${LINENO}\033[1;37m] - \033[1;33mDEBUG: \E[0;10m'

function set_colors() {
    # Colors
    export BOLD='\033[1m'
    export NC="\033[0m"

    export BLACK='\033[0;30m'
    export RED='\033[0;31m'
    export GREEN='\033[0;32m'
    export YELLOW='\033[0;33m'
    export BLUE='\033[0;34m'
    export PURPLE='\033[0;35m'
    export CYAN='\033[0;36m'
    export WHITE='\033[0;37m'

    export BRed='\033[1;31m'
    export BGreen='\033[1;32m'
    export BYellow='\033[1;33m'
    export PACCYAN='\e[38;5;30m'
    export PACYELLOW='\e[38;5;214m'
}

function fancy_message() {
    # $1 = type , $2 = message
    # Message types
    # 0 - info
    # 1 - warning
    # 2 - error
    if [[ -z ${1} || -z ${2} ]]; then
        return
    fi

    local MESSAGE_TYPE="${1}"
    local MESSAGE="${2}"

    case ${MESSAGE_TYPE} in
        info) echo -e "[${BGreen}+${NC}] ${BOLD}INFO${NC}: ${MESSAGE}" ;;
        warn) echo >&2 -e "[${BYellow}*${NC}] ${BOLD}WARNING${NC}: ${MESSAGE}" ;;
        error) echo >&2 -e "[${BRed}!${NC}] ${BOLD}ERROR${NC}: ${MESSAGE}" ;;
        *) echo >&2 -e "[${BOLD}?${NC}] ${BOLD}UNKNOWN${NC}: ${MESSAGE}" ;;
    esac
}

function stacktrace() {
    local catch=$?
    if ((catch!=0)) && ! ${ignore_stack}; then
        if [[ -n ${BASH_SOURCE[0]} && -f ${BASH_SOURCE[0]} ]]; then
	        local i stack_size=${#FUNCNAME[@]} func linen src trace content stack_color color_idx \
	            colors=(196 197 198 199 200 201 165 129 93 57 21 27 33 39 45 51 50 49 48 47 46 82 118 154 190 226 220 214 208 202)
	        echo -e "[${BRed}!${NC}] ${BOLD}ERROR${NC}: Stacktrace (most recent call last)" >&2
	        for ((i = stack_size - 1; i >= 1; i--)); do
	            color_idx=$(( (stack_size - 1 - i) % ${#colors[@]} ))
	            stack_color="\033[38;5;${colors[color_idx]}m"
	            ((i != stack_size - 1)) && func="${FUNCNAME[i - 1]}"
	            [[ -z ${func} ]] && func='MAIN'
	            [[ ${func} == "stacktrace" ]] && { unset func; trace="${RED}TRACEBACK${NC}"; }
	            linen="${BASH_LINENO[i - 1]}"
	            src="${BASH_SOURCE[i]}"
	            [[ -z ${src} ]] && src=non_file_source
	            echo -e " ${stack_color}${func:+├}${trace:+╰}─➤${GREEN}${func}${NC}${trace}${NC}${func:+()}${trace:+:} ${src%/*}/${PURPLE}${src##*/}${NC}:${YELLOW}${linen}${NC}" >&2
	            # shellcheck disable=SC2027
	            echo -e " ${stack_color}${func:+│}${trace:+ }${NC}  ${CYAN}╰───➤${NC} \033[38;5;242m"$(tail -n +"${linen}" "${src}" | head -n1)"${NC}" >&2
	        done
        fi
        fancy_message error "Installation failed. Exiting..."
        exit 1
    else
        export ignore_stack=false
        return "${catch}"
    fi
}
{ export ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }

function pre_check() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }

    if [[ ! -t 0 ]]; then
        NON_INTERACTIVE=true
        fancy_message warn "Reading input from pipe"
    fi

    if ! command -v apt-get &> /dev/null; then
        fancy_message error 'Run the Debstall installer on Debian with APT available.'
        return 1
    fi

    local previous_channel=''
    migrate_legacy=false
    rename_legacy=false
    if [[ -r /usr/share/pacstall/repo/update ]]; then
        previous_channel="$(< /usr/share/pacstall/repo/update)"
    fi
    case "$previous_channel" in
        'Xdavius/debstall '* | 'Xdavius/pacstall '* | 'Xdavius '*)
            if [[ -e /usr/bin/pacstall || -L /usr/bin/pacstall ]]; then
                if ! dpkg-query -S /usr/bin/pacstall >/dev/null 2>&1; then
                    rename_legacy=true
                fi
            fi
            if $rename_legacy || [[ ! -e /usr/bin/pacstall && ! -L /usr/bin/pacstall ]]; then
                [[ -e $METADIR/../.legacy-migrated ]] || migrate_legacy=true
            fi
            ;;
    esac
}

function pre_update() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local apt_lists
    eval "$(apt-config shell apt_lists Dir::State::Lists/d)" || return 1
    if [[ -z $(find "${apt_lists:-/var/lib/apt/lists}" -maxdepth 1 -name '*_Packages*' -mtime -7 -print -quit) ]]; then
        fancy_message info "Updating APT indexes"
        apt-get update || return 1
    fi
}

function install_deps() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    fancy_message info "Installing packages"
    local reply pkg
    local -a to_install=() client_deps=(
        sudo wget build-essential unzip git zstd iputils-ping aptitude bubblewrap
        jq distro-info-data gettext curl ca-certificates python3-apt
        mmdebstrap uidmap arch-test debian-archive-keyring
    )
    if ! $updating && [[ -t 0 ]]; then
        echo -ne "Do you want to install axel (faster downloads)? [y/N] "
        if read -r reply && [[ $reply == [Yy]* ]]; then
            client_deps+=(axel)
        fi
    fi

    for pkg in "${client_deps[@]}" spdx-licenses; do
        if [[ $(dpkg-query -W -f='${db:Status-Status}' "$pkg" 2>/dev/null) != installed ]]; then
            if [[ $pkg != spdx-licenses ]] || apt-cache show spdx-licenses >/dev/null 2>&1; then
                to_install+=("$pkg")
            fi
        fi
    done
    if ((${#to_install[@]})); then
        apt-get install -y "${to_install[@]}" || return 1
    fi
    if [[ $(dpkg-query -W -f='${db:Status-Status}' spdx-licenses 2>/dev/null) != installed ]]; then
        install_spdx_licenses || return 1
    fi
}

function install_spdx_licenses() (
    local staging
    staging="$(mktemp -d)" || return 1
    trap 'rm -rf -- "$staging"' EXIT
    chmod 755 "$staging" || return 1
    curl -fsSL -o "$staging/spdx-licenses.deb" \
        'https://ftp.debian.org/debian/pool/main/s/spdx-licenses/spdx-licenses_3.27.0+ds-1_all.deb' || return 1
    apt-get install -y "$staging/spdx-licenses.deb"
)

function fetch_client_file() {
    if [[ $REPO == file://* ]]; then
        cp -- "${REPO#file://}/$1" "$2"
    else
        curl -fsSL -o "$2" -- "$REPO/$1"
    fi
}

function build_dirs() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    fancy_message info "Making directories"
    mkdir -p "$SCRIPTDIR/repo" "$PACDIR" "$METADIR" "$LOGDIR" || return 1
    chown -- "$DEBSTALL_USER" "$PACDIR" "$LOGDIR"
}

function migrate_legacy_data() {
    local directory
    $migrate_legacy || return 0
    fancy_message info 'Copying data from the previous Debstall installation'
    for directory in /var/lib /var/log /var/cache; do
        [[ -d $directory/pacstall ]] || continue
        mkdir -p -- "$directory/debstall" || return 1
        cp -a --update=none -- "$directory/pacstall/." "$directory/debstall/" || return 1
    done
    if [[ -r /usr/share/pacstall/repo/pacstallrepo && ! -e $SCRIPTDIR/repo/debstallrepo ]]; then
        cp -- /usr/share/pacstall/repo/pacstallrepo "$SCRIPTDIR/repo/debstallrepo" || return 1
    fi
    touch -- "$METADIR/../.legacy-migrated"
}

function install_apps() (
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    fancy_message info "Preparing Debstall files"
    local staging client engine script lang pid failed=0
    local -a pids=() client_scripts=(add-repo apt-repo dep-tree error-log get-pacscript manage-repo
        package-groups quality-assurance query-info remove repo-upgrade repo-versions report runtime search candidates interactive search-candidates source-install update upgrade)
    local -a engine_scripts=(build bwrap checks error-log fetch-sources package-base package package-repository
        report runtime source-entry srcinfo target version-constraints)
    local -a builder_scripts=(artifacts batch batch-run cargo catalog-metadata chroot config debhelper debscript debian-source dkms git-source package-metadata recipe-worker)
    client="$installer_dir/apps/debstall-sh"
    engine="$installer_dir/apps/makedebpkg"

    if [[ $REPO == file://* ]]; then
        client="${REPO#file://}/apps/debstall-sh"
        engine="${REPO#file://}/apps/makedebpkg"
    else
        staging="$(mktemp -d)" || return 1
        trap 'rm -rf -- "$staging"' EXIT
        client="$staging/debstall-sh"
        engine="$staging/makedebpkg"
        mkdir -p "$client/"{bin,scripts,man,po,completion} "$engine/"{bin,etc,lib,scripts} || return 1
        fetch_client_file apps/debstall-sh/po/LINGUAS "$client/po/LINGUAS" || return 1
        for script in "${client_scripts[@]}"; do
            fetch_client_file "apps/debstall-sh/scripts/$script.sh" "$client/scripts/$script.sh" & pids+=("$!")
        done
        for script in "${engine_scripts[@]}"; do
            fetch_client_file "apps/makedebpkg/scripts/$script.sh" "$engine/scripts/$script.sh" & pids+=("$!")
        done
        for script in "${builder_scripts[@]}"; do
            fetch_client_file "apps/makedebpkg/lib/$script.sh" "$engine/lib/$script.sh" & pids+=("$!")
        done
        for lang in $(< "$client/po/LINGUAS"); do
            fetch_client_file "apps/debstall-sh/po/$lang.po" "$client/po/$lang.po" & pids+=("$!")
        done
        for script in Makefile bin/debstall-sh man/debstall-sh.8 man/debstall-sh.5 completion/bash completion/fish; do
            fetch_client_file "apps/debstall-sh/$script" "$client/$script" & pids+=("$!")
        done
        for script in Makefile bin/makedebpkg etc/makedebpkg.conf; do
            fetch_client_file "apps/makedebpkg/$script" "$engine/$script" & pids+=("$!")
        done
        for pid in "${pids[@]}"; do wait "$pid" || failed=1; done
        ((failed == 0)) || return 1
    fi

    make -C "$engine" install DESTDIR= || return 1
    make -C "$client" install DESTDIR= INSTALL_CATALOG=no || return 1

    for script in build bwrap checks fetch-sources package-base package srcinfo version-constraints clean-build; do
        rm -f -- "$SCRIPTDIR/scripts/$script.sh" || return 1
    done
    for script in apt-repo dep-tree get-pacscript manage-repo query-info search; do
        rm -f -- "$builder_dir/scripts/$script.sh" || return 1
    done

    if [[ ! -e $SCRIPTDIR/repo/debstallrepo && -r $SCRIPTDIR/repo/pacstallrepo ]]; then
        cp -- "$SCRIPTDIR/repo/pacstallrepo" "$SCRIPTDIR/repo/debstallrepo" || return 1
    fi
    if [[ ! -s $SCRIPTDIR/repo/debstallrepo ]]; then
        printf '%s\n' 'https://raw.githubusercontent.com/Xdavius/debstall-recipes/main' > "$SCRIPTDIR/repo/debstallrepo" || return 1
    fi
    if [[ -n $update_channel || ! -s $SCRIPTDIR/repo/update ]]; then
        printf '%s\n' "${update_channel:-Xdavius/debstall main}" > "$SCRIPTDIR/repo/update" || return 1
    fi
)

function read_client_version() {
    sed -nE 's/^version_number="([^"]+)"$/\1/p' /usr/bin/debstall-sh
}

function run_install() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    local previous_version='' installed_version
    set_colors
    ((EUID != 0)) && { fancy_message error "Must be root to install Debstall!"; ignore_stack=true; exit 1; }
    pre_check || return 1
    if $updating && [[ -r /usr/bin/debstall-sh ]]; then
        previous_version="$(read_client_version)" || return 1
    fi
    echo -e "${PACYELLOW}┌────────────────────────┐\n│   ${PACCYAN}Debstall Installer${PACYELLOW}   │\n└────────────────────────┘${NC}\n"
    pre_update || return 1
    install_deps || return 1
    build_dirs || return 1
    migrate_legacy_data || return 1
    install_apps || return 1
    if $rename_legacy; then
        rm -f -- /usr/bin/pacstall "$MAN8DIR/pacstall.8.gz" "$MAN5DIR/pacstall.5.gz" \
            "$BASH_COMPLETION_DIR/pacstall" "$FISH_COMPLETION_DIR/pacstall.fish" || return 1
    fi
    if $updating; then
        installed_version="$(read_client_version)" || return 1
        if [[ -n $previous_version && -n $installed_version ]]; then
            fancy_message info "Debstall updated: $previous_version -> $installed_version"
        elif [[ -n $installed_version ]]; then
            fancy_message info "Debstall version: $installed_version"
        fi
    fi
    fancy_message info 'Debstall is available as debstall-sh.'
    fancy_message info "Installation complete"
}

run_install
# vim:set ft=sh ts=4 sw=4 et:
