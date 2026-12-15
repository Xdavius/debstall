# Plan backend de makedebpkg-rs

<!-- Aligner les colonnes de chaque tableau à chaque modification.
Maximum de 134 caractères par ligne, espaces compris. -->

Ce plan fixe les règles du moteur Rust sur la branche `makedebpkg-rs`.
Le [plan historique](../../PLAN-BACKEND.md) reste disponible pour consulter
le comportement du moteur Bash et les tests existants.

## Règles du moteur

1. **Priorité aux `.debscript`.** Porter d’abord le parcours complet d’une
   recette déclarative, de sa lecture à la vérification des paquets produits.
   La compatibilité avec les `.pacscript` viendra ensuite.
2. **Versions des paquets.** La version Debian de chaque binaire produit
   par une recette `.debscript` doit contenir le marqueur `debscript`.
   Le marqueur `pacscript` est réservé aux recettes de ce format. Vérifier
   le champ `Version` du paquet, y compris pour chaque sortie d’une recette
   scindée. Le format retenu est `VERSION_AMONT-debscriptREVISION`.
3. **Dépendances minimales.** Limiter les dépendances nécessaires pour
   exécuter le moteur et celles des paquets produits. Conserver toutes les
   dépendances indispensables au fonctionnement de chaque binaire.
4. **Guide des recettes.** [sample.debscript](../../../recipes/sample.debscript) est
   la référence commune pour le développement du moteur et les mainteneurs
   de pacscripts qui portent leurs recettes. Toute évolution du format doit
   mettre à jour le modèle et les tests de validation correspondants.
5. **Implémentation en Rust.** Aucun ajout de code ni de dépendance Python
   au backend.
6. **Langue du code.** Écrire le code, les identifiants, les commentaires et
   les messages d’origine en anglais. Les messages destinés à l’utilisateur
   passent par les catalogues de traduction. Prévoir le français avec
   sélection automatique selon la locale et repli sur l’anglais.

## Outils natifs retenus

Le moteur Rust pilote les outils natifs Debian et génère les fichiers de
packaging nécessaires aux recettes `.debscript`.

- Sur l’hôte, `mmdebstrap` prépare le chroot de la suite et de
  l’architecture ciblées.
- Dans le chroot, APT résout et installe les dépendances de construction.
  `dpkg-buildpackage` et `debhelper` réalisent la construction et le
  packaging, avec les outils propres au système choisi dans la recette.
- Les outils de construction sont des dépendances de l’environnement de
  build. Ils ne deviennent des dépendances des paquets produits que si
  leur fonctionnement une fois installés l’exige.
- Rust gère la validation, les sessions partagées, les appels aux commandes,
  les erreurs et la publication des résultats. Les commandes sont lancées
  avec des arguments séparés et leur code de sortie est contrôlé.

Les crates retenues sont `serde`, `toml`, `serde_json`, `rust-i18n`,
`tempfile`, `sha2`, `rustix` et `signal-hook`. Git et curl natifs assurent
l’acquisition. Les versions résolues sont enregistrées dans `Cargo.lock`.

## Fonctionnement retenu

Les décisions suivantes encadrent le portage. Le premier parcours complet
concerne Git et Makefile ; les autres backends sont encore à raccorder.

### Entrées et responsabilités

Debstall assure la recherche, la sélection des paquets et leur installation
sur l’hôte. Le moteur reçoit les recettes locales à construire, les sorties
binaires demandées, la suite cible, l’architecture et le dossier de sortie.
Il retourne les chemins des paquets produits et un état de réussite ou d’échec.
La construction directe accepte `--output-dir` et `--print0`. La sortie
standard contient uniquement les chemins absolus des paquets publiés,
séparés par NUL avec `--print0`. Les diagnostics passent sur stderr.
La sélection d’un sous-ensemble des binaires d’une recette reste à ajouter.

La commande accepte directement un ou plusieurs chemins de fichiers
`.debscript`. Tous les fichiers transmis participent à une même session
de construction. Les recettes compatibles partagent le chroot et les
téléchargements pour éviter de les répéter à chaque recette.

Une recette peut produire plusieurs paquets. Le moteur distingue les
paquets à construire, ceux nécessaires aux autres constructions et ceux
que Debstall devra proposer à l’installation.

### Déroulement d’une demande

1. **Lire et valider les recettes.** Interpréter les champs du modèle sans
   exécuter le debscript. Vérifier les types, les combinaisons de champs,
   les chemins et les sorties demandées. Signaler les erreurs avec le nom
   de la recette et du champ concerné.
2. **Préparer le programme de construction.** Déterminer les sources,
   les systèmes de construction, les dépendances entre recettes et les
   groupes compatibles pour partager un chroot. Détecter les cycles entre
   recettes avant de lancer les constructions.
3. **Créer les environnements.** Préparer avec mmdebstrap un chroot par
   groupe compatible. Au minimum, distinguer la suite, l’architecture et
   la configuration des dépôts, dont les Backports. Conserver ce chroot
   pour les constructions successives du groupe.
4. **Récupérer les sources.** Télécharger le paquet source Debian et ses
   composants, ou récupérer la référence Git. Enregistrer la version source
   exacte ou le commit résolu et vérifier les contrôles d’intégrité
   disponibles. Préparer un dossier de travail propre à chaque recette,
   puis appliquer ses patches.
5. **Préparer le packaging et les dépendances.** Pour un paquet source
   Debian, conserver son packaging et définir les adaptations nécessaires
   à la recette. Pour des sources Git, générer le packaging Debian depuis
   le debscript et le système de construction. Faire résoudre par APT les
   dépendances déclarées et celles nécessaires au backend.
6. **Construire et tester.** Exécuter les outils de construction dans le
   chroot avec un utilisateur sans privilèges. Compiler, lancer les tests
   prévus et installer les fichiers dans un dossier de préparation du
   paquet. Chaque recette possède ses dossiers et ses journaux.
7. **Produire et contrôler les paquets.** Utiliser les outils Debian pour
   générer les dépendances détectables et fabriquer les `.deb`. Vérifier
   les noms, versions avec marqueur `debscript`, architectures et sorties
   attendues. Respecter les métadonnées propres à chaque paquet scindé.
8. **Rendre les résultats disponibles.** Mettre les paquets nécessaires
   aux constructions suivantes à disposition d’APT dans le chroot partagé.
   Publier les résultats vérifiés dans le dossier de sortie et retourner
   leurs chemins à Debstall.
9. **Terminer la session.** Libérer les processus, montages et verrous.
   Conserver les journaux permettant d’identifier la recette, l’étape et
   la commande ayant échoué.

### Partage du chroot et des téléchargements

Chaque appel du moteur crée un nouveau chroot par groupe de recettes
compatibles. Toutes les recettes du groupe, y compris les pacscripts lors
de leur prise en charge, sont construites successivement dans ce même
chroot. Il n’est ni recréé ni remis à zéro entre les recettes. Le cache
de paquets APT est partagé pendant toute la demande. Les dépendances déjà téléchargées sont
réutilisées. Les dossiers de sources, de préparation des paquets et de
sortie restent propres à chaque recette.

Le partage ne doit pas masquer une dépendance manquante grâce aux outils
installés pour une recette précédente. La stratégie de vérification des dépendances déclarées reste à choisir,
sans remettre le chroot à zéro entre les constructions.

### Conservation et fraîcheur des caches

Les caches sont conservés entre les commandes. Leur durée de validité par
défaut est de 24 heures. Ce délai borne la réutilisation des informations
qui peuvent changer, sans garantir une mise à jour immédiate de l’amont.

- Après expiration, rafraîchir les index APT et vérifier les références
  Git mobiles avant de résoudre les versions et les dépendances.
- Compter le délai depuis le dernier rafraîchissement réussi. Une lecture
  du cache ne prolonge pas sa validité.
- Réutiliser les fichiers correspondant à une version ou un contenu précis
  si leur intégrité correspond aux informations attendues. Un paquet APT,
  une archive ou une crate vérifiés peuvent ainsi éviter un téléchargement
  même après le rafraîchissement des métadonnées.
- Si le rafraîchissement échoue, signaler l’échec sans considérer le cache
  expiré comme à jour. Le fonctionnement hors ligne reste à définir.

La suppression physique des fichiers anciens est distincte de la validité
des métadonnées. Sa politique reste à définir, ainsi que les options pour
modifier le délai, forcer un rafraîchissement ou vider les caches.
Le chroot est supprimé à la fin de l’appel. L’appel suivant en crée un
nouveau en réutilisant les caches conservés selon leur validité.

### Points restant à définir

- Définir le comportement de `buildsystem = "auto"` et les paramètres
  nécessaires à Makefile, dont la prise en charge de `DESTDIR`.
- Préciser les adaptations autorisées au packaging Debian existant et
  la répartition des fichiers entre plusieurs paquets générés depuis Git.
- Définir la politique réseau pendant la compilation et les tests,
  notamment pour préparer les dépendances Cargo avant un build hors ligne.
- Définir la conservation durable des journaux, aujourd’hui envoyés sur stderr.
- Renforcer l’isolation au-delà du chroot. Les constructions sont déjà exécutées
  sous un UID distinct sans privilèges pour chaque recette.

## Audit des recettes et décisions de fonctionnement

Audit des fichiers locaux effectué le 15 décembre 2026. Les comportements
ci-dessous ont été retenus à partir des cas existants. Leur présence dans
une recette ne prouve pas leur prise en charge complète par le moteur Bash.

### Cas concrets à couvrir

- `mesa` reconstruit un paquet source de sid pour trixie, avec Backports,
  patches et neuf sorties binaires demandées en amd64 et i386. La suite
  des sources et la suite de construction sont deux informations distinctes.
  Ses dépendances locales sont encore des pacscripts et devront être portées
  pour permettre un parcours entièrement debscript.
- `xboxctl` utilise un tag Git, Cargo, des dépendances de construction
  versionnées, un patch et un fichier udev local. Il fournit un cas pour
  la préparation des dépendances Cargo et la détection des dépendances runtime.
