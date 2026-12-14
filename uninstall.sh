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

# Colors
BOLD='\033[1m'
NC="\033[0m"

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'

BRed='\033[1;31m'
BGreen='\033[1;32m'
BYellow='\033[1;33m'

BIGreen='\033[1;92m'
BIRed='\033[1;91m'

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
        info) echo -e "[${BGreen}+${NC}] INFO: ${MESSAGE}" ;;
        warn) echo >&2 -e "[${BYellow}*${NC}] WARNING: ${MESSAGE}" ;;
        error) echo >&2 -e "[${BRed}!${NC}] ERROR: ${MESSAGE}" ;;
        *) echo >&2 -e "[${BOLD}?${NC}] UNKNOWN: ${MESSAGE}" ;;
    esac
}

if { dpkg-query -W -f='${db:Status-Status}\n' python3-debstall debstall 2>/dev/null || :; } | grep -Fxq installed; then
    fancy_message error 'Debstall is managed by APT. Use APT to remove it.'
    exit 1
fi

if [[ ! -t 0 ]]; then
    NON_INTERACTIVE=true
    fancy_message warn "Reading input from pipe"
fi

# Check if Debstall is installed
if [[ ! -x /usr/bin/debstall ]]; then
    fancy_message error "Debstall is not installed!"
    exit 1
fi

fancy_message info "You can keep the installed packages even after uninstalling Debstall"
fancy_message info "Choose between the options:"
echo "	1. Remove Debstall and installed packages."
echo "	2. Remove Debstall only (Keep installed packages)."

while true; do
    echo -ne "Type selection number [${BIRed}1${NC}/${BIGreen}2${NC}] "
    read -r reply || exit 1
    if [[ $reply == 1 || $reply == 2 ]]; then
        if [[ $reply == 1 ]]; then
            fancy_message info "Removing Debstall and installed packages..."

            # Remove packages
            if [[ -z $(debstall -L) ]]; then
                fancy_message warn "Nothing is installed using Debstall yet"
                fancy_message warn "Skipping package uninstallation"
            else
                for i in $(debstall -L); do
                    debstall -PR "$i"
                    rm -rfv "/etc/apt/preferences.d/${i//./-}-pin"
                done
            fi
            fancy_message info "Removing package metadata"
            sudo rm -rfv /var/lib/debstall/metadata/
        fi
        fancy_message info "Removing Debstall"
        sudo rm -v /usr/bin/debstall
        sudo rm -f /usr/bin/debstall-engine
        sudo rm -f /etc/apt/sources.list.d/debstall-local.list /etc/apt/preferences.d/debstall-local

        # Remove scripts and repos
        fancy_message info "Removing scripts and repositories"
        sudo rm -rfv /usr/share/debstall/
        # Remove translations and man pages
        sudo find /usr/share/locale -path '*/LC_MESSAGES/debstall.mo' -delete
        fancy_message info "Removing man pages"
        sudo rm -v /usr/share/man/man8/debstall.8.gz
        sudo rm -v /usr/share/man/man5/debstall.5.gz
        sudo rm -f /usr/share/bash-completion/completions/debstall /usr/share/fish/vendor_completions.d/debstall.fish

        # Remove logs
        fancy_message info "Removing log files"
        sudo rm -rfv /var/log/debstall/
        # Remove cache
        fancy_message info "Removing cache"
        sudo rm -rfv /usr/src/debstall/
        sudo rm -rfv /var/cache/debstall/
        # Remove tmp files
        fancy_message info "Removing temporary files"
        sudo rm -rfv /tmp/debstall-work/
        break
    fi
done
fancy_message info "Uninstallation complete. Thanks for using Debstall!"
# vim:set ft=sh ts=4 sw=4 et:
