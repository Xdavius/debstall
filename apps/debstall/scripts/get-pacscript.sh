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

# This script downloads pacscripts from the interwebs

{ ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }

if check_url "${URL}"; then
    if [[ $type == "install" ]]; then
        mkdir -p "$PACDIR" || {
            if ! [[ -w $PACDIR ]]; then
                suggested_solution $"Run '%b'" "${UCyan}sudo chown -R $DEBSTALL_USER:$DEBSTALL_USER $PACDIR${NC}"
            fi
        }
        if ! cd "$PACDIR"; then
            error_log 1 "install $PACKAGE"
            fancy_message error $"Could not enter %s" "$PACDIR"
            exit 1
        fi
    fi

    case "$URL" in
        *.pacscript | *packagelist | *.SRCINFO)
            FILE="${URL##*/}"
            [[ ${FILE} == ".SRCINFO" ]] && FILE="${PACKAGE}.SRCINFO"
            if ! curl --location -s -- "$URL" > "$FILE"; then
                error_log 1 "download $PACKAGE"
                fancy_message error $"Could not download %s" "$URL"
                exit 1
            fi
            unset FILE
            ;;
        *)
            if ! download -- "$URL" > /dev/null 2>&1; then
                error_log 1 "download $PACKAGE"
                fancy_message error $"Could not download %s" "$URL"
                exit 1
            fi
            ;;
    esac
    return 0
else
    error_log 1 "get $PACKAGE pacscript"
    # shellcheck disable=SC2034
    { ignore_stack=true; return 1; }
fi
# vim:set ft=sh ts=4 sw=4 et:
