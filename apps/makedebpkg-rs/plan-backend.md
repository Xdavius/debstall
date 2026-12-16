# Plan backend de makedebpkg-rs

<!-- Aligner les colonnes de chaque tableau à chaque modification.
Maximum de 134 caractères par ligne, espaces compris. -->

État consolidé le 16 décembre 2026, après comparaison du code, des recettes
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
- L’intégration aux clients et le traducteur pacscript sont des étapes futures.
  Leur absence ne signifie pas que les backends debscript restent à écrire.

## Règles du moteur

1. **Priorité aux `.debscript`.** Stabiliser d’abord le parcours déclaratif
   complet, de la lecture aux paquets vérifiés. Le traducteur pacscript vient
   ensuite et réutilisera ce même moteur.
2. **Versions des paquets.** Toute construction debscript porte le marqueur
   `debscript` : `VERSION_AMONT-debscriptREVISION` pour les paquets Git et de
   dépôt, `VERSION_DEBIAN+debscriptREVISION` pour les sources Debian existantes.
   Conserver l’origine pacscript et son marqueur lors de sa future traduction.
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
7. **Périmètre.** Modifier `apps/makedebpkg-rs` et les recettes utiles à sa
   validation. Debstall, makedebpkg Bash et leurs catalogues servent de références
   en lecture. Leur raccordement est une étape séparée.
8. **Tenue du plan.** Après chaque évolution, actualiser la capacité concernée,
   les preuves disponibles et le travail restant. Aligner chaque tableau et
   respecter sa largeur maximale de 134 caractères par ligne, espaces compris.

## Outils et structure retenus

Le moteur Rust valide les recettes, prépare les groupes et les entrées, pilote
les commandes natives, gère les erreurs et publie les résultats.

- Sur l’hôte : Git, curl selon le téléchargement, mmdebstrap, unshare, chroot,
  clés d’archive Debian et outils de correspondance des UID/GID si nécessaires.
- Dans le chroot : APT, dpkg-source, dpkg-buildpackage, dpkg-deb, debhelper et
  outils du backend. Lintian est installé dans la cible si explicitement demandé.
- Crates : `serde`, `toml`, `serde_json`, `rust-i18n`, `tempfile`, `sha2`,
  `rustix` et `signal-hook`. Les versions résolues sont dans `Cargo.lock`.
- Édition Rust 2024, version minimale déclarée 1.85. `ignore` reste verrouillé
  à 0.4.23 pour éviter une incompatibilité constatée avec une version ultérieure.
- Modules à noms explicites dans `src/`, adaptateurs natifs dans `src/build/`.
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

- [x] Construire directement avec `makedebpkg-rs RECETTE1 RECETTE2`.
- [x] Accepter `--output-dir` et publier dans un nouveau dossier `build-.../`.
- [x] Réserver stdout aux chemins absolus des paquets déclarés en mode build ;
  utiliser NUL avec `--print0`. Envoyer diagnostics et sorties natives sur stderr.
- [x] Conserver les paquets de debug et le manifeste dans le dossier publié,
  sans retourner leurs chemins comme propositions d’installation.
- [x] Fournir `--metadata`, `--shell-metadata` et `--candidate-row`, sans exécuter
  les debscripts. La sortie shell contient des données correctement échappées.

La sélection CLI d’un sous-ensemble des sorties déclarées reste à ajouter.
Les sources Debian peuvent déjà déclarer les binaires retenus dans `pkgname` :
les autres sorties amont nécessaires sont construites mais non publiées.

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

Les références pacscript sont inspectées et copiées sans exécution ni lecture
TOML. Leur construction comme prérequis reste refusée avant téléchargement.
L’adaptateur autonome actuel ne permet pas de mélanger les deux formats.

### Sources Git, releases et intégrité

- [x] HTTPS, branches, tags annotés, HEAD et commit exact enregistré.
- [x] `release` exclusif avec `tag` et `branch` : commit complet, version de
  release avec tag exact puis préfixe `v`, ou `latest` stable publié sur GitHub.
- [x] Cache d’objets par dépôt et fraîcheur par référence ; fetch verrouillé
  et checkout détaché indépendant, sans objets partagés modifiables.
