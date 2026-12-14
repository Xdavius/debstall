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

# Update should be self-contained and should use mutable functions or variables
# Color variables are ok, while "$USERNAME" and "$BRANCH" are needed

# The installer handles downloads, migration and preservation of local metadata.
if [[ -n ${GIT_USER:-} ]]; then
    bash "$PWD/install.sh" --update "file://$PWD"
    exit $?
fi

update_source="${UPDATE_URL:-https://raw.githubusercontent.com/Xdavius/debstall/main}"
update_channel="${USERNAME:-Xdavius/debstall} ${BRANCH:-main}"
(
    installer="$(mktemp)" || exit 1
    trap 'rm -f -- "$installer"' EXIT
    curl -fsSL -o "$installer" -- "$update_source/install.sh" || exit 1
    bash "$installer" --update "$update_source" "$update_channel"
)
exit $?
