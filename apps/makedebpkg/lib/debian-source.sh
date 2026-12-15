#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later

resolve_debian_source() {
    source_dir="$recipe_dir"
    source_url=''
    if [[ ! ${debscript_source:-} ]]; then return; fi
    case "$debscript_source" in
        http://*|https://*)
            debian_source="${debscript_source##*/}"
            source_url="${debscript_source%/*}"
            curl -fsSL --retry 2 -o "$debian_source" "$debscript_source"
            source_dir="$PWD"
            ;;
        *.dsc)
            source_dir="$(dirname -- "$recipe_dir/$debscript_source")"
            debian_source="${debscript_source##*/}"
            ;;
        *)
            local source_list="$PWD/apt-source.list"
            printf 'deb-src https://deb.debian.org/debian %s main contrib non-free non-free-firmware\n' \
                "$debscript_from" > "$source_list"
            local -a source_options=(-o "Dir::Etc::sourcelist=$source_list" -o Dir::Etc::sourceparts=-)
            apt-get "${source_options[@]}" -o APT::Update::Error-Mode=any update
            apt-get "${source_options[@]}" --download-only --only-source source "$debscript_source/$debscript_from"
            local -a descriptors=(./*.dsc)
            [[ ${#descriptors[@]} == 1 && -f ${descriptors[0]} ]] || {
                printf 'Expected one source descriptor for %s\n' "$debscript_source" >&2
                return 1
            }
            debian_source="${descriptors[0]#./}"
            source_dir="$PWD"
            ;;
    esac
}

format_debscript_relations() (
    local directory="${BASH_SOURCE[0]%/*}" relation formatted
    local -n input="$1"
    local -a compact_relations=() native_relations=()
    for relation in "${input[@]}"; do
        compact_relations+=("$(printf '%s\n' "$relation" | sed -E 's/([[:alnum:].+:-]+)[[:blank:]]+\((<<|<=|=|>=|>>)[[:blank:]]+([^()[:space:]]+)\)/\1\2\3/g; s/<</</g; s/>>/>/g')")
    done
    ((${#compact_relations[@]})) || exit 0
    if [[ -d $directory/scripts ]]; then directory="$directory/scripts"; else directory="$directory/../scripts"; fi
    stacktrace() { :; }
    source "$directory/version-constraints.sh"
    dep_const.format_control compact_relations native_relations
    dep_const.comma_array native_relations formatted
    printf '%s' "$formatted"
)

append_debscript_dependencies() (
    local control=source/debian/control name field value
    local -a maintainers=("${maintainer[@]}")
    for name in makedepends depends provides conflicts breaks replaces recommends suggests enhances; do
        case "$name" in
            makedepends) field=Build-Depends ;;
            *) field="${name^}" ;;
        esac
        value="$(format_debscript_relations "$name")" || return 1
        export "DEBSTALL_FIELD_${field//-/_}=$value"
    done
    export DEBSTALL_MAINTAINER="${maintainers[0]:-}"
    export DEBSTALL_UPLOADERS="$(IFS=,; printf '%s' "${maintainers[*]:1}")"
    export DEBSTALL_HOMEPAGE="${url:-}" DEBSTALL_DESCRIPTION="${pkgdesc:-}"
    awk '
        BEGIN { RS=""; ORS="\n\n"; FS="\n" }
        function merge_relations(original, extra, parts, seen, count, i, relation, result) {
            count=split(original "," extra, parts, ",")
            result=""
            for (i=1; i<=count; i++) {
                relation=parts[i]
                gsub(/^[ \t]+|[ \t]+$/, "", relation)
                gsub(/[ \t]+/, " ", relation)
                if (relation == "" || seen[relation]++) continue
                if (result != "") result=result ", "
                result=result relation
            }
            return result
        }
        function update_field(record, field, extra, replace, lines, count, i, previous, collecting, output) {
            if (extra == "") return record
            count=split(record, lines, "\n")
            for (i=1; i<=count; i++) {
                if (lines[i] ~ "^" field ":") {
                    previous=lines[i]; sub("^" field ":[ \t]*", "", previous)
                    collecting=1; continue
                }
                if (collecting && lines[i] ~ /^[ \t]/) { previous=previous " " lines[i]; continue }
                collecting=0
                output=output lines[i] "\n"
            }
            if (!replace) extra=merge_relations(previous, extra)
            if (field == "Description") {
                count=split(extra, lines, "\n")
                extra=lines[1]
                for (i=2; i<=count; i++) extra=extra "\n " (lines[i] == "" ? "." : lines[i])
            }
            return output field ": " extra
        }
        {
            record=$0; source=0
            for (i=1; i<=NF; i++) if ($i ~ /^Source:/) source=1
            fields=(source ? "Build-Depends" : "Depends Provides Conflicts Breaks Replaces Recommends Suggests Enhances")
            count=split(fields, names, " ")
            for (f=1; f<=count; f++) {
                key=names[f]; gsub(/-/, "_", key)
                record=update_field(record, names[f], ENVIRON["DEBSTALL_FIELD_" key], 0)
            }
            if (source) {
                record=update_field(record, "Maintainer", ENVIRON["DEBSTALL_MAINTAINER"], 1)
                record=update_field(record, "Uploaders", ENVIRON["DEBSTALL_UPLOADERS"], 1)
                record=update_field(record, "Homepage", ENVIRON["DEBSTALL_HOMEPAGE"], 1)
            } else record=update_field(record, "Description", ENVIRON["DEBSTALL_DESCRIPTION"], 1)
            print record
        }
    ' "$control" > "$control.new"
    cat "$control.new" > "$control"
    rm "$control.new"
)

check_debian_runtime() {
    local base_plan
    local -a simulation=(--simulate -o Dir::State::status=/tmp/debstall-apt-status --no-remove install "$@")

    if base_plan="$(apt-get -o "Dir::Etc::sourceparts=$runtime_base_sources" "${simulation[@]}" 2>&1)"; then
        printf '%s\n' "$base_plan"
        return 0
    fi

    if [[ -s $backports_sources ]] && apt-get -t "$VERSION_CODENAME-backports" "${simulation[@]}"; then
        printf 'Warning: the runtime installation simulation for %s on Debian %s requires %s-backports.\n' \
            "$target_arch" "$VERSION_CODENAME" "$VERSION_CODENAME" >&2
        printf 'APT result without backports:\n%s\n' "$base_plan" >&2
        return 0
    fi

    printf 'APT result without backports:\n%s\n' "$base_plan" >&2
    return 1
}

write_debian_srcinfo() (
    set +u
    local changelog="$1" destination="$2" scripts="${BASH_SOURCE[0]%/*}/scripts"
    [[ -d $scripts ]] || scripts="${BASH_SOURCE[0]%/*}/../scripts"
    debian_source_package="$(dpkg-parsechangelog -l "$changelog" -S Source)" || exit 1
    debian_version="$(dpkg-parsechangelog -l "$changelog" -S Version)" || exit 1
    dpkg --validate-version "$debian_version" || exit 1
    source "$scripts/report.sh" || exit 1
    source "$scripts/runtime.sh" || exit 1
    def_colors
    decl_scriptvars
    source "$scripts/srcinfo.sh" || exit 1
    install -d "$destination"
    srcinfo.print_out > "$destination/.SRCINFO"
)

build_debian_recipe() (
    recipe_file=$1
    destination=$2
    build_action=$3
    shift 3
    for ancestor in "$@"; do
        if [[ $recipe_file == "$ancestor" ]]; then
            printf 'Circular build dependency: %s\n' "${recipe_file#/tmp/debstall-input/recipe/}" >&2
            exit 1
        fi
    done
    # Hash sibling files as well as the dependency recipe to invalidate patches.
    dependency_cache=''
    if [[ ${DEBSTALL_DEPENDENCY_CACHE:-} && $destination != /tmp/debstall-output && $build_action == build ]]; then
        dependency_key="$(cd "${recipe_file%/*}" && find . -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum)"
        dependency_key="${dependency_key%% *}"
        dependency_cache="$DEBSTALL_DEPENDENCY_CACHE/$target_arch-$target_suite-$dependency_key-${recipe_file##*/}-${runtime_output:+runtime}"
        if [[ -f $dependency_cache/complete ]]; then
            install -d "$destination"
            cp -- "$dependency_cache/build/"*.deb "$destination/"
            if [[ -n $runtime_output && -d $dependency_cache/runtime ]]; then
                install -d "$runtime_output"
                cp -- "$dependency_cache/runtime/"*.deb "$runtime_output/"
            fi
            printf 'Reusing prerequisite %s for %s\n' "${recipe_file##*/}" "$target_arch" >&2
            exit 0
        fi
    fi
    # This mode is explicit and reads only the trusted local recipe in the chroot.
    recipe_dir="${recipe_file%/*}"
    compatible=()
    debian_source_patches=()
    pacbuilddeps=()
    pacdeps=()
    debian_runtime=()
    apt_options=()
    makedepends=()
    depends=()
    pkgdesc='' url='' license=() maintainer=() repology=()
    provides=() conflicts=() breaks=() replaces=() recommends=() suggests=() enhances=()
    unset pkgbase pkgname debscript_names_explicit
    debscript_files=()
    debscript_local_files=()
    debscript_dkms_sources=()
    unset debscript_dkms_name debscript_dkms_config
    unset debian_source debian_backports debscript_source debscript_from debscript_branch debscript_tag debscript_buildsystem debscript_sourcedir debscript_type
    # shellcheck disable=SC1090
    source "$recipe_file"
    # shellcheck disable=SC1091
    source /etc/os-release
    if ((${#compatible[@]})); then
        compatible_release=false
        for release in "${compatible[@]}"; do
            case "$release" in
                "$ID:$target_suite"|"$ID:$VERSION_CODENAME"|"$ID:${VERSION_ID:-}"|"$ID:*"|"*:$VERSION_CODENAME"|"*:${VERSION_ID:-}")
                    compatible_release=true
                    break
                    ;;
            esac
        done
        if ! $compatible_release; then
            printf 'This recipe targets %s. The %s chroot is %s:%s.\n' "${compatible[*]}" "$target_suite" "$ID" "$VERSION_CODENAME" >&2
            exit 1
        fi
    fi

    if [[ $build_action != metadata && ${debian_backports:-false} == true ]]; then
        backports="$VERSION_CODENAME-backports"
        printf 'deb https://deb.debian.org/debian %s main\n' "$backports" \
            > "$backports_sources"
        apt-get -o APT::Update::Error-Mode=any update
        apt_options=(-t "$backports")
    fi

    build_dir="$(mktemp -d /tmp/debstall-source.XXXXXXXX)"
    chmod 755 "$build_dir"
    chown nobody "$build_dir"
    cd "$build_dir"
    if [[ ${debscript_from:-} == git ]]; then
        prepare_git_source
    else
        resolve_debian_source
        if [[ ! ${debian_source:-} =~ ^[a-zA-Z0-9][a-zA-Z0-9.+~_-]*\.dsc$ ||
              ! -f $source_dir/$debian_source ]]; then
            printf '%s\n' 'Set a readable .dsc source descriptor.' >&2
            exit 1
        fi
        if [[ $source_dir != "$PWD" ]]; then cp -- "$source_dir/$debian_source" .; fi
        package_name="$(awk '$1 == "Source:" {print $2; exit}' "$debian_source")"
        [[ $package_name =~ ^[a-z0-9][a-z0-9.+-]+$ ]] || { printf 'Invalid Source field in %s\n' "$debian_source" >&2; exit 1; }
        pool_prefix="${package_name:0:1}"
        if [[ $package_name == lib* ]]; then pool_prefix="${package_name:0:4}"; fi
        pool="https://deb.debian.org/debian/pool/main/$pool_prefix/$package_name"
        awk '/^Checksums-Sha256:/{checksums=1; next} /^[^ ]/{checksums=0} checksums && NF' "$debian_source" > checksums
        [[ -s checksums ]] || { printf 'Missing SHA256 checksums in %s\n' "$debian_source" >&2; exit 1; }
        while read -r sha256 size file; do
            if [[ ! $sha256 =~ ^[a-f0-9]{64}$ || ! $size =~ ^[0-9]+$ ||
                  ! $file =~ ^[a-zA-Z0-9][a-zA-Z0-9.+~_-]*$ || $file == "$debian_source" || $file == checksums ]]; then
                printf 'Invalid SHA256 entry in %s\n' "$debian_source" >&2
                exit 1
            fi
            if [[ -f $source_dir/$file ]]; then
                if [[ $source_dir != "$PWD" ]]; then cp -- "$source_dir/$file" "$file"; fi
            elif [[ $source_url ]]; then
                curl -fsSL --retry 2 -o "$file" "$source_url/$file"
            elif ! curl -fsSL --retry 2 -o "$file" "$pool/$file"; then
                sha1="$(awk -v file="$file" '/^Checksums-Sha1:/{checksums=1; next} /^[^ ]/{checksums=0} checksums && $3 == file {print $1; exit}' "$debian_source")"
                [[ $sha1 =~ ^[a-f0-9]{40}$ ]] || { printf 'No snapshot hash available for %s\n' "$file" >&2; exit 1; }
                curl -fsSL --retry 2 -o "$file" "https://snapshot.debian.org/file/$sha1"
            fi
            printf '%s  %s\n' "$sha256" "$file" | sha256sum --check
        done < checksums
        runuser -u nobody -- env HOME="$PWD" dpkg-source -x "$debian_source" source
    fi
    for patch_file in "${debian_source_patches[@]}"; do
        patch_path="$(realpath -e -- "$recipe_dir/$patch_file")"
        if [[ $patch_path != "$recipe_dir/"* || ! -f $patch_path ]]; then
            printf 'Patch must be a file inside the recipe directory: %s\n' "$patch_file" >&2
            exit 1
        fi
        runuser -u nobody -- patch --directory=source --strip=1 --batch --forward --fuzz=0 < "$patch_path"
    done
    if [[ ${debscript_type:-} == dkms ]]; then
        generate_dkms_source
    elif [[ ${debscript_from:-} == git && ${debscript_buildsystem:-} ]]; then
        generate_cargo_source
    fi
    if [[ ${debscript_names_explicit:-true} == false ]]; then
        mapfile -t pkgname < <(awk '$1 == "Package:" { print $2 }' source/debian/control)
    fi
    if [[ ${debscript_source:-} ]]; then append_debscript_dependencies; fi
    if [[ $build_action == metadata ]]; then
        write_debian_srcinfo source/debian/changelog "$destination"
        exit
    fi
    if [[ $destination == /tmp/debstall-output ]]; then
        if [[ -d /tmp/debstall-input/build-deps ]]; then
            apt-get "${apt_options[@]}" -y --no-install-recommends install /tmp/debstall-input/build-deps/*.deb
        fi
        # Runtime validation excludes dependencies installed only for the build.
        cp "${DEBSTALL_RUNTIME_STATUS:-/var/lib/dpkg/status}" /tmp/debstall-apt-status
    fi
    for kind in pacdeps pacbuilddeps; do
      declare -n dependencies="$kind"
      for dependency in "${dependencies[@]}"; do
        dependency_path="$(realpath -e -- "$recipe_dir/$dependency")" || {
            printf 'Build dependency recipe not found: %s\n' "$dependency" >&2
            exit 1
        }
        if [[ $dependency_path != /tmp/debstall-input/recipe/*.pacscript || ! -f $dependency_path ]]; then
            printf 'Build dependency must be a pacscript inside the local recipe tree: %s\n' "$dependency" >&2
            exit 1
        fi
        dependency_output="$(mktemp -d /tmp/debstall-builddep.XXXXXXXX)"
        chmod 755 "$dependency_output"
        printf 'Building %s prerequisite %s for %s\n' "$kind" "$dependency" "$target_arch"
        if [[ $kind == pacdeps ]]; then
            build_debian_recipe "$dependency_path" "$dependency_output" build "$@" "$recipe_file"
        else
            (runtime_output=''; build_debian_recipe "$dependency_path" "$dependency_output" build "$@" "$recipe_file")
        fi
        apt-get "${apt_options[@]}" -y --no-install-recommends install "$dependency_output/"*.deb
      done
      unset -n dependencies
    done
    printf 'Checking %s for %s in %s (%s)\n' "$debian_source" "$target_arch" "$target_suite" "$VERSION_CODENAME"
    apt-get "${apt_options[@]}" --simulate build-dep ./source
    if [[ $build_action == check ]]; then exit 0; fi

    apt-get "${apt_options[@]}" -y build-dep ./source
    build_environment=()
    if [[ ${debscript_buildsystem:-} == cargo ]]; then
        cargo_home=/tmp/debstall-cargo-cache
        install -d -o nobody "$cargo_home"
        runuser -u nobody -- env HOME="$build_dir" CARGO_HOME="$cargo_home" \
            cargo fetch --locked --manifest-path "source/$debscript_sourcedir/Cargo.toml"
        build_environment+=("CARGO_HOME=$cargo_home")
    fi
    (cd source && runuser -u nobody -- env HOME="$PWD" "${build_environment[@]}" dpkg-buildpackage -b -us -uc)
    get_binaries
    runtime_packages=()
    if [[ -n $runtime_output ]]; then
        if ((${#debian_runtime[@]})); then
            for binary in "${debian_runtime[@]}"; do
                matches=("$binary"_*.deb)
                if ((${#matches[@]} != 1)); then
                    printf 'Expected one binary package for %s from %s\n' "$binary" "$debian_source" >&2
                    exit 1
                fi
                runtime_packages+=("${matches[0]}")
            done
        else
            runtime_packages=("${packages[@]}")
        fi
    fi
    install -d "$destination"
    if [[ $destination == /tmp/debstall-output ]]; then
        runtime_dependencies=("$runtime_output/"*.deb)
        check_debian_runtime "${runtime_packages[@]/#/.\/}" "${runtime_dependencies[@]}"
        cp -- "${runtime_packages[@]}" "${runtime_dependencies[@]}" "$destination/"
    else
        if [[ -n $runtime_output ]]; then
            install -d "$runtime_output"
            cp -- "${runtime_packages[@]}" "$runtime_output/"
        fi
        if [[ $dependency_cache ]]; then
            install -d "$dependency_cache/build"
            cp -- "${packages[@]}" "$dependency_cache/build/"
            if ((${#runtime_packages[@]})); then
                install -d "$dependency_cache/runtime"
                cp -- "${runtime_packages[@]}" "$dependency_cache/runtime/"
            fi
            touch "$dependency_cache/complete"
        fi
        mv -- "${packages[@]}" "$destination/"
    fi
)