- [x] Empreinte SHA256 obligatoire pour tag, branche ou release fixe. `skip`
  permis uniquement pour HEAD ou `latest`, sans tag ni branche. Sur ces sources
  mobiles, l’absence d’empreinte reste actuellement équivalente à `skip`.
- [x] Vérifier le contenu commité avant patches : chemins, modes, blobs,
  liens et fichiers `export-ignore`. Dates de commit et fichiers sales exclus.
  Les gitlinks contribuent leur commit, sans acquisition récursive.
- [x] Fournir `--git-sha256 DEPOT [REFERENCE]` et enregistrer le SHA256 source
  et les entrées locales dans la provenance version 3.
- [x] Appliquer les patches ordonnés avec `git apply --index`, puis recontrôler
  les chemins. Publier la préparation par renommage sans remplacement.

Seul GitHub dispose actuellement d’un adaptateur pour `latest`. Les sélecteurs
fixes utilisent Git natif. Sous-modules récursifs, Git LFS et vérification des
signatures de tags ne sont pas pris en charge.

### Backends de construction

- [x] **Git Makefile** : debhelper compat 13, make, phases natives, préfixe
  `/usr`, `DESTDIR`, dossiers distincts pour les sorties scindées, fichiers
  déclarés, conffiles et dépendances de bibliothèques détectées nativement.
- [x] **Git Cargo** : Cargo.toml et verrou exigés, acquisition préalable des
  dépendances sans privilèges, build/test/install `--release` ou `--frozen`
  selon la commande, installation des binaires sans suivi Cargo, `CI_VERSION`.
  Une seule sortie binaire est prise en charge actuellement.
- [x] **Git DKMS** : paquet `Architecture: all`, `dh-sequence-dkms`, dépendance
  DKMS, configuration et version du module, sources et fichiers déclarés.
  Aucun module compilé ou installé sur l’hôte ; une sortie par recette.
- [x] **Auto** : détecter Makefile ou Cargo uniquement sans ambiguïté.
- [x] **Sources Debian** : sources nommées via les index signés de leur suite,
  `.dsc` local ou HTTPS, SHA256 et taille de tous les composants avant extraction
  sans privilèges. Empreinte exigée pour un descripteur HTTPS direct.
- [x] Préserver le packaging Debian et ses dépendances, appliquer les adaptations
  déclarées et le suffixe `+debscriptREVISION`, respecter les architectures par
  binaire et contrôler toutes les sorties avant de filtrer celles à publier.
- [x] **Dépôts** : fabriquer un paquet de configuration sans fonction Bash de
  recette, avec clé vérifiée, deb822, préférences et métadonnées de découverte.

Les archives de paquet source ne sont pas produites. Les niveaux de compatibilité
debhelper autres que 13 et les sorties Git scindées partageant un dossier source
restent à définir. Aucun backend CMake ou Autoconf n’est encore implémenté.

### Réglages des phases Git

La section `[overrides]` suit `backup` dans le sample et contient cinq champs :

- [x] `prepare` : commandes shell, sans privilèges, dans `sourcedir`, avant la
  configuration. Aucune exécution à la lecture ni à la génération sur l’hôte.
- [x] `configure`, `build`, `test`, `install` : arguments supplémentaires aux
  commandes standard du backend, protégés littéralement, dont espaces et dollars.
- [x] `test` raccordé à Makefile et Cargo. Une liste absente ou vide conserve
  les tests standard ; elle ne les désactive pas. Le nom retenu est `test`.
- [x] Refuser les phases incompatibles plutôt que les ignorer. Makefile et
  Cargo n’ont pas de commande standard `configure` ; les arguments non vides
  sont refusés. DKMS accepte `prepare`, mais pas les arguments des autres phases.

Ces champs ne remplacent pas des fonctions shell complètes. `clean` et un
réglage explicite de désactivation des tests ne sont pas implémentés. Les
exemples du modèle ne constituent pas une demande d’ajouter tous les backends.

### systemd et scripts de maintenance

- [x] `[systemd]` pour Git Makefile, Cargo et DKMS, avec deux booléens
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
les dépendances des recettes. Son parcours réutilise des archives et index avec
la politique par défaut de 24 h, mais ne transmet pas encore les réglages TTL et
`--refresh` de la CLI. Il ne configure pas non plus les dépôts tiers comme le
worker de construction. Ces écarts doivent être corrigés avant validation commune.

### Contrôle et publication

