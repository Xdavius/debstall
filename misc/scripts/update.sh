#!/bin/bash

#     ____                  __        ____
#    / __ \____ ___________/ /_____ _/ / /
#   / /_/ / __ `/ ___/ ___/ __/ __ `/ / /
#  / ____/ /_/ / /__(__  ) /_/ /_/ / / /
# /_/    \__,_/\___/____/\__/\__,_/_/_/
#
# Copyright (C) 2020-present
#
# This file is part of Pacstall
#
# Pacstall is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, version 3 of the License
#
# Pacstall is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
# GNU General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with Pacstall. If not, see <https://www.gnu.org/licenses/>.

# Update should be self-contained and should use mutable functions or variables
# Color variables are ok, while "$USERNAME" and "$BRANCH" are needed

# The installer handles downloads, migration and preservation of local metadata.
if [[ -n ${GIT_USER:-} ]]; then
    bash "$PWD/install.sh" --update "file://$PWD"
    exit $?
fi

update_source="${UPDATE_URL:-https://raw.githubusercontent.com/Xdavius/debstall/develop}"
update_channel="${USERNAME:-Xdavius/debstall} ${BRANCH:-develop}"
(
    installer="$(mktemp)" || exit 1
    trap 'rm -f -- "$installer"' EXIT
    curl -fsSL -o "$installer" -- "$update_source/install.sh" || exit 1
    bash "$installer" --update "$update_source" "$update_channel"
)
exit $?
