# Plan backend de makedebpkg

<!-- Aligner les colonnes de chaque tableau à chaque modification.
Maximum de 134 caractères par ligne, espaces compris. -->

État consolidé le 17 décembre 2026, après comparaison du code, des recettes
et des validations disponibles. Ce fichier est le plan de référence du moteur
Rust sur la branche `makedebpkg-rs`. Le [plan historique](../../PLAN-BACKEND.md)
reste une référence pour le comportement des clients et du moteur Bash.

## Lecture de l’avancement

- Une case cochée dans une section d’implémentation signifie que le code existe
  et dispose de contrôles automatisés ; elle ne vaut pas validation native de
  tous les cas réels. Les décisions d’architecture sont indiquées en prose.
- Les validations réalisées sont regroupées dans une section dédiée, avec leurs
  limites. Les anciens nombres de tests par étape ne décrivent plus l’état actuel.
- Les travaux ouverts sont regroupés à la fin, dans l’ordre prévu. Ne pas
  réintroduire ailleurs une seconde liste contradictoire des mêmes tâches.
- L’intégration aux clients reste future. Le traducteur pacscript couvre
  le périmètre Debian retenu ; son contrat et ses exclusions figurent en section 4.

## Règles du moteur

1. **Priorité aux `.debscript`.** Stabiliser d’abord le parcours déclaratif
   complet, de la lecture aux paquets vérifiés. Le traducteur pacscript vient
   ensuite et réutilise ce même moteur. Le support Pacstall est fourni par le plugin externe
   distribué dans le paquet séparé `makedebpkg-pacscript`.
2. **Versions des paquets.** Toute construction porte le marqueur
   `makedebpkg` : `VERSION_AMONT-makedebpkgREVISION` pour les paquets Git,
   DKMS, de dépôt et les pacscripts traduits ; `VERSION_DEBIAN+makedebpkgREVISION`
   pour les sources Debian existantes.
   `epoch` est un entier facultatif positif ou nul, distinct de `pkgver` ; il
   préfixe la version Debian sous la forme `EPOCH:VERSION`. Pour une source
   Debian, conserver son epoch si le champ est absent et le remplacer seulement
   si la recette le déclare. Ne pas préfixer les versions amont Cargo ni DKMS.
   Normaliser `epoch = 0` sans préfixe, conformément aux métadonnées de dpkg.
3. **Dépendances minimales.** Limiter les dépendances d’exécution du moteur et
   des paquets. Utiliser les outils Debian natifs en dépendances de construction
   quand ils réalisent correctement le travail. Conserver toute dépendance
   réellement indispensable à l’utilisation du paquet, dont DKMS si nécessaire.
4. **Guide des recettes.** [sample.debscript](../../../recipes/sample.debscript)
   est la référence commune du moteur et des mainteneurs. Il présente des valeurs
   possibles et ne constitue pas une recette exécutable. Préserver les champs
   sans rapport avec une modification et ne pas ajouter de commentaires au sample.
5. **Rust et outils natifs.** Aucun ajout de code ni de dépendance Python au
   backend. Ne pas réimplémenter sans nécessité le travail d’APT ou de dpkg.
6. **Langue.** Code, identifiants, commentaires et messages d’origine en anglais.
   Messages utilisateur dans les catalogues anglais et français, avec sélection
   automatique de la locale et repli anglais. Aucun service de traduction requis.
7. **Périmètre.** Modifier `apps/makedebpkg` et les recettes utiles à sa
   validation. Debstall, makedebpkg Bash et leurs catalogues servent de références
   en lecture. Leur raccordement est une étape séparée.
8. **Tenue du plan.** Après chaque évolution, actualiser la capacité concernée,
   les preuves disponibles et le travail restant. Aligner chaque tableau et
   respecter sa largeur maximale de 134 caractères par ligne, espaces compris.

## Outils et structure retenus

Le moteur Rust valide les recettes, prépare les groupes et les entrées, pilote
les commandes natives, gère les erreurs et publie les résultats.

- Sur l’hôte : Git, curl selon le téléchargement, mmdebstrap, arch-test, unshare, chroot,
  clés d’archive Debian et outils de correspondance des UID/GID si nécessaires.
- Dans le chroot : APT, dpkg-source, dpkg-buildpackage, dpkg-deb, debhelper et
  outils du backend. Lintian est installé dans la cible si explicitement demandé.
- Crates : `serde`, `toml`, `serde_json`, `rust-i18n`, `tempfile`, `sha2`,
  `rustix` et `signal-hook`. Les versions résolues sont dans `Cargo.lock`.
- Édition Rust 2024, version minimale déclarée 1.85. `ignore` reste verrouillé
  à 0.4.23 pour éviter une incompatibilité constatée avec une version ultérieure.
- Modules à noms explicites dans `src/`, planification dans `src/planner.rs`, adaptateurs natifs dans `src/backends/`.
  `maintscripts.rs` gère les fichiers de maintenance, `metadata.rs` les interfaces
  de données, `sources_debian.rs` l’acquisition et l’adaptation des sources Debian.

Le verrou de session utilise `flock` via `rustix` et reste détenu par Rust.
L’exécutable externe `flock` n’est pas requis par ce parcours ; certains tests
natifs l’utilisent encore pour vérifier la libération du verrou.

## Contrat et déroulement d’un appel

### Responsabilités et sorties

Debstall assure la recherche, la sélection et l’installation sur l’hôte. Le
moteur construit des recettes locales pour une suite et des architectures
concrètes, puis retourne les chemins des paquets produits ou un échec.

- [x] Construire directement avec `makedebpkg RECETTE1 RECETTE2`.
- [x] Accepter `--output-dir` et publier dans un nouveau dossier `build-.../`.
- [x] Réserver stdout aux chemins absolus des paquets déclarés en mode build ;
  utiliser NUL avec `--print0`. Envoyer diagnostics et sorties natives sur stderr.
- [x] Conserver les paquets de debug et le manifeste dans le dossier publié,
  sans retourner leurs chemins comme propositions d’installation.
- [x] Fournir `--metadata`, `--shell-metadata` et `--candidate-row`, sans exécuter
  les debscripts. La sortie shell contient des données correctement échappées.

`--package NOM`, répétable, sélectionne les sorties à publier. Toutes les sorties
déclarées restent construites et contrôlées. La publication conserve les dépendances
d’exécution construites, transitivement, à partir de `Depends`, `Pre-Depends`
et des métadonnées des dépôts requis ; les alternatives construites sont conservées.
Le plan affiche la sélection et refuse les noms inconnus lorsque la liste des
binaires est disponible. Les sorties implicites des sources Debian distantes ou
modifiées par des patches sont confirmées après leur construction.
`pkgname` identifie la recette. `packages` sélectionne les sorties principales
et `package.optional` les sorties facultatives. En l’absence de `packages`,
les recettes générées utilisent `pkgname` et les sources Debian découvrent
leurs sorties binaires effectives. La sélection conserve aussi les dépendances
d’exécution construites, y compris les sorties facultatives nécessaires.
Les groupes `package.optional.GROUPE` permettent d’ajouter une sélection via
`--optional RECETTE:GROUPE`. Les références locales `chemin.debscript:GROUPE`
ajoutent les binaires du groupe aux sorties principales du prérequis. Une même
recette peut être référencée en build et en runtime dans la session commune.

### Ordre des opérations

1. Lire et valider les recettes, cibles, chemins et relations de dépendances.
2. Résoudre les prérequis locaux, détecter les cycles et former les groupes.
3. Préparer les entrées privées et les sources Git sans exécuter le build
   sur l’hôte. Refuser une recette modifiée depuis sa planification.
4. Créer un chroot neuf par groupe compatible avec mmdebstrap.
5. Acquérir les sources Debian dans la session, préparer le packaging et faire
   résoudre les dépendances par APT dans la cible.
