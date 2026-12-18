#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Candidate records use | separators and contain data only.
function candidate_fetch() {
    local catalog=${1%/} relative=$2
    case $catalog in
        file://*) cat -- "${catalog#file://}/$relative" ;;
        /*|./*|../*) cat -- "$catalog/$relative" ;;
        *) curl -fsSL --max-time 30 -- "$catalog/$relative" ;;
    esac
}

function candidate_apt() {
    local query=$1 output=$2 directory=$3 filename origin suite component trusted uri
    local package source version architecture source_version priority installed default reason policy key line
    local missing=0
    local -A policies=()
    LC_ALL=C apt-get indextargets --format '$(FILENAME)|$(ORIGIN)|$(CODENAME)|$(COMPONENT)|$(ARCHITECTURE)|$(TRUSTED)|$(REPO_URI)' \
        'Created-By: Packages' > "$directory/targets" || return 1
    : > "$directory/apt-raw"
    while IFS='|' read -r filename origin suite component _arch trusted uri; do
        if [[ ! -r $filename ]]; then
            printf 'Missing APT index for %s: %s\n' "$suite" "$filename" >&2
            missing=1
            continue
        fi
        /usr/lib/apt/apt-helper cat-file "$filename" | awk -v query="$query" -v origin="$origin" \
            -v suite="$suite" -v component="$component" -v trusted="$trusted" -v uri="$uri" '
            BEGIN { RS=""; FS="\n"; query=tolower(query); count=split(query,words,/[[:space:]]+/) }
            {
                delete fields
                for(i=1;i<=NF;i++) {
                    separator=index($i,": ")
                    if(separator) fields[substr($i,1,separator-1)]=substr($i,separator+2)
                }
                source=fields["Source"]; split(source,parts," ")
                source=parts[1]; source_version=parts[2]; gsub(/[()]/,"",source_version)
                if(source=="") source=fields["Package"]
                if(source_version=="") source_version=fields["Version"]
                haystack=tolower(fields["Package"] " " source)
                for(i=1;i<=count;i++) if(index(haystack,words[i])==0) next
                print "apt|" fields["Package"] "|" source "||" fields["Version"] "|" fields["Architecture"] "|" origin "|" suite "|" source_version "|0|||" uri fields["Filename"] "|" fields["SHA256"] "|" (trusted=="yes" ? "yes" : "no") "||" component "|"
            }
        ' >> "$directory/apt-raw" || return 1
    done < "$directory/targets"
    while IFS= read -r line; do
        IFS='|' read -ra fields <<< "$line"
        package=${fields[1]} source=${fields[2]} version=${fields[4]} architecture=${fields[5]}
        origin=${fields[6]} suite=${fields[7]} source_version=${fields[8]} uri=${fields[12]} component=${fields[16]}
        key="$package:$architecture"
        if [[ ! ${policies[$key]+set} ]]; then
            policies[$key]=$(LC_ALL=C apt-cache policy "$key") || return 1
        fi
        policy=${policies[$key]}
        installed=$(awk '$1=="Installed:" && $2!="(none)" {print $2}' <<< "$policy")
        default=$(awk '$1=="Candidate:" {print $2}' <<< "$policy")
        priority=$(awk -v version="$version" '$1=="***" && $2==version {print $3; exit} $1==version {print $2; exit}' <<< "$policy")
        priority=${priority:-0}
        reason=''
        [[ $default != "$version" ]] || default=yes
        [[ $default == yes ]] || default=no
        trusted=${fields[14]}
        if [[ $trusted != yes || $priority -le 0 ]]; then trusted=no; reason='Untrusted repository or disabled APT priority'; fi
        printf 'apt|%s|%s||%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|\n' \
            "$package" "$source" "$version" "$architecture" "$origin" "$suite" "$source_version" \
            "$priority" "$installed" "$default" "$uri" "${fields[13]}" "$trusted" "$reason" "$component" >> "$output"
    done < "$directory/apt-raw"
    return "$missing"
}

function candidate_legacy_index() {
    awk '
        BEGIN { FS="[[:space:]]*=[[:space:]]*" }
        function emit_output() {
            if(name!="") outputs=outputs (outputs!="" ? ";" : "") (gives!="" ? gives : (global_gives!="" ? global_gives : name)) "~" output_arch
        }
        function emit() {
            if(base=="") return
            emit_output()
            if(native!="") version=native
            else if(version!="" && base !~ /-git$/) version=(epoch!="" ? epoch ":" : "") version "-" (repo ? "debstall" : "pacstall") (release!="" ? release : "1")
            else version=""
            print base "|" (repo ? "repository" : "recipe") "|" source "||" suite "|" arch "|" version "|" description "|" base ".pacscript|" (repo ? "false" : "true") "|false|" outputs
        }
        { key=$1; sub(/^[[:space:]]+/,"",key); value=substr($0,index($0,"=")+1); sub(/^[[:space:]]+/,"",value); gsub(/\|/,"/",value) }
        key=="pkgbase" {emit(); base=value; source=suite=arch=version=release=epoch=description=outputs=native=name=gives=global_gives=output_arch=""; repo=child=0; next}
        key=="pkgname" {emit_output(); name=value; gives=output_arch=""; child=1; next}
        key=="gives" {if(child) gives=value; else global_gives=value; next}
        key=="arch" && child {output_arch=output_arch (output_arch!="" ? "," : "") value; next}
        child {next}
        key=="pkgver" {version=value}
        key=="pkgrel" {release=value}
        key=="epoch" {epoch=value}
        key=="debian_version" {native=value}
        key=="debian_source_package" {source=value}
        key=="arch" {arch=arch (arch!="" ? "," : "") value}
        key=="compatible" {suite=suite (suite!="" ? "," : "") value}
        key=="pkgdesc" {description=value}
        key=="apt_repo_url" {repo=1}
        END {emit()}
    '
}

function candidate_recipes() {
    local query=$1 catalog=$2 index=$3 output=$4
    local distro codename
    distro=$(. /etc/os-release; printf '%s' "$ID")
    codename=$(. /etc/os-release; printf '%s' "${VERSION_CODENAME:-}")
    awk -F'|' -v query="$query" -v catalog="$catalog" -v distro="$distro" -v codename="$codename" '
        BEGIN { query=tolower(query); count=split(query,words,/[[:space:]]+/) }
        {
            base=$1; kind=$2; source=$3; from=$4; suite=$5; arch=$6; version=$7; description=$8
            compatible=(suite=="" || suite=="all" || suite==codename)
            n=split(suite,suites,",")
            for(i=1;i<=n;i++) if(suites[i]==distro ":" codename || suites[i]==distro ":*") compatible=1
            outputs=split($12,names,";")
            for(o=1;o<=outputs;o++) {
                split(names[o],parts,"~"); name=parts[1]; architectures=(parts[2]!="" ? parts[2] : arch)
                haystack=tolower(name " " base " " source " " description)
                matched=1
                for(i=1;i<=count;i++) if(index(haystack,words[i])==0) matched=0
                if(!matched) continue
                n=split(architectures,arches,","); if(n==0) {n=1; arches[1]=""}
                for(i=1;i<=n;i++) print kind "|" name "|" source "|" base "|" version "|" arches[i] "|" catalog "|" suite "||0|||" "|" "|" (compatible ? "yes" : "no") "|" (compatible ? "" : "Recipe targets another release") "||" from
            }
        }
    ' "$index" >> "$output"
}

function candidate_discover() {
    local query=$1 catalog_list=$2 directory=$3 catalog line number=0 failed=0
    : > "$directory/results"
    candidate_apt "$query" "$directory/results" "$directory" || { printf 'Cannot read local APT indexes.\n' >&2; failed=1; }
    if [[ -r $catalog_list ]]; then
        while IFS= read -r line || [[ $line ]]; do
            [[ $line && $line != \#* ]] || continue
            read -r catalog _ <<< "$line"
            number=$((number+1))
            printf '%s\n' "$catalog" > "$directory/catalog-$number"
            if ! candidate_fetch "$catalog" candidates.index > "$directory/index-$number" 2>/dev/null; then
                if ! candidate_fetch "$catalog" srclist | candidate_legacy_index > "$directory/index-$number"; then
                    printf 'Cannot read catalog %s\n' "$catalog" >&2; failed=1; continue
                fi
            fi
            candidate_recipes "$query" "$catalog" "$directory/index-$number" "$directory/results"
        done < "$catalog_list"
    fi
    LC_ALL=C sort -u "$directory/results" -o "$directory/results"
    return "$failed"
}
