#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail
scripts=${BASH_SOURCE[0]%/*}
source "$scripts/candidates.sh"
fail() { printf 'debstall-sh: %s\n' "$*" >&2; exit 2; }
confirm() {
    local reply
    [[ $yes != true ]] || return 0
    printf '%s [y/N] ' "$1"
    read -r reply || return 1
    [[ $reply == [Yy] || $reply == [Yy][Ee][Ss] ]]
}
query_mode=false search_only=false yes=false dry_run=false selection='' selection_set=false
catalog_list=/usr/share/debstall/repo/debstallrepo
queries=()
while (($#)); do
    case $1 in
        --query) query_mode=true; shift ;;
        --search) search_only=true; shift ;;
        --yes|-P|--disable-prompts) yes=true; shift ;;
        --dry-run) dry_run=true; shift ;;
        --select|--catalog-list)
            (($# >= 2)) || fail "Missing value for $1"
            if [[ $1 == --select ]]; then selection=$2; selection_set=true; else catalog_list=$2; fi
            shift 2
            ;;
        --) shift; queries+=("$@"); break ;;
        -*) fail "Unknown search option: $1" ;;
        *) queries+=("$1"); shift ;;
    esac
done
((${#queries[@]})) || fail 'Specify a package or search term'
work=$(mktemp -d /tmp/debstall-transaction.XXXXXXXX)
trap 'rm -rf -- "$work"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
native=$(dpkg --print-architecture)
failed=0
if $query_mode; then queries=("${queries[*]}"); fi
for ((query_number=0; query_number<${#queries[@]}; query_number++)); do
    directory="$work/query-$query_number"
    mkdir "$directory"
    if [[ ${queries[query_number]} == *.debscript && -f ${queries[query_number]} ]]; then
        local_path=$(realpath -- "${queries[query_number]}")
        makedebpkg --validate "$local_path"
        (
            reader=/usr/share/makedebpkg/lib/debscript.sh
            [[ -r $reader ]] || reader="$scripts/../../makedebpkg/lib/debscript.sh"
            debscript_pkgnames=() debscript_arch=()
            debscript_pkgbase='' debscript_source='' debscript_from='' debscript_target='' debian_backports=false
            # shellcheck source=/dev/null
            source "$reader"
            read_debscript "$local_path"
            outputs=$(IFS=';'; printf '%s' "${debscript_pkgnames[*]}")
            [[ $outputs ]] || outputs=$debscript_pkgbase
            arches=$(IFS=,; printf '%s' "${debscript_arch[*]}")
            printf '%s|recipe|%s|%s|%s|%s|||%s|true|%s|%s\n' \
                "$debscript_pkgbase" "$debscript_source" "$debscript_from" "$debscript_target" "$arches" \
                "${local_path##*/}" "$debian_backports" "$outputs"
        ) > "$directory/index-1"
        printf 'file://%s\n' "${local_path%/*}" > "$directory/catalog-1"
        printf '%s\n' "$local_path" > "$directory/local-1"
        candidate_recipes '' "file://${local_path%/*}" "$directory/index-1" "$directory/results"
    else
        candidate_discover "${queries[query_number]}" "$catalog_list" "$directory" || failed=1
    fi