- `it87-dkms` et `xonedo-dkms` utilisent une branche Git et ciblent plusieurs
  suites avec `target = "all"`. Xonedo ajoute des firmwares et un fichier
  modprobe. DKMS compile les modules sur la machine destinataire et reste
  donc une dépendance d’exécution légitime du paquet produit.
- `debstall` décrit deux paquets depuis un même tag Git, avec Makefile
  et un `sourcedir` différent par paquet. Le parseur Bash actuel n’accepte
  que `cargo` et `auto` pour `buildsystem`. Ce cas Makefile scindé reste
  à implémenter. La recette contient aussi une contrainte de version avec
  `pacstall1`, à réexaminer lors du changement de versionnement.

Les recettes de référence sont dans [recipes/packages](../../../recipes/packages/).

### Valeurs par défaut retenues

- `source` et le mode de récupération déterminent les champs requis.
  Une source Debian nommée exige `from`. Un `.dsc` identifie directement
  le paquet source. Une source Git utilise une branche ou un tag exclusifs.
- `target` décrit l’environnement de construction. `target = "all"`
  signifie que la recette ne fixe pas une suite particulière. Il ne faut
  pas confondre ce champ avec `arch = ["all"]`, qui décrit un paquet
  indépendant de l’architecture.
- Une option de commande précise une valeur absente ou sélectionne une
  valeur autorisée par la recette. En cas de contradiction, expliquer
  le conflit avant la construction. Le mécanisme de dérogation reste ouvert.
- En l’absence de cible, prendre la configuration du moteur, puis la suite
  Debian de l’hôte si elle est identifiable. Sinon demander une cible.
  En l’absence d’architecture, utiliser l’architecture Debian native.
- Une liste d’architectures dans une recette décrit les cibles possibles.
  Le build multiarchitecture est explicite et crée un groupe par cible.
- `sourcedir` vaut `.` si absent. Les listes de patches, de fichiers et
  de dépendances supplémentaires sont vides si absentes. Une liste absente
  ne supprime pas les dépendances du packaging Debian amont.
- Les Backports ne sont activés dans le chroot que si la recette ou une
  option explicite les demande. Les dépôts de l’hôte ne sont pas copiés
  implicitement dans l’environnement de construction.
- Pour des sources Git, `auto` identifie un système pris en charge. Si
  plusieurs systèmes sont plausibles, demander un choix explicite plutôt
  que lancer une construction ambiguë. La liste des détections reste à fixer.

Ces règles sont validées comme base de fonctionnement et restent évolutives.
Leur implémentation doit être vérifiée sur les recettes de référence.

### Conversion des recettes de dépôts

La conversion des cinq recettes `-repo` en `.debscript` fait partie du
périmètre du moteur déclaratif. Elle nécessite un mode de packaging dédié
aux dépôts, sans exécution de fonctions Bash de recette.

- `brave-repo` déclare une suite stable, une clé et un paquet proposé.
- `vscodium-repo` propose deux paquets et plusieurs architectures.
- `debian-backports-repo` configure trixie-backports sans liste de logiciels.
- `debian-fastforward-repo` déclare quatre suites et quatre composants,
  avec un fichier de préférences de priorité 100 et des conffiles.
- `nvidia-repo` sélectionne une URL et une clé différentes pour Debian 12
  et Debian 13. Il utilise un dépôt à chemin exact, sans composants,
  et déclare des conflits et un remplacement de paquet.

Le modèle actuel ne décrit pas les champs de dépôt. Définir leur syntaxe
avant conversion, en couvrant les URL, suites, composants, architectures
APT, clés, empreintes ou sommes attendues, préférences et paquets proposés.
Les variantes par suite doivent remplacer le `case` Bash de NVIDIA.
Distinguer les architectures autorisées par le dépôt de l’architecture
éventuellement `all` du paquet qui ne contient que sa configuration.
La liste des paquets proposés sert à l’interface de sélection et ne devient
pas une liste de dépendances du paquet `-repo`.

### Responsabilités pour l’activation des dépôts

1. Le moteur fabrique le paquet `-repo` avec sa clé, son fichier deb822
   `.sources`, ses préférences éventuelles et les métadonnées destinées
   à Debstall. Construire ce paquet ne modifie aucun dépôt sur l’hôte.
2. Avant l’installation des paquets demandés, Debstall vérifie les dépôts
   nécessaires sur l’hôte. Si un dépôt requis est absent ou désactivé,
   Debstall annonce le besoin de son activation et l’intègre à la
   transaction présentée à l’utilisateur. Le moteur fournit les informations
   nécessaires pour identifier ce besoin, y compris pour les dépendances
   d’exécution des paquets construits. Un dépôt utilisé uniquement pour
   construire ne déclenche pas une activation sur l’hôte.

   Debstall peut consulter le dépôt dans un espace APT temporaire pour
   présenter les versions et préparer la transaction. Ce mécanisme existe
   déjà dans `apps/debstall/scripts/apt-repo.sh`.
