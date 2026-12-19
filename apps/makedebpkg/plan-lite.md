# Plan de développement de makedebpkg

Ce plan concerne le moteur de construction Rust autonome. Le client Bash se nomme
`debstall-sh` et une future CLI Rust servant de wrapper sera développée séparément.

Voir le [plan détaillé](plan-backend.md), le [format Debscript](docs/DEBSCRIPT.md) et le
[modèle de recette](../../../recipes/sample.debscript).

## Principes fondamentaux

- **Rust et Debian natif.** Rust 2024, compatible 1.85 au minimum. Réutiliser APT,
  dpkg, debhelper, mmdebstrap et les outils natifs. Limiter les dépendances du
  moteur et des paquets. Le backend reste indépendant de Python.
- **Debscript en priorité.** Garder un modèle déclaratif commun. Le traducteur
  Pacscript cible Debian et reste une feature Cargo optionnelle `pacstall`.
  Lire les métadonnées statiquement, exécuter les phases uniquement dans le chroot.
- **Versions cohérentes.** Produire `VERSION-makedebpkgREVISION` ou
  `VERSION_DEBIAN+makedebpkgREVISION` pour une source Debian reconstruite.
  Respecter l’epoch et générer automatiquement la version des sources Git mobiles
  sans `pkgver`. Garder les architectures et la coinstallabilité explicites.
- **Sources vérifiées.** En Debscript, épingler les tags et releases fixes par
  SHA256. Autoriser les branches mobiles, HEAD et `latest` sans empreinte imposée.
  Le traducteur PAC accepte SHA256, SHA512 et `SKIP`. Vérifier toute empreinte
  déclarée et enregistrer le commit et les empreintes réelles.
- **Construction native et isolée.** Un chroot neuf par groupe compatible (suite,
  architecture, Backports et dépôts requis), partagé entre ses recettes ordonnées.
  APT résout les dépendances dans la cible. Chaque build est sans privilèges.
  Internet reste accessible pendant les acquisitions et les phases de build.
- **Sorties fiables.** Contrôler les `.deb`, publier l’appel entier atomiquement,
  conserver les résultats précédents en cas d’échec et libérer les ressources.
  Stdout contient les chemins absolus des paquets sélectionnés (`--print0` en NUL),
  stderr les diagnostics. La sélection conserve les dépendances construites.
- **Caches et maintenance.** Réutiliser les objets vérifiés, respecter le TTL des
  métadonnées et `--refresh`. Code et commentaires en anglais, messages traduits
  en anglais et français. Maintenir le sample, les tests et le plan à chaque évolution.

## Travaux restants

### Priorité 1 — Stabilisation

- [x] Simplifier les sorties Debscript : `pkgname` identifie la recette,
  `packages` sélectionne les binaires principaux et `package.optional` les
  binaires facultatifs. Sans `packages`, utiliser `pkgname` pour les recettes
  générées et toutes les sorties natives pour les sources Debian (`.dsc` ou APT).
  Conserver les dépendances nécessaires, la sélection `--package`, les
  surcharges par paquet et la traduction Pacscript. Migrer les recettes,
  les exemples, les index de découverte et la documentation. Garder la lecture
  des anciennes déclarations pendant la migration des catalogues.
- [x] Ajouter les groupes facultatifs personnalisés `package.optional.GROUPE`,
  sélectionnables via `--optional RECETTE:GROUPE` et les références locales
  `chemin.debscript:GROUPE` dans `extramakedepends` et `extradepends`.
  Installer les sorties principales et les groupes demandés dans le chroot,
  conserver les dépendances nécessaires, et distinguer les groupes de build
  des groupes publiés. Utiliser Mesa et libdrm comme cas de référence.
- [x] Permettre aussi la sélection d’un seul binaire dans une référence locale,
  `chemin.debscript:BINAIRE` ou `chemin.debscript:package=BINAIRE`, avec ses
  dépendances d’exécution construites.
- [x] Inclure automatiquement les binaires disponibles du groupe `dev` dans
  une référence `extramakedepends` sans suffixe. Les sélecteurs explicites
  gardent leur sélection exacte et les références `extradepends` sélectionnent
  les sorties principales par défaut.
- [ ] Rejouer la matrice complète avec Rust 1.85, avec et sans Pacstall.
- [ ] Vérifier la construction et l’installation autonomes de makedebpkg depuis
  sa branche Git, son Makefile et ses points d’entrée locaux.
- [ ] Rejouer les petits builds natifs sur Debian 13 après les changements de
  versions, de normalisation des architectures et d’empreintes PAC. Contrôler les
  archives, la coinstallation, les dépendances, les échecs et les interruptions.
- [ ] Valider la construction native des recettes de référence encore à vérifier,
  dont MangoHud en Debscript amd64/i386, selon les besoins de validation.
- [ ] Auditer les métadonnées de licence des autres familles de paquets.
- [ ] Détecter les dépendances de build masquées par le chroot partagé, en
  conservant le partage de la session.

### Priorité 2 — Étendre les sources et les types de paquets

Les types existants sont `dkms` et `repository`. Une recette sans `type` utilise
le parcours standard.