- [x] Contrôler via dpkg-deb cible les noms, sources, versions et architectures
  des paquets déclarés et de debug, avec copie protégée sans suivi de liens.
- [x] Recontrôler les empreintes après extraction. Refuser les collisions de
  nom avec contenu différent ; dédupliquer les fichiers identiques.
- [x] Publier tous les groupes par un renommage sans remplacement après réussite
  globale ; conserver les publications précédentes après un échec.
- [x] Ajouter `--lintian` : outil natif sans privilèges dans la cible, échec sur
  les erreurs avant publication. Le contrôle natif de cette option reste à faire.

## Recettes de référence et responsabilités des dépôts

Les recettes sont dans [recipes/packages](../../../recipes/packages/).

- **Mesa** : source sid, cible trixie avec Backports, amd64/i386, patches et neuf
  sorties. Les trois prérequis libdrm, venus-protocol et wayland-protocols ont été
  portés en debscripts ; le plan les ordonne avant Mesa pour chaque architecture.
  Aucune compilation complète de Mesa n’est demandée pour valider ce parcours.
- **Xboxctl** : Git et Cargo, dépendances versionnées, patch et règle udev locale.
- **it87 et Xonedo** : Git et DKMS ; Xonedo ajoute firmwares et fichier modprobe.
- **Debstall** : Git Makefile, deux sorties avec dossiers source distincts.
- Les recettes Git existantes ont leurs empreintes ; la contrainte de version
  de la recette Debstall utilise maintenant le marqueur `debscript`.
- Les cinq recettes Backports, Fast Forward, Brave, VSCodium et NVIDIA existent
  en debscript. Les anciennes pacscripts restent disponibles pour les clients
  installés. Les catalogues et lecteurs Bash n’ont pas été raccordés au Rust.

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

- Dernière suite complète : **103 tests réussis, aucun échec, 7 ignorés**.
  Certains tests ignorés sont des auxiliaires de sous-processus ; tous ne sont
  pas des parcours natifs autonomes. Formatage et Clippy passent.
- Couverture : schéma, erreurs, relations, graphes, sources et empreintes,
  caches, publication, interruptions simulées, métadonnées et traductions.
- Les tests des phases exécutent des helpers contrôlés pour vérifier l’ordre
  et les arguments littéraux Makefile, dont `test`. Cargo vérifie la génération
  des commandes. Cela ne remplace pas un build natif de chaque recette réelle.
- Les cinq recettes de dépôts passent `--validate`. Le plan réel de Mesa
  ordonne ses prérequis en amd64 et i386 sans compiler.

### Validations natives déjà obtenues

- Petites constructions Makefile simple et scindé : exécutables, dépendances
  détectées, paquet de données et conffiles inspectés dans les `.deb`.
- Deux recettes dans un chroot partagé, puis environnement neuf au nouvel appel,
  prérequis installés dans l’ordre, absence de publication partielle sur échec,
  SIGTERM réel et libération du verrou : validés sur une étape antérieure.
- Petit Cargo, DKMS de données, source Debian locale et paquet de dépôt dans
  une même session : validés sur une étape antérieure aux derniers changements
  de caches, de regroupement et de champs déclaratifs.
- Dernier contrôle ciblé : petit paquet de données généré par le code Rust,
  construit dans un conteneur Debian temporaire. Quatre scripts présents en
  mode exécutable dans le `.deb`, marqueurs remplacés, fragments systemd insérés,
  aucune activation ni démarrage demandés, aucun script de maintenance exécuté.
  Ce contrôle ciblé ne rejoue pas le cycle complet mmdebstrap.
- Des états antérieurs ont compilé et passé leurs tests avec Rust 1.85.1.
  Le dernier état complet reste à revalider avec cette version minimale ; la
  toolchain temporaire utilisée précédemment n’est plus disponible.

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
  comme implémentées : configure, pacscript, contrôles natifs et intégration.

### 2. Validation et stabilisation du parcours debscript

- [ ] Transmettre les réglages TTL/refresh à `--check-chroots` et préciser ou
  aligner sa vérification des dépôts tiers avec le parcours de construction.
- [ ] Rejouer les petits parcours natifs sur le dernier code : backends partagés,
  prérequis, nouvelle commande, index frais/expirés/altérés, `--refresh`, échecs,
  interruptions et libération des verrous. Aucun gros build requis.
