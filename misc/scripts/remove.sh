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

# shellcheck disable=SC2034
{ ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }

source "$METADIR/$PACKAGE" 2> /dev/null || {
    fancy_message error $"%s is not installed" "$PACKAGE"
    exit 1
}

if ! dpkg -l "${_gives:-$_name}" &> /dev/null; then
    fancy_message error $"%s is not installed" "$PACKAGE"
    exit 1
fi

apt_package_transaction apply remove "${_gives:-$_name}" || {
    error_log 1 "remove $PACKAGE"
    exit 1
}

sudo rm -f "${METADIR:?}/${_name}"
sudo rm -f "/etc/apt/preferences.d/${_name//./-}-pin"
# vim:set ft=sh ts=4 sw=4 et:
