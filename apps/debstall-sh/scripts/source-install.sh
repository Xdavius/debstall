#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

function recipe_uses_clean_build() {
    [[ -r $1 && ${DEBSTALL_IN_CLEAN_BUILD:-} != 1 ]] || return 1
    ! grep -Eq "^[[:blank:]]*clean_build[[:blank:]]*=[[:blank:]]*(false|\"false\"|'false')[[:blank:]]*(#.*)?$" "$1"
}

function recipe_allows_multiarch() {
    [[ -r $1 ]] || return 1
    ! grep -Eq "^[[:blank:]]*multiarch=(false|\"false\"|'false')[[:blank:]]*(#.*)?$" "$1"
}

function recipe_uses_backports() {
    grep -Eq "^[[:blank:]]*debian_backports[[:blank:]]*=[[:blank:]]*(true|\"true\"|'true')[[:blank:]]*(#.*)?$" "$1"
}

function host_debian_codename() (
    source /etc/os-release || return 1
    [[ $ID == debian && ${VERSION_CODENAME:-} =~ ^[a-z][a-z0-9-]*$ ]] || return 1
    printf '%s\n' "$VERSION_CODENAME"
)

function host_has_backports() {
    local suites
    suites="$(apt-get indextargets --no-release-info --format '$(RELEASE)' 'Created-By: Packages')" || return 2
    grep -Fxq -- "$1" <<< "$suites"
}

function prepare_host_backports() {
    ((DEBSTALL_INSTALL)) && recipe_uses_backports "$1" || return 0
    local codename status=0 reply
    codename="$(host_debian_codename)" || {
        printf 'Debian backports require a Debian host with a release codename.\n' >&2
        return 1
    }
    host_backports_suite="$codename-backports"
    host_has_backports "$host_backports_suite" || status=$?
    case "$status" in
        0) ;;
        1)
            printf 'This recipe enables %s, which is not enabled on the host.\n' "$host_backports_suite" >&2
            if [[ ${DISABLE_PROMPTS:-no} == yes ]]; then
                printf 'Enable it first with: debstall-sh -I debian-backports-repo\n' >&2
                return 1
            fi
            printf 'Install debian-backports-repo to enable %s? [y/N] ' "$host_backports_suite" >&2
            read -r reply || return 1
            [[ $reply == [Yy] || $reply == [Yy][Ee][Ss] ]] || return 1
            debstall-sh -IP debian-backports-repo || return 1
            host_has_backports "$host_backports_suite" || {
                printf 'The repository did not enable %s.\n' "$host_backports_suite" >&2
                return 1
            }
            ;;
        *) return 1 ;;
    esac
    apt-get -o APT::Update::Error-Mode=any update || return 1
}

function install_source_packages() {
    local backports="$1"
    shift
    local -a options=()
    if ! apt-get -s "$@"; then
        [[ $backports ]] || return 1
        options=(-t "$backports")
        apt-get -s "${options[@]}" "$@" || return 1
    fi
    apt-get "${options[@]}" "$@"
}

function srcinfo_value() {
    local info="$1" package="$2" field="$3" arch="${4:-}"
    awk -v package="$package" -v field="$field" -v arch="$arch" '
        /^[[:space:]]*[a-z_0-9]+[[:space:]]*=/ {
            key = $0
            sub(/[[:space:]]*=.*/, "", key)
            sub(/^[[:space:]]+/, "", key)
            value = $0
            sub(/^[^=]*=[[:space:]]*/, "", value)
            if (key == "pkgname") {
                section = value
                next
            }
            if (key != field && (arch == "" || key != field "_" arch)) next
            if (section == "") global[++globals] = value
            else if (section == package) specific[++specifics] = value
        }
        END {
            if (specifics) for (i = 1; i <= specifics; i++) print specific[i]
            else for (i = 1; i <= globals; i++) print global[i]
        }
    ' "$info"
}

function prepare_host_recipe_dependencies() {
    local info="$1" base="$2" records="$3" requested="${4:-}" arch="$5"
    local dependency name binary package command current group tracked_id version
    local -a packages=() deps=()
    local -A seen=()
    mkdir -p -- "$records" || return 1
    if [[ $requested ]]; then
        packages=("$requested")
    else
        mapfile -t packages < <(awk '$1 == "pkgname" && $2 == "=" {print $3}' "$info")
    fi
    for package in "${packages[@]}"; do
        mapfile -t deps < <(srcinfo_value "$info" "$package" pacdeps "$arch")
        for dependency in "${deps[@]}"; do
            [[ $dependency =~ ^[a-z0-9][a-z0-9+.-]*(:[a-z0-9][a-z0-9+.-]*)?$ ]] || return 1
            name="${dependency##*:}"
            [[ $name != pkgbase ]] || name="${dependency%%:*}"
            [[ $name =~ ^[a-z0-9][a-z0-9+.-]*$ ]] || return 1
            [[ ! ${seen[$name]:-} ]] || continue
            seen["$name"]=1
            if [[ ${DEBSTALL_DEPENDENCY_CHAIN:-:}$base: == *:"$name":* || $dependency == "$base":* ]]; then
                printf 'Circular recipe dependency: %s\n' "$name" >&2
                return 1
            fi
            current="$(package_group_resolve "$name")" || return 1
            IFS=$'\t' read -r group tracked_id binary version <<< "$current"
            binary="${binary:-$name}"
            if [[ ! $binary =~ ^[a-z0-9][a-z0-9+.-]*(:[a-z0-9][a-z0-9-]*)?$ ]]; then return 1; fi
            if [[ $(dpkg-query -W -f='${db:Status-Status}' -- "$binary" 2>/dev/null) != installed ]]; then
                command=-I
                [[ ${DISABLE_PROMPTS:-no} != yes ]] || command+=P
                [[ ! ${NOCHECK:-} ]] || command+=Nc
                mkdir -p "$PACDIR" || return 1
                touch "${PACDIR}-pacdeps-$name" || return 1
                if ! DEBSTALL_DEPENDENCY_CHAIN="${DEBSTALL_DEPENDENCY_CHAIN:-:}$base:" \
                    debstall-sh "$command" "$dependency"; then
                    rm -f -- "${PACDIR}-pacdeps-$name"
                    return 1
                fi
                rm -f -- "${PACDIR}-pacdeps-$name"
                current="$(package_group_resolve "$name")" || return 1
                IFS=$'\t' read -r group tracked_id binary version <<< "$current"
                binary="${binary:-$name}"
            fi
            [[ $binary =~ ^[a-z0-9][a-z0-9+.-]*(:[a-z0-9][a-z0-9-]*)?$ ]] || return 1
            printf '_name="%s"\n_gives="%s"\n' "$name" "$binary" > "$records/$dependency" || return 1
        done
    done
}

function install_debian_source_recipe() (
    local recipe="$1" base="$2" repo="$3" output="$4" catalog="$3"
    local expected_package="${5:-}" expected_version="${6:-}" required_arches=",${7:-},"
    local builder work file arch artifact binary version installed preferences choice status manifest spec staged artifact_arch
    local host=false source_base='' recipe_info='' id cache_file deps masks host_backports_suite=''
    local -a build_flags=() transaction_flags=(--no-remove)
    local architecture_action="build"
    local DISABLE_PROMPTS="${DISABLE_PROMPTS:-no}"
    local -a architectures artifacts=() staged_artifacts=() confirmation=()
    local -A filenames=() versions=() targets=() record_ids=()
    recipe_uses_clean_build "$recipe" || host=true
    builder="${SUDO_USER:-${DEBSTALL_USER:-}}"
    if [[ -z $builder || $builder == root ]]; then
        printf '%s\n' 'Run debstall-sh as a regular user so the build can use a rootless chroot.' >&2
        return 1
    fi
    if ! $host && ((DEBSTALL_INSTALL)) && ! grep -Eq '^ID="?debian"?$' /etc/os-release; then
        printf '%s\n' 'Install clean-build recipes on a Debian host, or use -B to export their packages.' >&2
        return 1
    fi
    [[ $base =~ ^[a-z0-9][a-z0-9.+-]*$ ]] || return 1
    if ((DEBSTALL_INSTALL)) && declare -F getMasks_offending_pkg >/dev/null; then
        local masking_package=''
        masking_package="$(getMasks_offending_pkg "$base")" || masking_package=''
        if [[ $masking_package ]]; then
            fancy_message error $"The package %b is masking %b. By installing the masked package, you may cause damage to your operating system" "$masking_package" "$base"
            return 1
        fi
    fi
    work="$(mktemp -d /tmp/debstall-install.XXXXXXXX)" || return 1
    trap 'rm -rf -- "$work"' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    chmod 755 "$work" || return 1

    if [[ -n $repo ]]; then
        install -d "$work/recipe" || return 1
        cp -- "$recipe" "$work/recipe/$base.pacscript" || return 1
        repo="${repo%/}/packages/$base"
        source_base="$repo"
        if ! status="$(curl -sSL -w '%{http_code}' -o "$work/files" -- "$repo/.debstall-files")"; then
            [[ $repo == file://* && ! -e ${repo#file://}/.debstall-files ]] || return 1
            status=404
        fi
        case "$status" in
            200) ;;
            000) [[ $repo == file://* ]] || return 1 ;;
            404) : > "$work/files" ;; # Recipes without sidecar files need no manifest.
            *) printf 'Could not fetch recipe file list (HTTP %s): %s\n' "$status" "$repo/.debstall-files" >&2; return 1 ;;
        esac
        while IFS= read -r file || [[ -n $file ]]; do
            if [[ ! $file =~ ^([a-zA-Z0-9][a-zA-Z0-9.+~_-]*/)*[a-zA-Z0-9][a-zA-Z0-9.+~_-]*$ || $file == "$base.pacscript" ]]; then
                printf 'Invalid path in recipe file list: %s\n' "$file" >&2
                return 1
            fi
            mkdir -p -- "$(dirname -- "$work/recipe/$file")" || return 1
            curl -fsSL -o "$work/recipe/$file" -- "$repo/$file" || return 1
        done < "$work/files"
        recipe="$work/recipe/$base.pacscript"
    fi

    prepare_host_backports "$recipe" || return 1
    arch="$(dpkg --print-architecture)" || return 1
    architectures=("$arch")
    [[ ! $source_base ]] || build_flags+=(--source-base "$source_base")
    if $host; then
        build_flags+=(--host)
        recipe_info="$work/recipe.SRCINFO"
        [[ ! ${CHILD:-} ]] || build_flags+=(--package "$CHILD")
        if ((DEBSTALL_INSTALL)); then
            if ! NOSANDBOX="${NOSANDBOX:-}" makedebpkg --srcinfo "$recipe" > "$recipe_info"; then return 1; fi
            prepare_host_recipe_dependencies "$recipe_info" "$base" "$work/dependencies" "${CHILD:-}" "$arch" || return 1
            build_flags+=(--dependency-records "$work/dependencies")
        fi
        build_flags+=(--report "$recipe_info")
    fi
    # Exporting packages from a clean chroot does not require adding i386 to host APT.
    if ! $host && [[ $arch == amd64 && $required_arches == *,i386,* ]]; then
        architectures+=(i386)
    elif ! $host && [[ $DISABLE_PROMPTS != yes && $arch == amd64 && $required_arches == ,, ]] &&
        recipe_allows_multiarch "$recipe" &&
        { ((!DEBSTALL_INSTALL)) || dpkg --print-foreign-architectures | grep -Fxq i386; }; then
        # Reuse the optional-dependency menu, with selection files scoped to this build.
        local PACDIR="$work/selection" pkgbase="$base"
        local -a choices=()
        fancy_message info $"Optional architectures"
        if ((DEBSTALL_INSTALL)); then
            architecture_action="build and install"
        fi
        printf '\t\t[0] Select none\n\t\t[1] i386: %s 32-bit packages\n' "$architecture_action"
        select_options $"Select optional architectures to build" 1 architectures || return 1
        read -ra choices < "${PACDIR}-selectopts-architectures-${pkgbase}" || return 1
        for choice in "${choices[@]}"; do
            if [[ $choice == 1 ]]; then
                architectures+=(i386)
                break
            fi
        done
    fi
    local -a output_perms=(-m755)
    $host || output_perms+=(-o "$builder")
    install -d "${output_perms[@]}" "$work/tmp" || return 1
    for arch in "${architectures[@]}"; do
        install -d "${output_perms[@]}" "$work/tmp/$arch" || return 1
        manifest="$work/artifacts-$arch"
        if $host; then
            DEBSTALL_BUILD_ONLY="$((!DEBSTALL_INSTALL))" NOCHECK="${NOCHECK:-}" \
                KEEP="${KEEP:-}" NOSANDBOX="${NOSANDBOX:-}" \
                makedebpkg "${build_flags[@]}" --print0 --arch "$arch" \
                --output "$work/tmp/$arch" "$recipe" > "$manifest" || return 1
        else
            runuser -u "$builder" -- makedebpkg "${build_flags[@]}" --print0 --arch "$arch" \
                --output "$work/tmp/$arch" "$recipe" > "$manifest" || return 1
        fi
        [[ -s $manifest ]] || return 1
        while IFS= read -r -d '' artifact; do
            file="${artifact##*/}"
            if [[ $artifact != "$work/tmp/$arch/$file" || ! $file =~ ^[a-zA-Z0-9._+~:-]+\.deb$ ||
                ! -f $artifact || -L $artifact ]]; then
                printf 'Invalid artifact reported by makedebpkg: %s\n' "$artifact" >&2
                return 1
            fi
            if [[ ! ${filenames[$file]:-} ]]; then
                filenames["$file"]=1
                artifacts+=("$artifact")
            fi
        done < "$manifest"
        [[ ! $artifact ]] || return 1
    done
    ((${#artifacts[@]})) || return 1

    install -d -m755 "$work/staged" || return 1
    for artifact in "${artifacts[@]}"; do
        staged="$work/staged/${artifact##*/}"
        runuser -u "$builder" -- cat -- "$artifact" > "$staged" || return 1
        chmod 644 "$staged" || return 1
        staged_artifacts+=("$staged")
        binary="$(dpkg-deb -f "$staged" Package)" || return 1
        version="$(dpkg-deb -f "$staged" Version)" || return 1
        artifact_arch="$(dpkg-deb -f "$staged" Architecture)" || return 1
        [[ $binary =~ ^[a-z0-9][a-z0-9+.-]*$ && $version =~ ^[0-9][a-zA-Z0-9:.+~_-]*$ &&
            $artifact_arch =~ ^[a-z0-9][a-z0-9-]*$ &&
            ( $artifact_arch == all || $artifact == "$work/tmp/$artifact_arch/"* ) ]] || return 1
        if [[ ${versions[$binary]:-$version} != "$version" ]]; then
            printf 'Different versions of %s were built for co-installed architectures.\n' "$binary" >&2
            return 1
        fi
        versions["$binary"]="$version"
        id="$binary"
        if $host; then
            id="${artifact##*/}"
            id="${id%%_*}"
            if ! grep -Fxq "pkgname = $id" "$recipe_info"; then id="${CHILD:-$base}"; fi
            [[ $id =~ ^[a-z0-9][a-z0-9+.-]*$ ]] || return 1
        fi
        record_ids["$binary"]="$id"
        spec="$binary"
        [[ $artifact_arch == all ]] || spec+=":$artifact_arch"
        targets["$spec"]="$version"
    done
    if [[ $expected_package && ${versions[$expected_package]:-} != "$expected_version" ]]; then
        printf 'The build did not produce %s at the planned version %s.\n' "$expected_package" "$expected_version" >&2
        return 1
    fi
    if ((DEBSTALL_INSTALL)) && [[ $base == *-repo && ${versions[$base]:-} && ${#staged_artifacts[@]} == 1 ]]; then
        source "$SCRIPTDIR/scripts/package-groups.sh" || return 1
        source "$SCRIPTDIR/scripts/apt-repo.sh" || return 1
        source "$SCRIPTDIR/scripts/repo-versions.sh" || return 1
        local selection_mode=select
        if [[ $expected_package ]]; then selection_mode=preserve; fi
        apt_repo_apply "$base" "$work/apt" "${staged_artifacts[0]}" "$catalog" "$selection_mode"
        return $?
    fi
    local package_kind=isolated
    if $host; then package_kind=host; fi
    if [[ $base == *-repo ]]; then package_kind=repository; fi
    for staged in "${staged_artifacts[@]}"; do
        binary="$(dpkg-deb -f "$staged" Package)" || return 1
        id="${record_ids[$binary]}"
        deps='' masks=''
        if $host; then
            deps="$(srcinfo_value "$recipe_info" "$id" pacdeps | paste -sd ' ')" || return 1
            masks="$(srcinfo_value "$recipe_info" "$id" mask | paste -sd ' ')" || return 1
        fi
        makedebpkg --annotate "$staged" "$base" "$id" "$catalog" "$package_kind" '' "$deps" "$masks" || return 1
    done
    if ((!DEBSTALL_INSTALL)); then
        for artifact in "${staged_artifacts[@]}"; do
            [[ ! -e $output/${artifact##*/} && ! -L $output/${artifact##*/} ]] || {
                printf 'Output already exists: %s\n' "$output/${artifact##*/}" >&2
                return 1
            }
        done
        runuser -u "$builder" -- cp -- "${staged_artifacts[@]}" "$output/" || return 1
        return 0
    fi

    [[ ${DISABLE_PROMPTS:-no} != yes ]] || confirmation=(-y)
    if $host; then
        # APT validates declared Conflicts and Replaces on the host path.
        transaction_flags=()
        confirmation+=(--allow-downgrades)
    fi
    install_source_packages "$host_backports_suite" "${confirmation[@]}" "${transaction_flags[@]}" \
        --reinstall install "${staged_artifacts[@]}" || return 1
    for spec in "${!targets[@]}"; do
        installed="$(dpkg-query -W -f='${db:Status-Status}\t${Version}\n' -- "$spec")" || return 1
        if ! grep -Fxq $'installed\t'"${targets[$spec]}" <<< "$installed"; then
            printf 'Could not confirm installation of %s=%s\n' "$spec" "${targets[$spec]}" >&2
            return 1
        fi
    done
    for binary in "${!versions[@]}"; do
        version="${versions[$binary]}"
        id="${record_ids[$binary]}"
        if [[ -f $METADIR/$id ]] && grep -Eq '^_upgrade=(false|"false")$' "$METADIR/$id"; then
            apt-mark hold "$binary" || return 1
        fi
        if { [[ -n ${PACDIR:-} && -f $PACDIR-pacdeps-$id ]] ||
            grep -qs '^_pacstall_depends="true"$' "$METADIR/$id"; }; then
            apt-mark auto "$binary" || return 1
        fi
        rm -f -- "$METADIR/$id" || return 1
        if $host; then
            cache_file="/var/cache/debstall/$id/$version"
            install -Dm644 -- "$recipe" "$cache_file/$base.pacscript" || return 1
            install -Dm644 -- "$recipe_info" "$cache_file/.SRCINFO" || return 1
        fi
    done
)