6. Construire, tester et préparer chaque paquet sans privilèges, successivement
   dans le même chroot. Installer les prérequis avant leur consommateur.
7. Contrôler et mettre les artefacts à l’abri des processus de construction.
8. Publier l’appel entier seulement après réussite de tous les groupes.
9. Laisser mmdebstrap nettoyer les racines et libérer les processus et verrous.
   Conserver les caches récupérables et les journaux privés.

### Partage du chroot

Un appel crée un nouveau chroot par groupe compatible. Le groupe distingue
suite, architecture concrète, Backports et dépôts requis. Les recettes du groupe
se succèdent sans remise à zéro ; elles gardent leurs propres dossiers et UID.

`makedebpkg recette1 recette2` utilise le même environnement si les recettes
sont compatibles. Deux commandes successives créent deux environnements neufs,
tout en réutilisant les téléchargements conservés. Une construction pour amd64
et i386 forme deux groupes. Le support noyau ou binfmt approprié reste nécessaire.

Chaque groupe transmet explicitement `--architectures=ARCH` à mmdebstrap,
y compris pour la cible native. Un hook vérifie ensuite l’architecture réelle
avec `dpkg --print-architecture` avant toute construction. `arch-test` est une
dépendance d’exécution du moteur pour permettre la détection des cibles étrangères.

Le worker de contrôle Rust s’exécute hors de la racine du chroot et appelle
ses outils par chroot : il ne dépend pas de la libc de la cible. Son exécutable
et son manifeste sont transférés par les hooks mmdebstrap. Chaque build possède
un UID sans privilèges et un espace de noms PID pour arrêter ses descendants.

## Capacités implémentées

### Schéma, validation et configuration

- [x] Lecture TOML typée, rejet des champs inconnus et diagnostics par recette
  et champ. `--validate` accepte plusieurs fichiers et continue après une erreur.
- [x] Contrôles des noms, versions, révisions, architectures, références Git,
  modes source/cible, descriptions et combinaisons incompatibles de champs.
- [x] `pkgdesc` global et par paquet, avec description courte non vide et
  paragraphes longs. Préserver les paragraphes dans les contrôles Debian générés.
- [x] Relations compactes ou Debian, alternatives, opérateurs et qualifications
  d’architecture ; normalisation et règles propres à `provides` notamment.
- [x] Résolution des fichiers dans l’arbre de la recette ; rejet des absences,
  dossiers et liens résolus à l’extérieur. Copies privées via descripteurs
  sans suivre des liens de remplacement, avec SHA256 et modes conservés.
- [x] Configuration TOML XDG, repli sur `$HOME/.config`, ou `--config` explicite.
  Options CLI prioritaires et rejet des contradictions avec les recettes.
- [x] Locale selon `LC_ALL`, `LC_MESSAGES`, puis `LANG` ; français pour les
  locales françaises, anglais pour les autres, dont `C` et `POSIX`.
- [x] Déclarer les catalogues comme entrées de compilation pour que Cargo
  reconstruise les traductions embarquées après leur modification.

`target = "all"` ne fixe pas de suite ; `arch = ["all"]` décrit un paquet
indépendant de l’architecture. La cible provient des options, de la configuration
ou de l’hôte Debian identifiable. Une architecture absente utilise la native.
Le multiarchitecture est explicite. `sourcedir` vaut `.` si absent.

Les restrictions d’architecture et profils de build des relations ajoutées par
la recette ne sont pas encore pris en charge. Les relations du packaging amont
restent du ressort des outils Debian. La résolution des paquets APT a lieu
pendant la construction, pas pendant `--validate` ni `--plan`.

### Prérequis locaux et dépôts

- [x] `extramakedepends` : chemins relatifs des recettes nécessaires au build.
- [x] `extradepends` : chemins relatifs des recettes nécessaires à l’exécution.
- [x] Accepter les extensions `.debscript` et `.pacscript` dans ces deux listes.
  Ne pas réintroduire des variables propres au format ou au type dépôt.
- [x] Ordonner récursivement les debscripts, dédupliquer et refuser les cycles,
  sorties concurrentes et prérequis incompatibles avant le bootstrap.
- [x] Installer les binaires des prérequis par APT avant le consommateur.
  Ajouter les noms de build à `Build-Depends` ; pour Git, ajouter les prérequis
  d’exécution ordinaires à `Depends`. Préserver les relations natives des DSC.
- [x] Détecter les dépôts par `type = "repository"`, indépendamment du nom du
  fichier. Propager leur profil aux prérequis ordinaires liés pour partager
  l’environnement, sans regrouper arbitrairement les demandes indépendantes.
- [x] Activer les dépôts requis uniquement dans le chroot. Un dépôt de build
  ne devient pas une dépendance ordinaire du paquet ni une activation sur l’hôte.
- [x] Exporter les paquets des dépôts d’exécution avec les résultats et déclarer
  leurs identifiants dans `X-Debstall-Required-Repositories`.

Les références pacscript sont lues statiquement par le lecteur Rust, puis
ordonnées avec les debscripts. Leurs fonctions restent isolées dans le chroot
commun. La délégation à l’ancien moteur Bash a été supprimée.

### Sources Git, releases et intégrité

- [x] HTTPS, branches, tags annotés, HEAD et commit exact enregistré.
- [x] `release` exclusif avec `tag` et `branch` : commit complet, version de
  release avec tag exact puis préfixe `v`, ou `latest` stable publié sur GitHub.
- [x] `tag = "latest"` sélectionne le dernier tag versionné via le tri natif Git.
  Les pré-releases sont autorisées.
- [x] Cache d’objets par dépôt et fraîcheur par référence ; fetch verrouillé
  et checkout détaché indépendant, sans objets partagés modifiables.
- [x] Empreinte SHA256 obligatoire pour tag ou release fixe. Pour HEAD,
  une branche ou `latest`, l’absence d’empreinte est équivalente à `skip`.
  Toute empreinte fournie reste vérifiée avant application des patches.
- [x] Vérifier le contenu commité avant patches : chemins, modes, blobs,
  liens et fichiers `export-ignore`. Dates de commit et fichiers sales exclus.
  Les gitlinks contribuent leur commit, sans acquisition récursive.
- [x] Fournir `--git-sha256 DEPOT [REFERENCE]` et enregistrer le SHA256 source
  et les entrées locales dans la provenance version 3.
- [x] Appliquer les patches ordonnés avec `git apply --index`, puis recontrôler
  les chemins. Publier la préparation par renommage sans remplacement.

Seul GitHub dispose actuellement d’un adaptateur pour `release = "latest"`.
Les sélecteurs de tags utilisent Git natif. Les debscripts n’acquièrent pas encore les sous-modules
ni les objets LFS ; le traducteur PAC ajoute ces étapes, décrites en section 4.
Les signatures de tags ne sont pas vérifiées.

### Backends de construction

- [x] **Git Makefile** : debhelper compat 13, make, phases natives, préfixe
  `/usr`, `DESTDIR`, dossiers distincts pour les sorties scindées, fichiers
  déclarés, conffiles et dépendances de bibliothèques détectées nativement.
- [x] **Git CMake** : dépendance de build CMake, configuration native et arguments
  déclaratifs, dossier de build séparé, CTest avec respect de `nocheck`,
  installation dans un dossier de préparation et mêmes contrôles Debian.
- [x] **Git Meson** : Meson, Ninja et pkgconf en dépendances de build ; utiliser
  le backend Meson de debhelper pour toutes les phases, avec dossier distinct
  et chemins de bibliothèques multiarch natifs. Arguments déclaratifs dans
  `[overrides]`, dont `--wrap-mode=default` si des sous-projets sont nécessaires.
  MangoHud 0.8.4 est converti en debscript Git avec empreinte vérifiée et
  manifestes Vulkan déclarés par architecture dans `coinstallable_files`.
  La copie pacscript, son `.SRCINFO` et son ancien test shell/Python sont retirés.