- [ ] Accepter les archives sources et binaires HTTPS (TAR, ZIP, etc.) ainsi que
  les fichiers locaux. Réutiliser l’acquisition et l’extraction vérifiées du
  moteur commun. Prévoir les URL et empreintes adaptées à chaque architecture.
- [ ] Permettre de compiler une archive source avec les systèmes de construction
  existants (Makefile, CMake, Meson, Autoconf, Cargo).
- [ ] Étendre `type` aux modes d’empaquetage suivants.
  - `binary` — distribuer un binaire ou une archive précompilée, comme Ventoy.
  - `appimage` — extraire une AppImage et installer l’application, son lanceur,
    ses icônes et ses fichiers desktop/AppStream, comme GOverlay.
  - `deb` — reconditionner un `.deb` amont en conservant les métadonnées et
    scripts de maintenance nécessaires, avec version et architecture vérifiées
    (RustDesk, par exemple).
  - `meta` — empaqueter un ensemble de dépendances, selon les besoins réels.
- [ ] Ajouter `buildsystem = "none"` pour installer directement les fichiers
  déclarés (scripts, polices, thèmes, firmwares). Utiliser `files` et `local_files`
  et les étendre aux sources acquises par archive si nécessaire.

### Priorité 3 — Détection automatique

- [ ] Ajouter `type = "auto"` et définir les règles de détection des modes
  particuliers, notamment DKMS via `dkms.conf`. Un type explicite est prioritaire.
  Préciser le comportement si la détection est ambiguë et si `type` est absent.
- [ ] Garder `buildsystem = "auto"` comme défaut lorsque le champ est absent.
  Étendre la détection existante aux sources extraites, avec un choix explicite
  en cas d’ambiguïté. Réserver `none` à l’empaquetage direct de fichiers.

### Priorité 4 — Systemd et Debhelper

- [ ] Étendre `[systemd]` aux sources Debian reconstruites. Appliquer les options
  `enable` et `start` de `dh_installsystemd` en préservant les règles et scripts
  de maintenance amont. Définir la conduite à tenir en cas d’override existant.
- [ ] Ajouter la politique d’activation des unités utilisateur avec
  `dh_installsystemduser` et `[systemd.user] enable`. Vérifier les options prises
  en charge par le debhelper de la cible.
- [ ] Définir la gestion des unités systemd présentes dans les sources mais
  absentes du dossier d’installation. Réutiliser les champs `files` et
  `local_files` et la détection des unités installées par `dh_installsystemd`.
- [ ] Valider `dh_installtmpfiles` et `dh_installsysusers` avec de petits paquets.
  Réutiliser les séquences natives de Debhelper pour les fichiers correctement
  installés et leurs fragments de scripts de maintenance.
- [ ] Définir les niveaux de compatibilité debhelper supplémentaires (13 est
  actuellement utilisé), les restrictions d’architecture et les profils de build
  des relations ajoutées. Valider les extensions `dh-sequence-*` utiles aux
  nouveaux backends via les dépendances de construction.

### Priorité 5 — Isolation et caches

- [ ] Définir l’isolation supplémentaire hors réseau et l’éviction physique
  des caches.

### Évolutions selon les besoins

- [ ] Résoudre les versions exactes des sources Debian via les index `Sources` et
  Debian Snapshot, puis exploiter ces métadonnées dans la CI et le futur catalogue
  Rust. Voir la [note de conception](plan-debian-source-versions.md).
- [ ] Enrichir les entrées des dépôts APT tiers dans le futur catalogue avec les
  versions et familles de paquets disponibles par variante et architecture,
  éventuellement via un fichier annexe TOML généré par CI dans chaque dossier
  de recette. Voir le [cas NVIDIA](plan-debian-source-versions.md#dépôts-apt-tiers--cas-nvidia).
- [ ] Étudier le suivi de branche et le verrouillage de version par Debstall,
  puis choisir un mécanisme après comparaison des paquets `.deb` de pinning,
  des préférences APT gérées directement et d'`apt-mark hold`, en privilégiant
  l'intégration native à Debian et la simplicité.
  Voir la [gestion commune des versions](plan-debian-source-versions.md#gestion-commune-des-versions-par-debstall).
- [ ] Ajouter `--analyse-source URL` pour générer un modèle de Debscript depuis
  une URL Git, une release (`…/releases/latest`, par exemple), une archive ou
  un fichier `.deb`, `.AppImage` ou `.dsc`. Déduire les champs fiables et laisser
  les autres à compléter. Définir l’enrichissement éventuel via les métadonnées
  des hébergeurs. Voir les [exemples de référence](docs/SOURCE-ANALYSIS.md) et le
  [plan détaillé](plan-backend.md#génération-assistée-de-recettes--évolution-future).
- [ ] Évaluer la prise en charge de SHA512 en Debscript. Le traducteur PAC
  accepte déjà cet algorithme.
- [ ] Arguments de nettoyage et option de désactivation des tests.
- [ ] Cache Cargo des index et dépendances Git.
- [ ] Acquisition des sous-modules et objets LFS pour les Debscripts.
- [ ] Releases sur d’autres hébergeurs et vérification des signatures de tags.
