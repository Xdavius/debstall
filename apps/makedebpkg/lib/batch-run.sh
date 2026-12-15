#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin LC_ALL=C.UTF-8 DEBIAN_FRONTEND=noninteractive
export DEBSTALL_DEPENDENCY_CACHE=/tmp/debstall-dependency-cache
export DEBSTALL_RUNTIME_SOURCES=/tmp/debstall-session-sources
export DEBSTALL_RUNTIME_STATUS=/tmp/debstall-session-status
read -r count < /tmp/session/count
mkdir -p /tmp/session-output
cp /var/lib/dpkg/status /tmp/debstall-session-status
mkdir -p /tmp/debstall-session-sources
cp -a /etc/apt/sources.list.d/. /tmp/debstall-session-sources/
for ((job=1; job<=count; job++)); do
    mv "/tmp/session/$job" /tmp/debstall-input
    mapfile -t config < /tmp/debstall-input/job
    /bin/bash /tmp/debstall-input/run "${config[0]}" "${config[1]}" "${config[2]}" build "${config[3]}"
    mv /tmp/debstall-output "/tmp/session-output/$job"
    rm -rf /tmp/debstall-input /tmp/debstall-runtime /tmp/debstall-base-sources /tmp/makedebpkg
    rm -f /etc/apt/sources.list.d/debstall-build-backports.list
done