- [x] **Git Autoconf** : Autoconf, Automake, libtool et dh-autoreconf en
  dépendances de build ; régénération des entrées en sous-dossier, puis
  configuration, compilation et installation via les helpers Debian.
- [x] **Git Cargo** : Cargo.toml et verrou exigés, acquisition préalable des
  dépendances sans privilèges, build/test/install `--release` ou `--frozen`
  selon la commande, installation des binaires sans suivi Cargo, `CI_VERSION`.
  Une seule sortie binaire est prise en charge actuellement.
- [x] **Git DKMS** : paquet `Architecture: all`, `dh-sequence-dkms`, dépendance
  DKMS, configuration et version du module, sources et fichiers déclarés.
  Aucun module compilé ou installé sur l’hôte ; une sortie par recette.
- [x] **Auto** : sur `buildsystem = "auto"` explicite, détecter Makefile, Cargo,
  CMake, Meson ou Autoconf sans ambiguïté.
  Les entrées Autoconf et leur Makefile généré constituent un seul système.
- [x] **Git sans buildsystem** : installation directe des fichiers et dossiers
  déclarés, sans phases automatiques de construction.
- [x] **Sources Debian** : sources nommées via les index signés de leur suite,
  `.dsc` local ou HTTPS, SHA256 et taille de tous les composants avant extraction
  sans privilèges. Empreinte exigée pour un descripteur HTTPS direct.
- [x] Préserver le packaging Debian et ses dépendances, appliquer les adaptations
  déclarées et le suffixe `+makedebpkgREVISION`, respecter les architectures par
  binaire et contrôler toutes les sorties avant de filtrer celles à publier.
- [x] **Dépôts** : fabriquer un paquet de configuration sans fonction Bash de
  recette, avec clé vérifiée, deb822, préférences et métadonnées de découverte.
- [x] **Binary** : acquérir un fichier local ou HTTPS, vérifier son empreinte,
  extraire les archives avec libarchive dans le chroot et utiliser les mappings
  `files` et `folders`. `sourcedir = "auto"` sélectionne l'unique dossier
  englobant avant d'appliquer les mappings. Les variantes de source et
  d'empreinte sont sélectionnées par architecture.
- [x] **AppImage** : extraire les images de type 2 sous l'utilisateur de build,
  installer leur contenu, un lanceur Rust compilé dans la cible, et les
  métadonnées de bureau disponibles.
- [x] **Deb** : vérifier le nom, la version et l'architecture du `.deb` amont,
  conserver son contenu, les scripts et les métadonnées, avec reconditionnement
  par `dpkg-deb` et `fakeroot`, fusion des champs en Rust et ajout du suffixe `+makedebpkgREVISION`.
  Les deux `.deb` officiels de Heroic 2.22.4 (amd64 et arm64) ont été vérifiés
  et reconditionnés avec ces outils. Les scripts de maintenance, les sommes
  MD5 et les relations de dépendance amont des deux paquets ont été conservés.
  Le test de résolution live de Heroic couvre les deux architectures.
- [x] **Releases GitHub des artefacts** : partager le sélecteur `release = "latest"`
  des recettes Git avec `binary`, `deb` et `appimage`. Résoudre l'artefact par
  type et architecture, avec motif `filename` facultatif, SHA256 et cache commun.
  Lire la version Debian réelle des `.deb` et dériver les autres versions du tag.
  `tag = "latest"` suit la release associée au dernier tag, pré-releases incluses,
  avec un cache distinct de `release = "latest"` (FreeTube).
- [x] **Artefacts binaires APT** : `type = "deb"`, `from = "apt"` et URL de
  l’index `Packages` HTTPS. Lire directement les versions, noms de fichiers et
  SHA256, sélectionner la dernière version Debian grâce à dpkg et mettre en
  cache la résolution par architecture. Réutiliser le backend `.deb` et
  permettre à `remote:` d’exploiter également ces listes de checksums.
  Les sources APT par `[package.NOM]` créent des tâches indépendantes, chacune
  avec sa version et son SHA256. Un paquet `arch = ["all"]` peut accompagner
  les autres architectures avec un reconditionnement reproductible.
- [x] **Artefacts HTTPS sans empreinte publiée** : `sha256 = "skip"` explicite,
  empreinte calculée et vérifiée lors de la réutilisation du cache, TTL et
  `--refresh`. Pour un `.deb` mobile avec `pkgver = "latest"`, lire la version
  dans le paquet téléchargé (Discord). Les binaires et AppImages conservent une
  version explicite ou résolue via Repology.
- [x] **Meta** : générer des paquets de dépendances `Architecture: all`.
- [ ] Rejouer les quatre types d'empaquetage direct dans une session Debian 13
  complète avec le moteur, après validation des règles générées et du
  reconditionnement natif avec `dpkg-deb`.

Les archives de paquet source ne sont pas produites. Les niveaux de compatibilité
debhelper autres que 13 restent à définir.

- [x] Regrouper les sorties Makefile, CMake, Meson ou Autoconf d’un même dossier source
  pour configurer, construire, tester et installer une seule fois.
- [x] Déclarer `install_files` dans chaque section de paquet partageant le dossier.
  Les chemins sont relatifs, littéraux, sans espaces ni motifs ; les dossiers
  sont acceptés. Refuser les affectations absentes ou chevauchantes.
- [x] Répartir le dossier de préparation avec `dh_install` et contrôler les
  fichiers non affectés avec `dh_missing --fail-missing`.
- [x] Ajouter `files` et `local_files` par paquet, avec les mêmes mappings que
  les champs globaux, copies locales privées et empreintes vérifiées.
  Les mappings globaux restent réservés aux recettes à une seule sortie.
- [x] Supprimer les sorties Debian amont vérifiées mais non demandées du dossier
  protégé, sans les publier ni faire échouer son nettoyage.

### Contenu des paquets étrangers coinstallables

- [x] Garder la déclaration explicite, par sortie : `coinstallable = true`
  dans un debscript ou `custom_fields=("Multi-Arch: same")` dans un pacscript.
  Aucune déduction depuis le nombre d’architectures déclarées.
- [x] Détecter l’architecture native avant les chroots et transmettre cette
  valeur au worker. Garder les sorties natives complètes ; filtrer uniquement
  les sorties étrangères coinstallables dont le moteur génère le packaging.
  Les sources Debian, dont les `.dsc` et Mesa, conservent leur packaging amont
  et ne sont jamais filtrées. Aucun champ `coinstallable` à ajouter à Mesa.
- [x] Conserver les espaces de noms propres à la cible : bibliothèques sous
  `/usr/lib/<multiarch>/` et `/lib/<multiarch>/`, en-têtes sous
  `/usr/include/<multiarch>/` et `/usr/include/finclude/<multiarch>/`, GCC sous
  `/usr/lib/gcc/<cible-gnu>/<version>/`, bibliothèque standard Rust sous
  `/usr/lib/rustlib/<cible-rust>/lib/` et scripts GDB sous
  `/usr/share/gdb/auto-load/usr/lib/<multiarch>/`.
  Obtenir les identifiants multiarch et GNU avec `dpkg-architecture` dans la cible.
  Ne pas autoriser globalement `/usr/share`, `/etc`, `lib32` ou `lib64`.
- [x] Réserver `coinstallable_files` aux debscripts Git : liste commune de
  chemins relatifs exacts ou table de listes par architecture Debian.
  Les déclarations par paquet complètent les déclarations globales.
  Vérifier les fichiers sélectionnés avant toute suppression, même pour un
  build natif ; refuser dossiers, jokers, traversées et parents symboliques.
  Les pacscripts refusent ce champ et toutes ses variantes, même vides.
  Le mainteneur est responsable des exceptions ; aucune exception MangoHud,
  Vulkan ou autre application n’est codée dans le moteur.
