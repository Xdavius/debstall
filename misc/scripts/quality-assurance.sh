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

{ ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }

function parse_pr() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    IFS=':' read -ra ADDR <<< "$1"
    local provider user repo pr
    provider="${ADDR[0]}"
    user=$(echo "${ADDR[1]}" | cut -d'/' -f1)
    repo=$(echo "${ADDR[1]}" | cut -d'/' -f2)
    pr="$2"
    echo "$provider" "$user" "$repo" "$pr"
}

function parse_link() {
    { ignore_stack=false; set -o pipefail; trap stacktrace ERR RETURN; }
    unset login
    local provider="$1" user="$2" repo="$3" pr="$4"
    if [[ $provider == "github" ]]; then
        gh_provides=$(curl -s "https://api.github.com/repos/$user/$repo/pulls/$pr")
        head_repo_full_name=$(echo "$gh_provides" | jq -r '.head.repo.full_name')
        head_sha=$(echo "$gh_provides" | jq -r '.head.sha')
        login=$(echo "$gh_provides" | jq -r '.head.user.login')
        echo "https://raw.githubusercontent.com/$head_repo_full_name/$head_sha" "$login"
    else
        fancy_message error $"%b is not a valid provider!" "${CYAN}$provider${NC}"
        fancy_message sub $"available providers are: '%s'" "github"
        exit 1
    fi
}

metalink="${METAURL:-github:Xdavius/debstall-recipes}" number="$PRNUM" inst="$PACKAGE"
if [[ -z $number || -z $inst ]]; then
    fancy_message error $"'%s' and '%s' cannot be empty!" "number" "package"
    fancy_message sub $"use the syntax: %b" "-Qa ${GREEN}package${BYellow}#${YELLOW}NUM${NC}(${BPurple}@${PURPLE}metalink${NC})"
    exit 1
fi
read -r provider user repo pr <<< "$(parse_pr "$metalink" "$number")"
result="$(parse_link "$provider" "$user" "$repo" "$pr")" || return 1
read -r provider_url login <<< "$result"
[[ $provider_url =~ ^https://raw\.githubusercontent\.com/[a-zA-Z0-9._-]+/[a-zA-Z0-9._-]+/[a-fA-F0-9]{40}$ ]] || return 1
export DEBSTALL_CATALOG_FILE="$PACDIR-qa-catalog"
printf '%s\n' "$provider_url" > "$DEBSTALL_CATALOG_FILE" || return 1
fancy_message info $"Installing %b" "${GREEN}$inst${NC}(${PURPLE}$login${NC}:${RED}$pr${NC})"
apt_update || return 1
build_output="$PWD"
install_recipe_request "$inst@$provider_url"