3. L’installation demandée du paquet `-repo` par Debstall ou APT place
   la configuration dans les chemins système et rend le dépôt utilisable
   par APT. Debstall présente cette conséquence avant la transaction et
   assure le rafraîchissement nécessaire pour ses opérations suivantes.
   Le paquet de configuration n’exécute pas de transaction APT imbriquée.
4. Un dépôt tiers nécessaire à une construction est déclaré pour le chroot.
   Son usage dans le chroot n’active pas ce dépôt sur l’hôte. Sa configuration
   fait partie des critères de partage du chroot entre recettes.
5. La désactivation d’un dépôt et le retrait des logiciels qui en proviennent
   sont deux opérations distinctes. Définir dans Debstall le traitement des
   conffiles conservés par `remove`, la désactivation explicite et la purge.

Chaque source utilise une clé limitée au dépôt par `Signed-By`. Conserver
la préférence 100 de Fast Forward. Les Backports ont normalement cette
priorité via leurs métadonnées APT. Évaluer les autres priorités dépôt par
dépôt et présenter l’effet de leur activation sur les versions candidates.
La priorité 100 ne constitue pas un blocage absolu des installations.

Références des règles APT utilisées

- [Configuration des sources et Signed-By](https://manpages.debian.org/trixie/apt/sources.list.5.en.html)
- [Préférences et priorités APT](https://manpages.debian.org/trixie/apt/apt_preferences.5.en.html)

### Ordre de travail retenu

- [x] Valider les valeurs par défaut et la distinction source/cible/architecture.
- [ ] Définir le mode dépôt dans le format debscript, puis compléter le modèle.
- [ ] Porter Backports et Fast Forward, puis Brave, VSCodium et NVIDIA.
- [ ] Utiliser les paquets de configuration comme tests de packaging.
- [ ] Couvrir Makefile simple, Makefile scindé, Cargo et DKMS.
- [ ] Porter les dépendances locales de Mesa, puis valider son programme
  de construction sans imposer une compilation complète de Mesa.

## Choix à évaluer

- Définir les outils ajoutés automatiquement par le moteur et ceux que
  le mainteneur doit déclarer dans `makedepends`. Déterminer leur traduction
  en `Build-Depends` et la base minimale nécessaire sur l’hôte.
- Vérifier que les outils de construction ne se retrouvent dans `Depends`
  que si le paquet installé en a réellement besoin. Évaluer la détection
  des bibliothèques nécessaires avec `dpkg-shlibdeps`.
- Définir comment intégrer `debscript` à la révision en conservant l’ordre
  des mises à jour. Tester avec `dpkg --compare-versions` les versions Git,
  les révisions Debian existantes et la transition depuis `-debstall1`.

## Premières étapes

- [x] Créer la branche et la structure de [makedebpkg-rs](./).
- [x] Ajouter `makefile` aux choix de `buildsystem` dans le modèle.
- [ ] Distinguer dans le guide les champs obligatoires, les valeurs par
  défaut et les options propres à chaque système de construction.
- [x] Porter la lecture typée et les premiers contrôles des `.debscript`
  dans `debscript.rs`, avec `--validate` acceptant plusieurs fichiers.
- [ ] Compléter la validation sémantique des dépendances, versions, références
  Git, métadonnées et fichiers locaux avant de lancer les constructions.
  Tester des recettes valides et des erreurs avec le nom du champ concerné.
- [x] Construire une petite recette avec `buildsystem = "makefile"` dans
  un chroot. Vérifier le répertoire de travail, la compilation et
  l’installation dans un répertoire temporaire via `DESTDIR`.
- [x] Contrôler la version, les dépendances et le contenu du premier `.deb`
  avec `dpkg-deb` avant de généraliser aux autres systèmes de construction.

## Avancement du moteur Rust

- [x] Lire les cinq familles de debscripts existantes avec des types Rust.
- [x] Ajouter les contrôles de cibles, révisions et premières règles de version,
  métadonnées sur une ligne, architectures génériques et binaires Cargo.
- [x] Préparer les groupes via `--plan`, selon suite, architecture et Backports.
- [x] Refuser les conflits entre options et recettes, les recettes répétées
  et les sorties binaires concurrentes dans un même environnement.
- [x] Tester les erreurs et groupes compatibles sans réseau ni chroot.
- [ ] Compléter la grammaire des relations de dépendances et des versions,
  les références Git et la résolution sûre des fichiers locaux.
- [x] Charger la configuration utilisateur du moteur selon XDG, ou via
  `--config`, et définir la priorité des options et valeurs par défaut.
- [x] Résoudre les dépendances locales `.debscript`, ordonner le graphe et
  refuser les cycles avant tout bootstrap.
- [ ] Ajouter les dépôts tiers aux critères de regroupement.
- [x] Exécuter le plan Git Makefile avec mmdebstrap, APT et dpkg-buildpackage.
- [ ] Étendre l’exécution aux backends Debian source, Cargo et DKMS.

Le mode `--plan` respecte l’ordre d’entrée sauf lorsqu’un prérequis doit
être construit avant son consommateur. Les prérequis historiques pacscript
restent signalés sans exécution ; la construction directe les refuse.
`--plan` ne crée aucun chroot et ne télécharge rien.

## Langue et traduction

- [x] Passer les messages du moteur aux catalogues anglais et français.
- [x] Intégrer `rust-i18n` 3.1 avec les traductions embarquées dans le binaire,
  sans gettext ni service de traduction à l’exécution. La branche 4.2 a été
  écartée pour préserver Rust 1.85, car une dépendance exige Rust 1.89.
- [x] Sélectionner la langue selon la première valeur non vide de `LC_ALL`,
  `LC_MESSAGES`, puis `LANG`. Les variantes françaises utilisent `fr`,
  les autres locales utilisent `en`, notamment `C` et `POSIX`.
- [x] Tester les deux langues, la priorité des locales et la cohérence des
  clés et paramètres entre les catalogues.

Les traductions françaises sont fournies dans `locales/fr.toml`. Leur
sélection est automatique. L’ajout d’un message exige sa version anglaise
et sa traduction française. Les diagnostics provenant des bibliothèques,
du système et des outils externes peuvent garder leur langue d’origine.

### Relations de dépendances et fichiers locaux

- [x] Lire les relations compactes et Debian, avec alternatives, opérateurs
  et qualifications d’architecture. Produire leur forme Debian normalisée.
- [x] Vérifier les règles propres aux champs de relations, notamment
  l’égalité pour `provides`, ainsi que les dépendances des paquets scindés.
- [x] Vérifier la syntaxe des versions, avec epoch et révision Debian.
- [x] Résoudre les patches, fichiers locaux, prérequis historiques et `.dsc`
  locaux dans le dossier de recette. Refuser les fichiers absents,
  les dossiers et les liens résolus à l’extérieur de ce dossier.
- [x] Intégrer ces contrôles locaux dans `--validate` et `--plan`.
- [x] Vérifier les cinq recettes réelles et ajouter des tests de relations,
  fichiers manquants, chemins et liens symboliques.

Ces contrôles n’exécutent pas les prérequis pacscript et ne téléchargent
aucune source. La copie devra refaire les contrôles pour éviter le
remplacement d’un fichier entre inspection et utilisation. La vérification
des composants et sommes des `.dsc` reste à implémenter.

La grammaire des relations des recettes couvre les exemples du modèle.
Les listes de restrictions d’architecture et les profils de build restent
hors de cette grammaire initiale. Les expressions du packaging Debian amont
seront traitées par les outils Debian. La résolution APT, la comparaison des
versions et la disponibilité des paquets ne sont pas encore implémentées.

### Configuration et validité des caches

- [x] Charger un fichier TOML utilisateur dans le répertoire XDG de
  configuration, avec repli sur `$HOME/.config`, ou un fichier `--config`.
- [x] Valider les champs et conserver les options explicites prioritaires,
  avec contrôle de compatibilité des cibles fixées par les recettes.
- [x] Choisir le cache utilisateur selon XDG, avec repli sur `$HOME/.cache`,
  et permettre `--cache-dir` et `--cache-ttl-hours`.
- [x] Implémenter les dates de dernier rafraîchissement réussi, publiées
  atomiquement. Expirer à 24 h par défaut sans renouvellement à la lecture.
- [x] Traiter les dates futures ou invalides comme non fiables, permettre
  une validité nulle et un rafraîchissement forcé via `--refresh`.
- [x] Préserver la date précédente si une opération de rafraîchissement échoue.
- [x] Afficher les réglages dans `--plan` sans créer de cache ni de chroot.
- [x] Raccorder cette API de fraîcheur aux références Git via le module sources.
- [ ] Raccorder cette API de fraîcheur aux index APT.
- [ ] Définir les clés incluant tous les dépôts et paramètres de la cible,
  les verrous entre processus et la publication des données téléchargées.
- [ ] Vérifier l’intégrité des fichiers conservés avant réutilisation.

Le cache conserve les objets Git, leurs références et les archives APT.
La fraîcheur Git est raccordée ; les index APT sont encore rafraîchis à
chaque bootstrap et leur conservation avec TTL reste à implémenter.

### Vérification native des chroots

- [x] Ajouter `--check-chroots`, mode explicite qui crée des environnements
  Debian minimaux et ne construit aucune recette.
- [x] Exécuter un seul processus mmdebstrap par groupe compatible en mode
  `unshare`, avec les vérifications successives dans le même chroot.
- [x] Utiliser le format `null` pour que mmdebstrap supprime son chroot
  temporaire à la fin de chaque session et en recrée un à l’appel suivant.
- [x] Synchroniser les archives APT conservées entre les sessions, avec
  séparation par suite, architecture et activation des Backports.
- [x] Sérialiser les écritures dans un même cache par `flock` natif.
- [x] Propager les échecs des outils, sans exécuter les recettes ni modifier
  les dépôts de l’hôte pendant ces vérifications.
- [x] Vérifier le moteur sous Rust 1.85.1 dans un conteneur Debian temporaire.
  Verrouiller `ignore` à 0.4.23 après incompatibilité constatée avec 0.4.30.
- [x] Tester réellement deux sessions minimales successives avec deux
  vérifications par session et conservation des archives APT.
- [x] Raccorder les compilations Git Makefile aux opérations de la session.
- [x] Ajouter la gestion des signaux, les annulations et les tests
  d’interruption avant de considérer le cycle de vie complet.
- [x] Vérifier le parcours complet avec un utilisateur non privilégié
  et ses plages subuid/subgid, dans un conteneur temporaire avec namespaces
  et projet monté en lecture seule.

Ce mode rafraîchit les index à chaque bootstrap. Le cache des index avec
validité de 24 h reste à raccorder. La conservation des archives après
échec et les dépôts tiers restent à implémenter. Aucun gros build n’est
nécessaire pour ces vérifications.

Validation complémentaire effectuée avec un groupe de deux recettes,
Backports activés et un chemin de cache contenant des espaces et une
apostrophe. Le bootstrap, les deux vérifications et le nettoyage ont réussi.
Les trois chroots minimaux testés n’ont construit aucune recette.

### Acquisition des sources Git

- [x] Ajouter une API native Git pour les branches, tags et HEAD, avec retour
  du commit exact et de la référence source. Préserver les tags annotés.
- [x] Mutualiser les objets par dépôt et suivre la fraîcheur séparément
  pour chaque référence, avec la politique de 24 h et le forçage existants.
- [x] Verrouiller le dépôt durant le rafraîchissement et la préparation.
- [x] Préparer un checkout détaché et indépendant par recette, sans lien
  vers les objets du cache ni écrasement d’une destination existante.
- [x] Refuser une publication concurrente sur la même destination et ne pas
  renouveler les métadonnées après un fetch en échec.
- [x] Ignorer les variables Git héritées, désactiver les hooks et les
  récupérations implicites de sous-modules dans les commandes du moteur.
- [x] Résoudre le sous-dossier source après checkout, avec contrôle des liens.
- [x] Tester ces mécanismes sur de petits dépôts Git locaux, sans réseau.
- [x] Raccorder l’acquisition au parcours de construction. Les sources et le
  packaging sont préparés sur l’hôte sans exécuter les Makefiles ; seules les
  commandes de construction s’exécutent dans le chroot, sans privilèges.
- [x] Préparer les patches et fichiers locaux pour chaque checkout via la recette.
- [ ] Définir la prise en charge des sous-modules, Git LFS et signatures de tags.

L’API utilise `sha2` pour les identités de cache, `rustix` pour les verrous
et la publication sans remplacement, et `tempfile` pour la préparation
provisoire. Ces crates sont intégrées à la compilation. L’acquisition est
exposée par la construction directe et ne s’exécute pas durant `--plan` ou
`--check-chroots`. Les tests utilisent un transport local explicite, tandis
que les recettes Git continuent à exiger HTTPS.

Validation du module Git effectuée sous Rust 1.85.1 dans un conteneur Debian
sans capacités supplémentaires, projet en lecture seule. La suite comprend
56 tests automatisés réussis. Le test natif mmdebstrap, exécuté à l’étape
précédente, reste exclu de la suite ordinaire. Le transport HTTPS devra
également être vérifié lors du raccordement au worker de construction.

### Préparation des recettes Git et patches

- [x] Ajouter `GitSource::prepare_recipe` pour préparer ensemble la recette,
  ses entrées locales et ses sources, sans compilation.
- [x] Copier les entrées dans un dossier privé, en rouvrant les chemins
  par des descripteurs de dossiers sans suivre des liens de remplacement.
- [x] Enregistrer les empreintes SHA-256 des fichiers réellement copiés,
  de la recette et le commit source dans un fichier de provenance versionné.
- [x] Appliquer les patches dans l’ordre avec `git apply --index`, avec
  vérification préalable et conservation des protections de chemins natives.
- [x] Contrôler après patch les sous-dossiers de travail et les fichiers
  issus du dépôt, y compris les définitions de paquets scindés.
- [x] Publier l’ensemble par renommage sans remplacement seulement après
  réussite. En cas d’échec, supprimer la préparation provisoire.
- [x] Tester les patches successifs, les fichiers binaires, les échecs,
  les tentatives de traversée et les liens vers l’extérieur.
- [x] Raccorder ces dossiers préparés au worker et au packaging Makefile.
- [ ] Ajouter l’acquisition et la préparation des sources Debian `.dsc`.

Le dossier préparé contient `recipe.debscript`, `provenance.toml`, `inputs/`
et `source/`. Les fichiers locaux sont copiés sans installation sur l’hôte.
Les prérequis historiques sont copiés sans exécution ni résolution récursive.
Les nouveaux champs `build_recipes` et `runtime_recipes` sont résolus par le plan.
Le format interne de provenance reste évolutif. Le support d’écriture TOML
est activé explicitement pour produire ces métadonnées.

Validation de cette étape effectuée avec 63 tests réussis sous Rust 1.85.1,
ainsi que Clippy sur la toolchain locale. La toolchain minimale est mise
en cache isolément dans `/tmp/debstall-rs-rustup` pour éviter de répéter
son téléchargement. La toolchain habituelle reste inchangée.

### Premier backend Makefile

- [x] Générer les métadonnées et règles Debian depuis une recette Git
  Makefile, avec `debhelper-compat (= 13)` et `make` en dépendances de build.
- [x] Utiliser les phases natives debhelper pour compiler, tester et installer
  sous `DESTDIR`, avec préfixe `/usr`.
- [x] Prendre en charge plusieurs paquets avec des dossiers source distincts,
  des descriptions propres et des dépendances de paquet supplémentaires.
- [x] Produire les versions `VERSION_AMONT-debscriptREVISION`, avec révision 1
  par défaut. Utiliser un tag numérique ou une version Git si `pkgver` manque.
- [x] Éviter les doublons de conffiles dans `/etc`, préserver les déclarations
  explicites ailleurs et les permissions des fichiers locaux exécutables.
- [x] Recontrôler l’intégrité des copies locales avant leur packaging.
- [x] Enregistrer les modes d’origine dans la version 2 du format de provenance.
- [x] Exécuter `dpkg-buildpackage` sans privilèges et contrôler les noms,
  sources, versions et architectures des `.deb` déclarés et de debug.
- [x] Construire réellement un programme C minuscule et un paquet de données
  sous `nobody`, dans un conteneur Debian 13 sans capacités supplémentaires.
- [x] Extraire les paquets et vérifier le binaire, ses dépendances et ses
  conffiles. Corriger les avertissements de dépendances vides et de doublons.
- [x] Raccorder ce backend au worker et à la commande de construction.
- [x] Résoudre et installer les dépendances APT dans la session avant le build.
- [ ] Définir les fichiers ajoutés et règles d’installation propres aux sorties
  scindées qui partagent un même dossier source.
- [ ] Définir la résolution de compatibilité debhelper pour d’autres niveaux.
- [ ] Auditer les métadonnées de licence et ajouter les contrôles Lintian.

Les API de génération et de build sont raccordées à la CLI pour Git Makefile.
Les archives source ne sont pas générées à cette étape.
Les comparaisons natives dpkg confirment qu’à version amont égale, le nouveau
suffixe peut être inférieur aux anciens `debstall` et `pacstall`. Leur
migration doit donc être traitée explicitement dans le parcours d’installation.

Validation de cette étape effectuée avec 71 tests automatisés réussis sous
Rust 1.85.1 et Clippy sur la toolchain locale. Le test natif supplémentaire
sous Debian 13 a construit deux paquets déclarés et un paquet de debug,
avec un seul job de compilation. Les dépendances du binaire ont été
contrôlées, ainsi que l’absence de dépendance libc inutile dans le paquet
de données. Le journal final ne contient aucun avertissement.
Les journaux sont conservés dans `/tmp/debstall-rs-packaging.NRZrnZ6L`.
Les conteneurs et images créés uniquement pour ce test ont été supprimés.

### Releases Git et empreintes des sources

- [x] Ajouter `release` et `sha256` au modèle sans supprimer les champs existants.
- [x] Définir `release` comme sélecteur Git exclusif avec `tag` et `branch`.
  Accepter un commit complet ou une version correspondant à un tag exact,
  avec essai du préfixe `v` si nécessaire.
- [x] Résoudre `latest` via la dernière release stable publiée de GitHub,
  avec cache de 24 h et forçage. Conserver le tag et le commit réellement utilisés.
- [x] Utiliser le tag résolu pour la version Debian si `pkgver` est absent.
- [x] Exiger une empreinte de 64 chiffres hexadécimaux pour les références
  Git avec tag, branche ou release fixe.
- [x] Réserver `skip` à Git HEAD ou `release = "latest"`, sans tag ni branche,
  conformément à la règle validée ensemble. Sur ces sélecteurs flottants,
  l’absence d’empreinte reste actuellement équivalente à `skip`.
- [x] Vérifier les sources Git avant les patches et refuser la publication
  de la recette préparée en cas d’écart.
- [x] Fournir `--git-sha256 DEPOT [COMMIT_OU_REF]` pour les mainteneurs.
- [x] Couvrir les chemins, modes, fichiers suivis et cibles de liens dans
  l’empreinte Git. Inclure les fichiers marqués `export-ignore`.
- [x] Vérifier une empreinte fournie pour un `.dsc` local à son chargement.
- [x] Enregistrer le SHA-256 source dans la version 3 de la provenance.
- [x] Tester les releases, les commits complets, le cache et le forçage,
  les empreintes incorrectes et un parcours GitHub/HTTPS réel sans compilation.
- [ ] Ajouter les adaptateurs de releases pour les autres hébergeurs Git.
- [ ] Raccorder la vérification aux téléchargements Debian distants et aux
  sommes de leurs composants lors de l’implémentation de ce backend.
- [ ] Migrer les recettes Git existantes avec leurs empreintes au moment
  du passage au moteur Rust. Le moteur Bash historique reste inchangé.

Le calcul Git porte sur un encodage versionné du contenu commité avant
patches. La commande dédiée calcule la valeur à placer dans le champ.
Les dates de commit et les modifications locales non commitées sont exclues.
Les sous-modules ne sont pas téléchargés, seuls leurs identifiants sont
pris en compte. Les sélecteurs fixes fonctionnent avec Git natif, tandis
que `latest` cible actuellement les dépôts GitHub publics.

Le code des releases et celui des empreintes sont séparés dans `releases.rs`
et `checksums.rs`. Le modèle conserve son format de liste des valeurs
possibles, sans commentaires ajoutés. La lecture JSON des releases utilise
la crate `serde_json`.

Validation effectuée avec 82 tests ordinaires réussis sous Rust 1.85.1,
ainsi que Clippy sur la toolchain locale. Un test supplémentaire a résolu
la release GitHub de Xboxctl, récupéré ses sources par HTTPS et calculé
leur empreinte sous Rust 1.85.1, sans aucune compilation du projet récupéré.
Les journaux sont conservés dans `/tmp/debstall-release-msrv.log` et
`/tmp/debstall-release-https-msrv.log`.

### Parcours complet Git Makefile : étapes 1, 2 et 3

- [x] Construire directement avec `makedebpkg-rs RECETTE1 RECETTE2`.
- [x] Préparer les sources et le packaging sans exécuter les Makefiles sur
  l’hôte ; refuser une recette modifiée depuis la planification.
- [x] Piloter le groupe dans un seul processus mmdebstrap, avec APT et les
  commandes Debian exécutés dans le chroot cible.
- [x] Garder le worker de contrôle Rust à l’extérieur du chroot pour éviter
  de dépendre de sa libc et de son chargeur ELF. La compilation utilise
  les outils du chroot et un UID distinct sans privilèges par recette.
- [x] Transférer l’exécutable de contrôle et son manifeste par les hooks
  de copie de mmdebstrap, sans ouvrir les dossiers privés de l’utilisateur.
- [x] Ajouter `build_recipes` et `runtime_recipes` au modèle et au guide.
  Résoudre les chemins relatifs contenus dans l’arbre de la recette,
  ordonner les prérequis, mutualiser les doublons et refuser les cycles.
- [x] Exiger la même suite, architecture et politique Backports pour les
  prérequis locaux ; refuser une dépendance répartie entre groupes.
- [x] Installer les binaires des prérequis par APT avant leur consommateur.
  Ajouter leurs noms à `Build-Depends` pour `build_recipes`, ou à `Depends`
  pour `runtime_recipes`. Les contraintes de version restent exprimables
  dans `makedepends` et `depends`.
- [x] Arrêter l’appel au premier échec sans publier de résultat partiel.
- [x] Transmettre SIGINT et SIGTERM aux groupes de processus natifs, attendre
  leur terminaison et laisser mmdebstrap nettoyer son environnement.
- [x] Isoler chaque build dans un espace de noms PID dont la terminaison
  arrête ses descendants, sans toucher aux autres sessions. Copier les
  artefacts via des descripteurs sans suivi de liens, puis contrôler leurs
  métadonnées avec le dpkg-deb cible dans un dossier protégé.
- [x] Vérifier les empreintes après extraction. Refuser les collisions de
  noms avec contenus différents et dédupliquer les fichiers identiques.
- [x] Publier tous les groupes en une opération de renommage sans remplacement
  sous `--output-dir/build-.../`, avec manifeste et paquets de debug conservés.
- [x] Retourner les chemins absolus des paquets déclarés, prérequis compris,
  en sortie standard. `--print0` utilise NUL ; les paquets de debug restent
  dans le dossier publié et le manifeste, sans être proposés à l’installation.
- [x] Envoyer les diagnostics et sorties des outils sur stderr pour garder
  le résultat machine exploitable par Debstall.
- [ ] Ajouter la sélection des binaires demandés et les journaux persistants.
- [ ] Auditer les dépendances masquées par le partage du chroot, définir
  la politique réseau et renforcer l’isolation des sources construites.

Les prérequis `.pacscript` historiques sont refusés à la construction,
sans tentative d’exécution. Les backends Debian `.dsc`, Cargo, DKMS et les
recettes de dépôts restent à implémenter. Les archives APT sont conservées
après succès ; leur récupération après échec et le TTL des index restent ouverts.

Validation : 87 tests ordinaires réussis sous Rust 1.85.1, formatage et
Clippy sans avertissements. Le test natif Debian 13 est lancé par un
utilisateur non privilégié disposant de 65 536 subuid/subgid. Il vérifie
deux petites recettes dans le même chroot, leur ordre et l’installation
du prérequis, puis un second appel CLI avec sortie NUL et environnement
neuf. Un échec volontaire conserve les publications précédentes sans
en ajouter. Une interruption SIGTERM réelle vérifie ensuite la suppression
du chroot et la libération du verrou de cache. Aucun gros build n’est lancé.

Les journaux sont conservés dans `/tmp/debstall-engine-msrv.log`,
`/tmp/debstall-engine-builder.log` et `/tmp/debstall-engine-native-v4.log`.
Les conteneurs et images créés uniquement pour ces vérifications sont supprimés.