- [x] Filtrer avant `dh_fixperms`, le strip et le calcul des dépendances.
  Réutiliser les outils natifs `sh` et `find`, sans Python ni nouvelle dépendance
  d’exécution. Journaliser les chemins supprimés et nettoyer les entrées
  conffiles correspondantes. Ne comparer aucun build et ne consulter aucun
  paquet installé. Produire directement les archives finales avec debhelper.

Références : [politique des chemins Debian](https://www.debian.org/doc/debian-policy/ch-opersys.html#file-system-structure),
[libc6-dev](https://packages.debian.org/trixie/i386/libc6-dev/filelist),
[libstd-rust-dev](https://packages.debian.org/trixie/amd64/libstd-rust-dev/filelist)
et [libstdc++6](https://packages.debian.org/trixie/i386/libstdc%2B%2B6/filelist).

### Parallélisme des constructions

- [x] Déterminer le nombre de tâches avec le `nproc` natif du chroot pour chaque
  recette. Sans limite déclarée, utiliser toutes les tâches ainsi disponibles.
- [x] Ajouter `nproc_limit` aux debscripts, au sample et aux métadonnées : entier
  ou chaîne `N` pour un nombre fixe, `-N` pour retirer N à `nproc`, `:N` pour une
  division entière. Les opérandes sont libres, sans liste de valeurs prédéfinies.
  Un nombre de tâches inférieur ou égal à zéro devient 1 ; une division par zéro
  donne également 1. Les chaînes ne permettent aucune exécution shell.
- [x] Appliquer le résultat à `dpkg-buildpackage -j`, `DEB_BUILD_OPTIONS` et
  `CARGO_BUILD_JOBS`, sans limite Cargo forcée à 1. Résoudre chaque recette
  séparément sans modifier les groupes ni recréer le chroot entre recettes.
- [x] Dans les pacscripts, fournir exactement `NCPU=$(nproc)`. Conserver cette
  variable dans le processus des phases ; `nproc_limit` appartient au debscript.
- [x] Afficher dans le journal le nombre retenu et le résultat de `nproc`.

### Réglages des phases Git

La section `[overrides]` suit `backup` dans le sample et contient cinq champs :

- [x] `prepare` : commandes shell, sans privilèges, dans `sourcedir`, avant la
  configuration. Aucune exécution à la lecture ni à la génération sur l’hôte.
- [x] `configure`, `build`, `test`, `install` : arguments supplémentaires aux
  commandes standard du backend, protégés littéralement, dont espaces et dollars.
- [x] `test` raccordé à Makefile, CMake, Meson, Autoconf et Cargo. Une liste absente ou vide conserve
  les tests standard ; elle ne les désactive pas. Le nom retenu est `test`.
- [x] Refuser les phases incompatibles plutôt que les ignorer. Makefile et
  Cargo n’ont pas de commande standard `configure` ; les arguments non vides
  sont refusés. DKMS accepte `prepare`, mais pas les arguments des autres phases.
- [x] `configure` raccordé à CMake, Meson et Autoconf. Pour Autoconf, exécuter `prepare`
  avant la régénération, toujours sans privilèges dans le chroot.

Ces champs ne remplacent pas des fonctions shell complètes. `clean` et un
réglage explicite de désactivation des tests ne sont pas implémentés. Les
exemples du modèle ne constituent pas une demande d’ajouter tous les backends.

### systemd et scripts de maintenance

- [x] `[systemd]` pour Git Makefile, CMake, Meson, Autoconf, Cargo et DKMS, avec deux booléens
  indépendants `enable = false` et `start = false` par défaut, section absente
  comprise. L’activation au démarrage et le démarrage immédiat sont distincts.
- [x] Générer `override_dh_installsystemd`, avec `--no-enable` et/ou `--no-start`
  selon ces valeurs. Les unités restent à installer par le build ou les fichiers
  déclarés. Le moteur ne lance aucun service sur l’hôte.
- [x] Refuser une section systemd explicite pour les sources Debian et les
  dépôts. Les sources Debian conservent leur politique amont ; les unités
  utilisateur ne sont pas gérées par cette section.
- [x] `[scripts]` avec chemins locaux facultatifs `preinst`, `postinst`,
  `prerm`, `postrm`. Le script global s’applique aux sorties déclarées ;
  `[package.nom.scripts]` remplace chaque script indépendamment par binaire.
- [x] Sans déclaration, conserver les scripts amont. Un chemin explicite
  remplace le script correspondant du binaire. Support Git, dépôts et DSC.
- [x] Exiger des scripts UTF-8 `/bin/sh` ou `/bin/bash`, avec `-e` facultatif,
  sans NUL ni CR et avec exactement une ligne `#DEBHELPER#` isolée, pour conserver
  les fragments de maintenance automatiques, notamment systemd.
- [x] Copier depuis les entrées privées vérifiées vers `debian/paquet.script`
  en mode 0755, sans exécuter les scripts pendant la lecture ou la préparation.

### Caches, journaux et cycle de vie

- [x] Cache XDG ou `$HOME/.cache/makedebpkg-rs`, `--cache-dir`, validité de
  24 h par défaut, `--cache-ttl-hours` et `--refresh` pour la construction.
- [x] Mesurer la validité depuis le dernier rafraîchissement réussi ; lecture
  sans prolongation. Dates futures ou invalides non fiables, zéro force le
  rafraîchissement. Conserver la date précédente après un échec de mise à jour.
- [x] Conserver archives APT, objets Git, sources Debian vérifiées et archives
  de crates ; vérifier les index APT réutilisés par leur manifeste d’intégrité.
- [x] Séparer les caches selon suite, architecture, Backports et recettes de
  dépôts ; sérialiser la session par verrou détenu dans Rust, annulable à l’attente.
- [x] Réutiliser les index APT frais, rafraîchir après expiration, altération ou
  forçage. Un fichier immuable vérifié peut rester réutilisable après expiration
  des métadonnées ; le TTL n’est pas une suppression des téléchargements.
- [x] Conserver les caches récupérables après un échec ordinaire du worker avant
  de faire échouer la session. Une interruption peut empêcher certains hooks.
- [x] Journaux privés persistants par session dans le cache d’environnement,
  avec affichage simultané des sorties sur stderr.
- [x] Transmettre SIGINT/SIGTERM aux groupes de processus, attendre le nettoyage,
  libérer les verrous et abandonner les résultats non publiés.

La politique d’éviction physique, le mode hors ligne, le cache des index Cargo
et des dépendances Git de Cargo restent ouverts. Le nettoyage après SIGKILL ou
panne machine n’est pas garanti. Le chroot et les UID distincts ne constituent
pas une isolation complète contre des sources hostiles.

`--check-chroots` crée des environnements minimaux sans compiler ni installer
les dépendances des recettes. Il transmet les mêmes réglages TTL et `--refresh`
que la construction et configure les dépôts tiers via la session commune.
Un échec de mise à jour APT fait échouer le contrôle. Les index sont exportés
dans un dossier vide puis remplacent l’ensemble précédent, sans conserver de
fichiers parasites après un rafraîchissement.

### Contrôle et publication

- [x] Contrôler via dpkg-deb cible les noms, sources, versions et architectures
  des paquets déclarés et de debug, avec copie protégée sans suivi de liens.
- [x] Recontrôler les empreintes après extraction. Refuser les collisions de
  nom avec contenu différent ; dédupliquer les fichiers identiques.
- [x] Publier tous les groupes par un renommage sans remplacement après réussite
  globale ; conserver les publications précédentes après un échec.
- [x] Ajouter `--lintian` : outil natif sans privilèges dans la cible, échec sur
  les erreurs avant publication. Contrôle natif réalisé sur les paquets de dépôts.
- [x] Corriger les erreurs révélées par Lintian : descriptions longues de repli
  et horodatage reproductible au 1er janvier 2000 pour les paquets de dépôts.
  Les exceptions Lintian ne couvrent que les chemins `.sources` et `.pref`
  expressément installés par ces paquets de configuration, avec justification.
- [x] Préfixer les champs personnalisés par `XB-` dans le contrôle source
  (`XB-X-Debstall-*`) pour conserver les en-têtes `X-Debstall-*` dans les `.deb`.

## Recettes de référence et responsabilités des dépôts

Les recettes sont dans [recipes/packages](../../../recipes/packages/).

- **Mesa** : source sid, cible trixie avec Backports, amd64/i386, patches et neuf
  sorties. Les trois prérequis libdrm, venus-protocol et wayland-protocols ont été
  portés en debscripts ; le plan les ordonne avant Mesa pour chaque architecture.
  Aucune compilation complète de Mesa n’est demandée pour valider ce parcours.
- **Xboxctl** : Git et Cargo, dépendances versionnées, patch et règle udev locale.
- **it87 et Xonedo** : Git et DKMS ; Xonedo ajoute firmwares et fichier modprobe.
- **Debstall** : Git Makefile, recette du client Bash seul ; le constructeur
  Rust est fourni par la recette `makedebpkg` autonome.
- Les recettes Git existantes ont leurs empreintes ; la contrainte de version
  de la recette Debstall utilise maintenant le marqueur `makedebpkg`.
- Les trois recettes de dépôts Backports, Fast Forward et NVIDIA
  existent en debscript. Brave et VSCodium utilisent désormais leurs recettes
  `-latest-deb` pour suivre les binaires via les index Packages HTTPS. Les copies pacscript ont été retirées
  pour ces dépôts, Debstall
  et les trois prérequis de Mesa. Les recettes sans équivalent debscript restent
  présentes. L’index du dépôt lit les métadonnées debscript avec le moteur Rust ;
  les lecteurs et transactions des clients Bash restent à raccorder séparément.

`[repository]` décrit URI, cibles, suites, composants, architectures du dépôt,
clé locale et SHA256, priorité et logiciels proposés. Les variantes par cible
couvrent NVIDIA bookworm/trixie ; les suites exactes `./` acceptent l’absence de
composants. Distinguer les architectures du dépôt de `arch = ["all"]` du paquet
qui ne transporte que sa configuration. La liste de logiciels sert à l’interface
et ne devient pas une liste de dépendances.

Backports et les quatre suites Fast Forward conservent une préférence 100.
Chaque source utilise sa clé limitée par `Signed-By`. Le paquet ne lance pas
APT dans ses scripts de maintenance et ne modifie pas l’hôte à sa construction.

Avant installation, Debstall devra annoncer un dépôt d’exécution absent ou
désactivé et inclure son activation dans la transaction présentée. Le moteur
fournit les identifiants et paquets requis. Un dépôt utilisé uniquement au build
ne déclenche pas d’activation sur l’hôte. Debstall peut préparer les versions
dans un espace APT temporaire, comme son mécanisme existant `apt-repo.sh`.

Désactivation, suppression et purge sont distinctes : le client devra traiter
les conffiles conservés et la réactivation explicite. La préférence 100 n’est
pas un blocage absolu des installations ; présenter l’effet sur les candidates.

Références : [sources APT et Signed-By](https://manpages.debian.org/trixie/apt/sources.list.5.en.html)
et [priorités APT](https://manpages.debian.org/trixie/apt/apt_preferences.5.en.html).

## Validations réalisées et portée

### État automatisé actuel

- Le 19 décembre, **177 tests réussis, 20 ignorés, aucun échec** sur le
  workspace avec Rust 1.95. Formatage et Clippy strict validés. Les tests
  spécifiques aux artefacts ont aussi été exécutés avec les outils natifs,
  dont le reconditionnement avec conservation des propriétaires non-root.
  L'installation du moteur et du plugin dans un préfixe temporaire, la
  découverte dans le répertoire privé et la validation d'un Pacscript sont
  vérifiées. La matrice Rust 1.85 et les builds complets en chroot après les
  refactorisations restent à rejouer.

- Le 18 décembre, validation des alias d'architecture PAC et des empreintes
  SHA512 : 24 tests unitaires et 11 tests d'intégration PAC réussis, deux tests
  natifs ignorés, Clippy strict avec Pacstall et compilation sans Pacstall
  réussis sous Rust 1.95. Les onze pacscripts du catalogue retenus localement
  passent de quatre à sept succès avec `--validate` et `--plan` en trixie amd64.
  Les deux recettes AIC8800D80 et it87 sont désormais acceptées. Les quatre
  autres échouent sur `pacdeps`, `AARCH` ou les empreintes manquantes.
  Les empreintes correctes et incorrectes sont testées sur fichiers et Git
  locaux, sans compiler les recettes réelles. Rust 1.85 reste à vérifier.

- Migration de la coinstallabilité : suites complètes et Clippy strict validés
  avec le Rust courant, avec et sans Pacstall. Les trois recettes migrées sont
  validées sans acquisition ni build. Aucun nouveau build MangoHud n’est lancé.
  Couverture ajoutée : héritage global/par sortie, variantes PAC, refus de
  l’ancien champ, doublons et valeurs non prises en charge, paquets `all`,
  génération unique du champ et préservation des métadonnées Debian amont.
- Matrice complète précédente, Rust 1.95 : **125 tests réussis,
  12 ignorés sans Pacstall ; 154 réussis, 14 ignorés avec Pacstall ; aucun échec**.
  Le suffixe commun `makedebpkg`, les références des sorties PAC, les versions
  des sources Debian et les métadonnées des candidats sont vérifiés.
  Ce compte exclut les deux exécutions supplémentaires d’auxiliaires en
  sous-processus ; les anciens totaux additionnaient aussi ces résultats.
  Certains tests ignorés sont des auxiliaires de sous-processus ; tous ne sont
  pas des parcours natifs autonomes. Formatage et Clippy passent.
- La matrice complète précédente sous Rust 1.85.1 comptait 117 réussites sans
  Pacstall et 141 avec. Le nouveau parcours natif multiarch compile et passe
  sous Rust 1.85.1 ; toute la matrice n’a pas été rejouée sous cette version.
- Couverture : schéma, erreurs, relations, graphes, sources et empreintes,
  caches, publication, interruptions simulées, métadonnées et traductions.
- Les tests des phases exécutent des helpers contrôlés pour vérifier l’ordre
  et les arguments littéraux Makefile, dont `test`. Cargo vérifie la génération
  des commandes. Cela ne remplace pas un build natif de chaque recette réelle.
- Les cinq recettes de dépôts passent `--validate`. Le plan réel de Mesa
  ordonne ses prérequis en amd64 et i386 sans compiler.

### Validations natives déjà obtenues

- Meson : le petit paquet C coinstallable est également construit via les
  helpers Meson natifs, en amd64 et i386. Arguments de configuration et de test,
  phase `prepare`, chemins multiarch, filtrage, dépendances et installation
  des deux `.deb` dans les deux ordres sont vérifiés sous Rust 1.85.1.
  La vraie release Git MangoHud 0.8.4 et son empreinte sont acquises et vérifiées ;
  son packaging Meson et ses exceptions par architecture sont générés sans
  compilation du projet. Aucun nouveau build MangoHud complet n’a été lancé.
- Filtrage multiarch : deux minuscules recettes C Git et une recette PAC,
  construites en amd64 et i386 dans deux chroots frais avec caches existants.
  Le paquet natif reste complet ; le paquet étranger coinstallable conserve
  sa bibliothèque, son lien et le fichier déclaré. Le paquet non coinstallable
  reste complet, même en i386. Le binaire retiré ne contribue plus à la
  dépendance libc6 ; ses entrées conffiles supprimées ne restent pas déclarées.
  Les deux `.deb` coinstallables s’installent avec dpkg dans les deux ordres,
  y compris i386 seul avant amd64. Vérification des fichiers et exécution de
  l’outil natif réussies. Aucun build MangoHud, Mesa ou autre gros paquet.
  La première tentative avait une référence Git erronée dans la fixture ;
  la relance corrigée et les deux ordres d’installation finissent sans erreur.
- Petits projets CMake, Autoconf, Makefile et source Debian dans une session
  commune : arguments `configure`, préparation avant autoreconf, CTest,
  installation unique par dossier et répartition de fichiers vérifiés.
  La sélection publie cinq binaires, conserve une dépendance d’exécution
  alternative construite et omet les autres sorties, dont un binaire amont DSC.
  Un second appel ajoute volontairement un fichier sans affectation :
  `dh_missing` refuse le build et la publication précédente reste inchangée.
- Petites constructions Makefile simple et scindé : exécutables, dépendances
  détectées, paquet de données et conffiles inspectés dans les `.deb`.
- Deux recettes dans un chroot partagé, puis environnement neuf au nouvel appel,
  prérequis installés dans l’ordre, absence de publication partielle sur échec,
  SIGTERM réel, suppression du chroot et libération du verrou : contrôlés
  de nouveau sur le parcours corrigé.
- Petit Cargo, DKMS de données, source Debian locale et paquet de dépôt dans
  une même session : deux appels natifs successifs réussis. Le second réutilise
  les index sans renouveler leur date de validité.
- Index APT et dépôt signé supplémentaire : cinq sessions natives vérifient
  la réutilisation, l’expiration, un fichier parasite et `--refresh`, avec
  disparition du parasite après rafraîchissement. Les réglages de la CLI
  `--check-chroots` sont également couverts par un test de propagation.
- Les cinq vrais paquets Backports, Fast Forward, Brave, VSCodium et NVIDIA
  sont construits avec `--lintian` dans une session trixie. Les archives sont
  inspectées : préférences 100, configuration APT et en-têtes de type/moteur.
  La variante NVIDIA bookworm est construite et contrôlée avec les outils
  natifs Debian, sans créer un chroot bookworm ; sa clé et son URL sont vérifiées.
  Un en-tête de dépôts requis est aussi vérifié dans le `.deb` final.
- Le premier passage Lintian a bien bloqué la publication sur des erreurs de
  métadonnées. Après correction, les six archives passent avec seulement les
  exceptions APT ciblées, sans désactivation générale des autres erreurs.
- Dernier contrôle ciblé : petit paquet de données généré par le code Rust,
  construit dans un conteneur Debian temporaire. Quatre scripts présents en
  mode exécutable dans le `.deb`, marqueurs remplacés, fragments systemd insérés,
  aucune activation ni démarrage demandés, aucun script de maintenance exécuté.
  Ce contrôle ciblé ne rejoue pas le cycle complet mmdebstrap.
- Traducteur PAC : trois petites recettes PAC et une recette de dépôt produisent
  cinq `.deb` dans le même chroot. Helpers, dépendances locales, `limit_kver`,
  suppression réelle de `hello` par `Build-Conflicts`, champ personnalisé dans
  l’archive, Git HTTPS, `origin`, `git_pkgver` et changelog sont vérifiés.
  Un second appel recrée son chroot et réutilise les caches ; un `check` en
  échec interdit toute publication. La correction de capture de `uname` et
  l’inspection des dépôts appartenant au build user sont incluses dans cet essai.
- Sous-modules imbriqués : commits exacts, URLs relatives, cache commun et
  checkouts indépendants vérifiés avec des dépôts locaux minuscules.
- Git LFS natif : fichier de 26 octets, téléchargement depuis un dépôt local,
  checkout, réutilisation sans fetch et remplacement d’un objet de cache corrompu.
  Ce test supplémentaire réussit sous Rust 1.85.1 ; il ne valide pas un serveur
  LFS HTTPS réel ni un gros build. L’intégration au worker est couverte par le
  parcours Git sans pointeur LFS et les contrôles unitaires des objets.
- Les exécutables natifs utilisés ici ont été compilés avec Rust 1.85.1,
  avec les dépendances verrouillées.
- Parallélisme : cinq minuscules debscripts dans un même chroot ont confirmé
  les nombres par défaut, fixe, soustrait, divisé et ramené à 1, via les options
  réellement reçues par Make et les environnements Debian/Cargo. Un second essai
  mélange ces cinq recettes et un pacscript : `NCPU` correspond bien à `nproc`.
  Avec 12 tâches disponibles, les nombres contrôlés sont 12, 3, 10, 4 et 1 ;
  les tests unitaires couvrent d’autres opérandes, arrondis et valeurs nulles.
  L’ancien test CLI négatif utilise maintenant une recette absente plutôt
  qu’un build Mesa réel dépendant des permissions de l’environnement.
  Le build MangoHud interrompu n’a pas été relancé pour ce contrôle.
- MangoHud 0.8.4 en pacscript : construction complète amd64 et i386 réussie
  avec 12 tâches et publication commune. Bibliothèques ELF64/ELF32, architectures
  Debian, versions `0.8.4-pacscript1`, `Multi-Arch: same` et fichiers partagés
  identiques vérifiés. Les archives de débogage correspondantes sont conservées.
  Ce contrôle a révélé l’absence d’architecture explicite dans l’appel mmdebstrap :
  corrigée par `--architectures=ARCH`, avec test des arguments amd64/i386/arm64.
  `arch-test` est désormais une dépendance native déclarée du moteur ; le précontrôle
  d’un vrai chroot i386 réussit avant la construction. Le conteneur de contrôle
  reste amd64 et le worker appelle les outils natifs de chaque racine cible.
  La construction et la coinstallation des fichiers ont été contrôlées ;
  l’affichage de l’overlay dans une application graphique n’a pas été testé.

Les conteneurs créés pour ces contrôles ont été supprimés. Les journaux locaux
sous `/tmp` sont des preuves temporaires, pas des artefacts durables garantis.
Aucun gros build n’a été nécessaire ni lancé pour les derniers contrôles.

## Travaux restants dans l’ordre prévu

### 1. Cohérence du plan et des interfaces — présente mise à jour

- [x] Remplacer l’accumulation historique par un état unique du code et des
  décisions, avec distinction entre implémentation et validation native.
- [x] Corriger les aides anglaises et françaises : construction disponible,
  plan sans exécution, caches réels, prérequis natifs et options actuelles.
- [x] Conserver explicitement les limites réelles plutôt que les annoncer
  comme implémentées : compatibilité pacscript complète, contrôles natifs
  restants et intégration.

### 2. Validation et stabilisation du parcours debscript

- [x] Transmettre les réglages TTL/refresh à `--check-chroots` et partager
  l’activation des dépôts tiers avec le parcours de construction.
- [x] Rejouer les petits parcours natifs : backends partagés,
  prérequis, nouvelle commande, index frais/expirés/altérés, `--refresh`, échecs,
  interruptions et libération des verrous. Aucun gros build requis.
- [x] Construire et inspecter les cinq paquets réels de dépôts, dont variantes
  NVIDIA et préférences 100. Une validation de schéma ne suffit pas.
- [x] Terminer le contrôle natif de `--lintian` après correction des erreurs
  révélées dans les paquets de dépôts.
- [ ] Auditer les métadonnées de licence pour les autres familles de paquets.
- [x] Refaire les contrôles de compilation et tests avec Rust 1.85.1.
  Conserver ce contrôle lors des évolutions des dépendances.
- [ ] Examiner les dépendances masquées par le chroot partagé et choisir une
  stratégie de détection sans recréer ni remettre à zéro le chroot entre recettes.

### 3. Compléments du modèle debscript

- [x] Ajouter `nproc_limit`, calculé à partir de `nproc` pour chaque recette,
  avec formes fixe, soustraction et division entière, et plancher à une tâche.
- [x] Ajouter `epoch` au sample, au modèle commun et aux versions des paquets
  Git, DKMS, dépôts, sources Debian et pacscripts traduits. Propager le champ
  dans les métadonnées et les index candidats, conserver l’amont sans epoch et
  vérifier les dépendances entre sorties PAC scindées avec leur epoch commun.
  Validation : tests dédiés aux epochs, Clippy strict et formatage ;
  deux minuscules paquets contrôlés avec `dpkg-deb` pour les epochs 2 et 0,
  avec leurs versions issues de l’index candidat Rust. Vérifier la normalisation
  de zéro, l’absence d’epoch dans le nom des archives et l’ordre avec `dpkg`.
- [x] Ajouter CMake et Autoconf et raccorder les arguments de `configure`.
- [x] Définir les fichiers et règles d’installation par sortie scindée quand
  plusieurs sorties Git partagent un même dossier source.
- [x] Ajouter la sélection CLI des binaires publiés avec leurs dépendances réelles.
- [x] Ajouter [DEBSCRIPT.md](docs/DEBSCRIPT.md), guide des champs requis, défauts et
  limites par backend, en conservant le sample comme guide des valeurs possibles.
- [ ] Définir les autres niveaux de compatibilité debhelper, restrictions
  d’architecture et profils de build des relations ajoutées par une recette.
- [ ] Adapter explicitement la politique systemd des sources Debian en
  préservant les règles et scripts amont.
- [ ] Décider, selon les besoins réels, des arguments `clean` et d’une option
  de désactivation des tests ; aucune de ces propositions n’est implémentée.
- [x] Garder Internet accessible pendant téléchargements, builds et tests,
  notamment pour Cargo. Aucune isolation réseau pilotée par une recette.
- [ ] Définir l’isolation supplémentaire hors réseau et l’éviction physique
  des caches. Un éventuel mode hors ligne reste hors périmètre actuel.
- [ ] Étendre si nécessaire les caches Cargo aux index et dépendances Git,
  les releases aux autres hébergeurs, et les debscripts aux sous-modules et LFS.
  Le traducteur PAC dispose de ces acquisitions ; la vérification des signatures
  de tags reste une extension distincte.

#### Génération assistée de recettes — évolution future

- [ ] Ajouter `makedebpkg --analyse-source URL` pour fournir un modèle TOML de
  Debscript sur stdout, à partir de la nature et du chemin de l’URL. Le résultat
  doit rester éditable et respecter le format du sample. Les cas de référence
  sont documentés dans [docs/SOURCE-ANALYSIS.md](docs/SOURCE-ANALYSIS.md).
- [ ] Définir les règles de reconnaissance des URL, notamment les cas suivants.
  - Dépôt Git ou URL terminée par `.git`. Proposer `from = "git"` et l’URL
    normalisée du dépôt dans `source`.
  - Page `…/releases/latest` d’un hébergeur pris en charge. Identifier le dépôt
    et proposer `release = "latest"`.
  - Page d’une release identifiée ou URL `…/releases/download/TAG/FICHIER`.
    Déduire le tag ou la version lorsqu’ils sont explicites, et conserver l’URL
    du fichier lorsqu’il s’agit d’un artefact de release.
  - `.tar.gz`, `.tar.xz`, `.tar.bz2`, `.tar.zst`, `.tgz`, `.zip`. Reconnaître
    une archive. Déterminer le type source ou binaire lorsque possible.
  - `.deb`, `.AppImage`, `.dsc`. Proposer le type ou le mode source correspondant
    dès qu’il est pris en charge par le moteur.
- [ ] Définir comment traiter les URL ambiguës, paramètres, fragments et suffixes
  de fichier, ainsi que l’identification éventuelle de la version et de
  l’architecture depuis le nom de l’artefact. Laisser les champs incertains à
  compléter et signaler les informations manquantes.
- [ ] Décider du niveau d’enrichissement via les métadonnées des hébergeurs
  (nom, description, licence, version, empreinte et fichiers par architecture).
  Réutiliser les mécanismes de détection et d’acquisition du moteur. L’analyse
  prépare une recette, sans exécuter ses phases de construction.

### 4. Traducteur pacscript vers le moteur commun — périmètre retenu terminé

Références du format : [Pacscript 101](https://wiki.rhinolinux.org/dev/pacstall-101),
[variables](https://wiki.rhinolinux.org/dev/pacstall-101/Variables) et
[fonctions](https://wiki.rhinolinux.org/dev/pacstall-101/Functions).
Le wiki définit le format attendu ; la liste suivante décrit le contrat Debian
retenu et ses exclusions. L’ancien moteur Bash n’est appelé
ni pour les métadonnées ni pour les constructions. Les capacités ci-dessous
sont disponibles via le plugin externe `makedebpkg-pacscript`.

- [x] Séparer la traduction Pacscript du moteur Debian dans un exécutable
  installable séparément. Le moteur ne dépend plus de Tree-sitter.
- [x] Définir un protocole JSON versionné pour les traducteurs externes, avec
  découverte par extension dans `/usr/lib/makedebpkg/plugins/`, traduction des métadonnées, résolution de la cible
  et préparation de la source et du packaging Debian.
- [x] Distribuer le moteur et le traducteur Pacscript dans deux paquets Debian.

- [x] Analyser la syntaxe Bash avec `tree-sitter` et `tree-sitter-bash`, intégrés
  au binaire Rust du traducteur. Leur compilation demande un compilateur C.
- [x] Lire littéraux, tableaux et interpolations de variables déjà connues sans
  exécuter la recette sur l’hôte. Refuser commandes et métadonnées dynamiques
  au niveau global. Conserver intégralement fonctions auxiliaires et heredocs.
- [x] Traduire les métadonnées vers `Recipe`, son validateur et la génération
  Debian commune. Les fonctions shell restent une représentation interne ;
  aucun champ supplémentaire n’est ajouté au guide public `sample.debscript`.
- [x] Exécuter `prepare`, `build`, `check` et `package` dans cet ordre, en partant
  de `srcdir` à chaque phase. Conserver l’état shell entre les trois premières
  phases ; isoler chaque fonction de paquet dans un sous-processus Bash.
  `configure` n’est pas une phase automatique du format PAC.
- [x] Gérer `pkgname` simple ou multiple, `gives`, les descriptions et dépendances
  statiques par sortie, les sorties `all`, `autodepends` et les
  bibliothèques privées déclarées pour `dh_shlibdeps`.
- [x] Garder la coinstallabilité explicite : `custom_fields=("Multi-Arch: same")`
  devient `coinstallable = true` dans le modèle debscript commun, par sortie.
  `Multi-Arch: no` devient `false` ; `foreign` et `allowed` restent refusés.
  Refuser l’ancienne variable PAC non standard `coinstallable`, même par cible
  ou dans une fonction de paquet. Migrer MangoHud, libstrangle et libstd Rust.
  Le debscript accepte ce booléen globalement et dans `[package."nom"]` ;
  la valeur propre au paquet remplace le défaut global. Sans déclaration,
  aucune déduction depuis les architectures ; préserver les champs Debian amont.
  Refuser `true` pour les paquets `all`, DKMS et les paquets de dépôt.
- [x] Unifier les versions des paquets sous `VERSION-makedebpkgREVISION`, avec
  `epoch` facultatif. Adapter les contraintes de version historiques entre
  les sorties nommées d'une même recette PAC.
- [x] Générer les hooks Debian depuis `pre_install`, `pre_upgrade`, `post_install`,
  `post_upgrade`, `pre_remove` et `post_remove`, avec le repli installation/upgrade.
  La lecture et la fabrication ne lancent jamais ces hooks sur l’hôte.
- [x] Acquérir les archives HTTPS et fichiers locaux, vérifier `sha256sums`, `sha512sums` ou
  `SKIP`, gérer les variantes de sources par architecture et suite, `noextract`
  et les renommages `nom::`, `@dossier::`, `nom@dossier::`. Extraire avec libarchive
  sans privilèges dans le chroot. Les noms de renommage restent simples.
- [x] Réutiliser le cache commun des sources vérifiées ; appliquer TTL et refresh
  aux sources `SKIP`, sans renouveler leur fraîcheur lors d’une simple lecture.
  Une source épinglée et toujours conforme à ses empreintes est immuable.
- [x] Raccorder prérequis PAC et appels mixtes aux groupes, à APT, aux caches,
  aux contrôles et à la publication atomique existants. Un nouvel appel recrée
  son chroot ; plusieurs recettes compatibles du même appel le partagent.
- [x] Cibler uniquement Debian. Ignorer les variantes Ubuntu explicites et
  celles des suites Ubuntu reconnues, ainsi que leurs sélecteurs dans les listes
  mixtes. Une recette déclarée uniquement compatible Ubuntu reste hors cible.
  Les contraintes et variantes Debian restent applicables.
- [x] Ignorer `external_connection` : Internet est disponible pendant les builds
  et les tests, quelle que soit sa valeur. Conserver les autres isolations du chroot.
- [x] Refuser définitivement `pacdeps`, dont le rôle build/runtime est ambigu.
  Exiger des chemins explicites dans `extramakedepends` pour construire et
  `extradepends` pour l’exécution. Aucune classification automatique ni prise
  en charge future de `pacdeps` n’est prévue.
- [x] Valider statiquement les cinq pacscripts restants du dépôt recipes.
  Petit essai Debian réussi : trois pacscripts, un debscript de dépôt, cinq
  paquets, dépendances locales, vérification des phases et architectures mixtes.
  Le second appel recrée son chroot avec les caches existants ; un `check`
  volontairement en échec bloque toute publication. Internet disponible même
  avec `external_connection=false` et source Git HTTPS minuscule vérifiés dans
  Debian, avec `origin`, `git_pkgver` et commit conservé dans le changelog.
  Suite complète, contrôle Rust 1.85.1, Clippy strict et formatage réussis ;
  les chiffres courants figurent dans la section de validation.
  Aucun build réel de Rust, MangoHud ou autre gros projet n’a été lancé.
- [x] Acquérir les sources Git PAC via le cache Git commun, sans seconde chaîne
  de construction : HTTPS avec préfixe `git+` ou suffixe `.git`, HEAD, branches,
  tags annotés et commits complets 40/64 chiffres. Réutiliser TTL, refresh,
  verrouillage et objets partagés ; transmettre des checkouts superficiels
  indépendants au chroot, avec leur dépôt `.git` et leur remote `origin`.
- [x] Vérifier les Git PAC par les empreintes SHA256 ou SHA512 des contenus
  canoniques avant patches, ou accepter `SKIP` explicite. Consigner les commits dans le
  changelog et fournir `git_pkgver` en phase de build pour la première source
  Git d’une recette `-git`. Le `pkgver` statique reste requis.
- [x] Accepter SHA256, SHA512 et `SKIP` pour les pacscripts. Vérifier les deux
  empreintes lorsqu'elles sont déclarées pour une même source. Les autres
  algorithmes restent refusés. Les debscripts conservent le champ `sha256`.
- [x] Normaliser les alias Pacscript x86_64, aarch64, i686 et armv7h vers
  amd64, arm64, i386 et armhf, y compris les suffixes des variantes.
- [x] Acquérir les sous-modules récursifs à leurs commits exacts via le cache Git
  commun. Accepter HTTPS et URLs relatives ; borner profondeur, nombre et cycles.
  `nosubmodules` omet explicitement la récursion d’une source. Consigner les
  commits des sous-modules dans le changelog.
- [x] Hydrater LFS avec `git-lfs`, dépendance de build des sources Git PAC,
  sans filtre exécuté sur l’hôte. Vérifier pointeurs, tailles et SHA256 ; mettre
  les objets immuables vérifiés en cache et remplacer les copies corrompues.
  Le build user utilise un endpoint HTTPS, éventuellement fourni par `.lfsconfig`.
- [x] Résoudre les variantes de métadonnées avant groupement : base, architecture,
  Debian, suite, Debian/architecture, suite/architecture. Concaténer les tableaux,
  remplacer les scalaires ; les sources des recettes `-deb` sont remplacées.
  Appliquer ces règles aux sorties, relations, descriptions et autres champs
  reconnus, sans faire varier l’identité source ni les chemins de prérequis locaux.
- [x] Accepter plusieurs sélecteurs `compatible` et `incompatible`, les motifs
  et les alias numériques Debian. Une exclusion est prioritaire ; vérifier la
  suite réellement planifiée. Un seul sélecteur Debian exact peut fournir le défaut.
- [x] Générer `Build-Conflicts` depuis `makeconflicts` et `checkconflicts`, résolus
  par APT. Vérifier `limit_kver` avec les comparaisons Debian. Propager les
  `custom_fields` dans le `.deb` via `XB-`, avec validation des noms, doublons,
  champs réservés et continuations pour empêcher une injection de stanza.
- [x] Fournir les helpers de messages, commandes, fonctions, tableaux,
  téléchargement HTTPS et interrogation des paquets installés, sans interaction
  ni élévation. `is_package_installed` exige aussi un marqueur de version
  `makedebpkg`, `pacscript` ou `pacstall` ; aucune base Pacstall séparée n’est créée.
- [x] Étendre la lecture statique à `+=`, indices et propagation de tableaux,
  valeurs de repli, longueurs, sous-chaînes, casse, retraits et remplacements.
  Refuser expansions ambiguës de tableaux, calcul shell et commandes globales ;
  conserver la logique exécutable dans les fonctions isolées. Les métadonnées
  doivent rester déclaratives, y compris au début des fonctions de paquet.
- [x] Traduire les diagnostics détaillés du lecteur et des acquisitions PAC
  avec les catalogues en/fr ; vérifier les clés, paramètres et une erreur CLI
  réellement affichée en français.

Le contrat de ce traducteur est clos pour le périmètre décidé : Debian,
métadonnées statiques, sources HTTPS ou locales et fonctions isolées. Ubuntu,
`pacdeps`, `external_connection` comme restriction réseau, autres algorithmes
de somme, transports supplémentaires, `mask` et helpers interactifs du client
ne sont pas des tâches restantes de ce portage. Les transports supplémentaires
pourront faire l’objet d’une décision distincte si une recette en a besoin.
La référence précise du sous-ensemble Bash accepté figure dans [README.md](README.md).

### 5. Intégration future aux clients, hors portage actuel

- [ ] Raccorder les métadonnées Rust aux catalogues et transactions Debstall.
- [ ] Annoncer les dépôts d’exécution nécessaires avant installation, préparer
  leurs index temporaires et intégrer leurs paquets de configuration.
- [ ] Traiter la réactivation des conffiles supprimés ou désactivés après
  consentement, sans restauration générale des fichiers des autres paquets.
- [ ] Traiter la migration des suffixes historiques `debscript`, `debstall`,
  `pacscript` et `pacstall`. À version amont égale, le suffixe `makedebpkg`
  précède `pacscript` et `pacstall` dans le tri Debian. La migration des paquets
  installés nécessite une décision explicite des clients.

Les changements d’intégration initialement apportés aux clients Bash ont été
retirés. Ne pas les réintroduire pendant la stabilisation du moteur Rust.
