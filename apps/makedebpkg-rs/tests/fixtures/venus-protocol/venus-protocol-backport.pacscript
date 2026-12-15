# shellcheck shell=bash

pkgname="venus-protocol-backport"
repology=("project: venus-protocol")
pkgver="1.1.3"
pkgrel="1"
pkgdesc="Venus protocol headers for Mesa on Debian 13"
arch=("amd64" "i386")
compatible=("debian:trixie")

debian_source="venus-protocol_${pkgver}-${pkgrel}.dsc"
debian_source_patches=("trixie-version.patch")