- [ ] Construire et inspecter les cinq paquets réels de dépôts, dont variantes
  NVIDIA et préférences 100. Une validation de schéma ne suffit pas.
- [ ] Exécuter `--lintian` nativement et auditer les métadonnées de licence.
- [ ] Refaire les contrôles de compilation et tests avec Rust 1.85.1, puis
  conserver ce contrôle lors des évolutions des dépendances.
- [ ] Examiner les dépendances masquées par le chroot partagé et choisir une
  stratégie de détection sans recréer ni remettre à zéro le chroot entre recettes.

### 3. Compléments du modèle debscript

- [ ] Définir les prochains backends avec une vraie phase `configure`, puis
  raccorder ses arguments. Ne pas ajouter implicitement un backend à partir
  d’un exemple de commande dans le sample.
- [ ] Définir les fichiers et règles d’installation par sortie scindée quand
  plusieurs sorties Git partagent un même dossier source.
- [ ] Ajouter la sélection CLI d’un sous-ensemble des binaires déclarés.
- [ ] Compléter la documentation des champs requis, défauts et limites par
  backend, tout en conservant le sample comme guide des valeurs possibles.
- [ ] Définir les autres niveaux de compatibilité debhelper, restrictions
  d’architecture et profils de build des relations ajoutées par une recette.
- [ ] Adapter explicitement la politique systemd des sources Debian en
  préservant les règles et scripts amont.
- [ ] Décider, selon les besoins réels, des arguments `clean` et d’une option
  de désactivation des tests ; aucune de ces propositions n’est implémentée.
- [ ] Définir politique réseau des builds/tests, isolation supplémentaire,
  mode hors ligne et éviction physique des caches.
- [ ] Étendre si nécessaire les caches Cargo aux index et dépendances Git,
  les releases aux autres hébergeurs, et définir sous-modules, LFS et signatures.

### 4. Traducteur pacscript vers le moteur commun

L’architecture retenue utilise un seul moteur de construction. Le lecteur
pacscript traduira la recette vers le modèle debscript interne et réutilisera
ses dépendances, groupes, caches et fabrication Debian.

L’adaptateur actuel reste transitoire : il délègue un appel pacscript autonome
au backend Bash batch puis utilise la publication atomique Rust. Il refuse les
appels mixtes, le multiarchitecture et plusieurs réglages propres au Rust,
notamment Lintian et les options de cache. Il n’est pas le traducteur prévu.

- [ ] Définir la représentation des métadonnées, variables et fonctions shell,
  ainsi que les constructions supportées et les erreurs pour cas non traduisibles.
- [ ] Préserver le code des fonctions `prepare()`, `build()`, `check()` et
  `package()`, leurs variables et auxiliaires ; traiter une phase `configure()`
  seulement si le format la prévoit. Exécuter ces fonctions sans privilèges
  dans le chroot, jamais lors de la lecture sur l’hôte.
- [ ] Associer `check()` à `test` et la préparation des fichiers de `package()`
  à la phase d’installation. Ne pas réduire des fonctions shell à des listes
  d’arguments ni élargir implicitement les champs publics du sample.
- [ ] Conserver l’origine pacscript et son marqueur de version dans le modèle
  commun, puis remplacer l’adaptateur batch actuel.
- [ ] Raccorder prérequis pacscript et appels mixtes aux groupes compatibles,
  avec un seul chroot par groupe et aucune seconde chaîne de construction.

### 5. Intégration future aux clients, hors portage actuel

- [ ] Raccorder les métadonnées Rust aux catalogues et transactions Debstall.
- [ ] Annoncer les dépôts d’exécution nécessaires avant installation, préparer
  leurs index temporaires et intégrer leurs paquets de configuration.
- [ ] Traiter la réactivation des conffiles supprimés ou désactivés après
  consentement, sans restauration générale des fichiers des autres paquets.
- [ ] Traiter la migration des suffixes historiques `debstall` et `pacstall`.
  Les comparaisons dpkg ont montré qu’à version amont égale le suffixe debscript
  peut être inférieur ; ne pas autoriser globalement tous les downgrades.

Les changements d’intégration initialement apportés aux clients Bash ont été
retirés. Ne pas les réintroduire pendant la stabilisation du moteur Rust.
