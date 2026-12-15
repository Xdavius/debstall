# shellcheck shell=bash

pkgname="wayland-protocols-backport"
repology=("project: wayland-protocols")
pkgver="1.50"
pkgrel="1"
pkgdesc="Wayland protocol definitions for building Mesa on Debian 13"
arch=("all")
compatible=("debian:trixie")
multiarch=false

debian_source="wayland-protocols_${pkgver}-${pkgrel}.dsc"
debian_backports=true
debian_source_patches=("trixie-version.patch")