done
cat "$work"/query-*/results | LC_ALL=C sort -u | LC_ALL=C sort -t'|' -k1,1 -k7,7 -k8,8 -k3,3 -k4,4 -k9,9 -k13,13 -k2,2 -k6,6 -k5,5 > "$work/results"
mapfile -t rows < "$work/results"
((${#rows[@]})) || exit "$((failed ? 2 : 1))"
print_rows() {
    local number=0 row kind package source base version arch origin suite source_version priority installed default uri _sha _enabled reason component from group='' current repository
    for row; do
        number=$((number+1))
        IFS='|' read -r kind package source base version arch origin suite source_version priority installed default uri _sha _enabled reason component from <<< "$row"
        repository=''
        if [[ $kind == apt ]]; then
            if [[ $uri == */pool/* ]]; then repository=${uri%%/pool/*}; else repository=${uri%/*}; fi
        fi
        current="$kind|$origin|$suite|$source|$base|$source_version|$repository"
        if [[ $current != "$group" ]]; then
            printf '\n%s  %s  %s  %s %s\n' "$kind" "$origin" "${suite}${component:+/$component}" "${base:-$source}" "$source_version"
            [[ ! $repository ]] || printf '  repository: %s\n' "$repository"
            [[ ! $from ]] || printf '  sources: %s -> target: %s\n' "$from" "$suite"
            group=$current
        fi
        printf '  %3d  %s:%s  %s' "$number" "$package" "${arch:-native}" "${version:-resolved during preparation}"
        [[ $kind != apt ]] || printf '  [priority %s]' "$priority"
        [[ $default != yes ]] || printf '  [APT default]'
        [[ ! $installed ]] || printf '  [installed %s]' "$installed"
        [[ ! $reason ]] || printf '  [%s]' "$reason"
        printf '\n'
    done
}
print_rows "${rows[@]}"
if $search_only; then exit "$((failed ? 2 : 0))"; fi
if ! $selection_set; then
    ! $yes || fail 'Use --select to choose packages/providers explicitly with --yes'
    printf '\nSelect packages (numbers or ranges, empty to cancel): '
    read -r selection || exit 0
fi
selected=()
declare -A chosen=() identities=()
read -ra selection_tokens <<< "${selection//,/ }"
for token in "${selection_tokens[@]}"; do
    [[ $token =~ ^([1-9][0-9]*)(-([1-9][0-9]*))?$ ]] || fail "Invalid selection: $token"
    start=${BASH_REMATCH[1]} end=${BASH_REMATCH[3]:-${BASH_REMATCH[1]}}
    row_count=${#rows[@]}
    [[ ${#start} -le ${#row_count} && ${#end} -le ${#row_count} ]] || fail 'Selection outside the displayed results'
    ((start <= end && end <= ${#rows[@]})) || fail 'Selection outside the displayed results'
    for ((number=start;number<=end;number++)); do
        [[ ! ${chosen[$number]:-} ]] || continue
        row=${rows[number-1]}
        IFS='|' read -ra fields <<< "$row"
        [[ ${fields[14]} == yes ]] || fail "${fields[1]}: ${fields[15]}"
        arch=${fields[5]}
        [[ $arch && $arch != all && $arch != any ]] || arch=$native
        key="${fields[1]}:$arch"
        [[ ! ${identities[$key]:-} ]] || fail "Choose one provider/version for $key"
        identities[$key]=$row
        chosen[$number]=1
        selected+=("$row")
    done
done
((${#selected[@]})) || exit 0
printf '\nSelected packages\n'
print_rows "${selected[@]}"
$dry_run && exit 0
confirm 'Prepare the selected downloads and builds?' || exit 0
for row in "${selected[@]}"; do
    IFS='|' read -ra fields <<< "$row"
    if [[ ${fields[0]} != apt && ${fields[5]} && ${fields[5]} != all && ${fields[5]} != any &&
          ${fields[5]} != amd64 && ${fields[5]} != i386 ]]; then
        fail "Unsupported build architecture: ${fields[5]}"
    fi
    if [[ ${fields[5]} == i386 && $native != i386 ]] && ! dpkg --print-foreign-architectures | grep -Fxq i386; then
        confirm 'Enable the i386 architecture on this host and refresh APT indexes?' || exit 0
        sudo dpkg --add-architecture i386
        sudo apt-get -o APT::Update::Error-Mode=any update
        break
    fi
done

# Build and acquisition stay unprivileged. APT receives privileges for its transaction.
mkdir "$work/archives" "$work/recipes" "$work/sessions"
chmod 755 "$work" "$work/archives"
selected_archives=()
declare -A expected=() group_ids=() recipe_paths=() recipe_rows=() recipe_origins=() session_ids=() jobs=()
group_count=0 session_count=0 backports_suite=''
for row in "${selected[@]}"; do
    IFS='|' read -ra fields <<< "$row"
    kind=${fields[0]} package=${fields[1]} base=${fields[3]} version=${fields[4]} arch=${fields[5]} catalog=${fields[6]}
    if [[ $kind == apt ]]; then
        [[ ${fields[7]} != *-backports ]] || backports_suite=${fields[7]}
        uri=${fields[12]} sha=${fields[13]}
        [[ $sha =~ ^[a-f0-9]{64}$ ]] || fail "Missing SHA256 for $package"
        archive="$work/archives/$sha.deb"
        curl -fL --retry 2 -o "$archive" -- "$uri"
        printf '%s  %s\n' "$sha" "$archive" | sha256sum --check || fail "SHA256 mismatch for $package"
        [[ $(dpkg-deb -f "$archive" Package) == "$package" && $(dpkg-deb -f "$archive" Version) == "$version" &&
            $(dpkg-deb -f "$archive" Architecture) == "$arch" ]] || fail 'Downloaded package identity differs from selection'
        selected_archives+=("$archive")
        expected["$package:$arch"]=$version
        continue
    fi
    key="$catalog|$base"
    if [[ ! ${group_ids[$key]:-} ]]; then
        [[ $base =~ ^[a-z0-9][a-z0-9+.-]*$ ]] || fail 'Invalid catalog recipe name'
        group_count=$((group_count+1))
        group_ids[$key]=$group_count
        metadata=''
        local_path=''
        for file in "$work"/query-*/catalog-*; do
            [[ $(< "$file") == "$catalog" ]] || continue
            index=${file/catalog-/index-}
            metadata=$(awk -F'|' -v base="$base" '$1==base {print; exit}' "$index")
            if [[ $metadata ]]; then
                local_file=${file/catalog-/local-}
                [[ ! -f $local_file ]] || local_path=$(< "$local_file")
                break
            fi
        done
        [[ $metadata ]] || fail "Missing metadata for $base"
        IFS='|' read -ra recipe <<< "$metadata"
        path=${recipe[8]}
        directory="$work/recipes/$group_count"
        mkdir "$directory"
        if [[ $local_path ]]; then
            exclusions=(--exclude=.git --exclude='*.deb' --exclude=__pycache__)
            if [[ $work == "${local_path%/*}/"* ]]; then
                exclusions+=("--exclude=${work#"${local_path%/*}/"}")
            fi
            tar -C "${local_path%/*}" "${exclusions[@]}" -cf - . | tar -C "$directory" -xf -
        else
            [[ $path == "$base.pacscript" || $path == "$base.debscript" ]] || fail 'Invalid recipe entry path'
            candidate_fetch "$catalog" recipe-files.index > "$work/files-$group_count" 2>/dev/null || :
            {
                printf '%s\n' "$path"
                awk -F'|' -v base="$base" '$1==base {print $2}' "$work/files-$group_count"
                candidate_fetch "$catalog" "packages/$base/.debstall-files" 2>/dev/null || :
            } | sort -u > "$work/manifest-$group_count"
            while IFS= read -r file; do
                [[ $file && $file != /* && /$file/ != */../* && $file =~ ^[a-zA-Z0-9._+/-]+$ ]] || fail "Invalid recipe file: $file"
                mkdir -p -- "$directory/$(dirname -- "$file")"
                candidate_fetch "$catalog" "packages/$base/$file" > "$directory/$file" || fail "Cannot fetch $base/$file"
            done < "$work/manifest-$group_count"
        fi
        if [[ $path == *.debscript ]]; then makedebpkg --validate "$directory/$path"; fi
        recipe_paths[$group_count]="$directory/$path"
        recipe_rows[$group_count]=$metadata
        recipe_origins[$group_count]=$catalog
        if [[ ${recipe[10]} == true ]]; then
            backports_suite=$(. /etc/os-release; printf '%s-backports' "$VERSION_CODENAME")
            # Reuse the existing consent, activation and verification of host Backports.
            sudo bash -c 'source "$1"; DEBSTALL_INSTALL=1; DISABLE_PROMPTS=no; prepare_host_backports "$2"' \
                debstall-sh "$scripts/source-install.sh" "$directory/$path"
        fi
    fi
    group=${group_ids[$key]}
    printf '%s\n' "$row" >> "$work/choices-$group"
done
for ((group=1;group<=group_count;group++)); do
    IFS='|' read -ra recipe <<< "${recipe_rows[$group]}"
    base=${recipe[0]} catalog=${recipe_origins[$group]}
    if [[ ${recipe[1]} == repository ]]; then
        debstall-sh -IP "$base@$catalog"
        continue
    fi
    if [[ ${recipe[9]} == false ]]; then
        mkdir "$work/host-$group"
        (cd "$work/host-$group" && debstall-sh -IBP "$base@$catalog")
        printf '%s\n' "$work/host-$group" > "$work/outputs-$group"
        continue
    fi
    mapfile -t architectures < <(awk -F'|' -v native="$native" '{arch=$6; if(arch=="" || arch=="all" || arch=="any") arch=native; print arch}' "$work/choices-$group" | sort -u)
    for arch in "${architectures[@]}"; do
        [[ $arch == amd64 || $arch == i386 ]] || fail "Unsupported build architecture: $arch"
        suite=${recipe[4]}
        if [[ ! $suite || $suite == all || $suite == *:* ]]; then suite=$(. /etc/os-release; printf '%s' "$VERSION_CODENAME"); fi
        key="$suite|$arch|${recipe[10]}"
        if [[ ! ${session_ids[$key]:-} ]]; then
            session_count=$((session_count+1)); session_ids[$key]=$session_count
            mkdir "$work/sessions/$session_count"
            printf '%s\n%s\n' "$suite" "$arch" > "$work/sessions/$session_count/target"
            jobs[$session_count]=0
        fi
        session=${session_ids[$key]}
        job=$((${jobs[$session]}+1)); jobs[$session]=$job
        printf '%s\n' "${recipe_paths[$group]}" >> "$work/sessions/$session/manifest"
        printf '%s\n' "$work/sessions/$session/output/$job" >> "$work/outputs-$group"
    done
done
for ((session=1;session<=session_count;session++)); do
    mapfile -t target < "$work/sessions/$session/target"
    makedebpkg --batch "$work/sessions/$session/manifest" --suite "${target[0]}" --arch "${target[1]}" \
        --output "$work/sessions/$session/output" --print0 > "$work/sessions/$session/artifacts"
done
# All produced binaries enter the temporary APT index. Only the chosen binaries
# are explicit install requests. APT can pull other outputs as dependencies.
for ((group=1;group<=group_count;group++)); do
    [[ -f $work/outputs-$group ]] || continue
    IFS='|' read -ra recipe <<< "${recipe_rows[$group]}"
    base=${recipe[0]} catalog=${recipe_origins[$group]} kind=isolated
    [[ ${recipe[9]} != false ]] || kind=host
    while IFS= read -r directory; do
        for archive in "$directory/"*.deb; do
            [[ -f $archive && ! -L $archive ]] || fail "Invalid output for $base"
            package=$(dpkg-deb -f "$archive" Package)
            version=$(dpkg-deb -f "$archive" Version)
            arch=$(dpkg-deb -f "$archive" Architecture)
            filename="${archive##*/}"
            [[ $filename =~ ^[a-zA-Z0-9._+~:-]+\.deb$ ]] || fail 'Invalid artifact filename'
            destination="$work/archives/$filename"
            if [[ ! -f $destination ]]; then
                makedebpkg --annotate "$archive" "$base" "$package" "$catalog" "$kind"
                cp -- "$archive" "$destination"
            elif [[ $arch != all ]] && ! cmp -s "$archive" "$destination"; then
                fail "Conflicting outputs for $package:$arch"
            fi
            if awk -F'|' -v package="$package" -v arch="$arch" -v native="$native" '
                $2==package && ($6==arch || ($6=="any" && arch==native) || $6=="" || arch=="all") {found=1}
                END {exit !found}' "$work/choices-$group"; then
                planned=$(awk -F'|' -v package="$package" '$2==package {print $5; exit}' "$work/choices-$group")
                [[ ! $planned || $planned == "$version" ]] || fail "Unexpected build version for $package"
                expected["$package:$arch"]=$version
                selected_archives+=("$destination")
            fi
        done
    done < "$work/outputs-$group"
    while IFS='|' read -r _ package _ _ _ arch _; do
        [[ $arch && $arch != any ]] || arch=$native
        [[ ${expected[$package:$arch]:-} || ${expected[$package:all]:-} ]] || fail "Missing build output: $package:$arch"
    done < "$work/choices-$group"
done
((${#selected_archives[@]})) || exit 0
declare -A multiarch_versions=()
for archive in "$work/archives/"*.deb; do
    chmod 644 "$archive"
    [[ $(dpkg-deb -f "$archive" Multi-Arch) == same ]] || continue
    package=$(dpkg-deb -f "$archive" Package); version=$(dpkg-deb -f "$archive" Version)
    [[ ! ${multiarch_versions[$package]:-} || ${multiarch_versions[$package]} == "$version" ]] || fail "Inconsistent multiarch versions for $package"
    multiarch_versions[$package]=$version
done
(cd "$work/archives" && dpkg-scanpackages --multiversion . > Packages)
chmod 644 "$work/archives/Packages"
common=(--with-source "$work/archives/Packages" --no-remove install "${selected_archives[@]}")
apt_options=()
if ! sudo apt-get --simulate "${common[@]}"; then
    [[ $backports_suite ]] || fail 'APT could not resolve the selected packages'
    apt_options=(-t "$backports_suite")
    sudo apt-get --simulate "${apt_options[@]}" "${common[@]}"
fi
confirm 'Apply this APT transaction?' || exit 0
confirmation=()
$yes && confirmation=(-y)
sudo apt-get "${confirmation[@]}" "${apt_options[@]}" "${common[@]}"
for spec in "${!expected[@]}"; do
    query_spec=$spec
    [[ $query_spec != *:all ]] || query_spec=${query_spec%:all}
    actual=$(dpkg-query -W -f='${db:Status-Status}\t${Version}' "$query_spec")
    [[ $actual == $'installed\t'"${expected[$spec]}" ]] || fail "Cannot confirm installation of $spec"
done
