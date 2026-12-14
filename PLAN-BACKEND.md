# Plan du backend Debstall

Debstall s’organise autour de deux commandes Bash. `debstall` gère les
catalogues, les choix utilisateur et les transactions de la machine.
`makedebpkg` prépare les sources et produit les `.deb`. APT résout les
transactions et dpkg fournit l’état installé. Cette architecture permet de
continuer à administrer les paquets directement avec les outils Debian.

La prochaine étape est de faire converger la recherche et la sélection des
candidats APT et des recettes. PackageKit vient en dernier, après la
validation de ces parcours en ligne de commande. Les détails de l’extraction
du moteur et de ses essais sont dans le [plan du rework](rework.md).

## 1. Séparation, installation et suivi

- [x] Séparer les deux applications. Debstall appelle `makedebpkg` comme
  une commande et lit les chemins des artefacts annoncés par `--print0`.
  La construction passe par un chroot Debian par défaut. Les recettes
  `clean_build=false` utilisent le constructeur sur la machine. [Constructeur](apps/makedebpkg/bin/makedebpkg)
- [x] Donner un Makefile à chaque application et utiliser les deux depuis
  `install.sh`. Construire les paquets distincts `makedebpkg` et
  `debstall`. La recette du catalogue déclare le moteur comme dépendance
  de la CLI. Le tag `v7.4.0` et les branches du rework client et catalogue
  ont été poussés sur GitHub. [Distribution](rework.md#5-distribuer-les-deux-commandes)
- [x] Installer les artefacts de `-I` via APT après simulation et vérifier
  le résultat dans dpkg. Avec `-IB`, exporter les `.deb` avec leurs champs
  de suivi. Tester l’accès de `_apt` aux artefacts temporaires avec un
  home privé et un `umask 077`. [Installation et export](apps/debstall/scripts/source-install.sh)
- [x] Lire le suivi dans dpkg via les champs `X-Debstall-*`. `-L`
  affiche les paquets encore installés. Il regroupe les binaires dans le
  terminal et produit une liste plate quand la sortie est redirigée.
  `--groups` permet de demander explicitement les groupes. Les anciennes
  fiches de `/var/lib/debstall/metadata/` servent à la migration.
  `-R` simule le retrait et peut restaurer les versions Debian.
  [Groupes et retrait](apps/debstall/scripts/package-groups.sh)
- [x] Pour les recettes `-repo`, lire les index signés dans une
  configuration APT temporaire et proposer le choix avant l’installation.
  Installer le paquet du dépôt et les paquets choisis dans la même
  transaction. Conserver la sélection dans
  `X-Debstall-Selected-Packages` lors de la mise à niveau.
  [Dépôts et sélection](docs/apt-repositories.md)

Sur Debian 13, les essais ont couvert le moteur seul, l’installation et la
mise à niveau des deux paquets, la conservation du catalogue lors d’une
migration, deux builds en parallèle et le nettoyage après un échec ou une
annulation. Un dépôt signé de test a validé la transaction commune et la
disparition d’un paquet de `-L` après un `apt remove`.

### Parcours de la CLI

| Commande | Comportement actuel |
|---|---|
| `-S` | Cherche dans les catalogues de recettes. |
| `-I`, `-IB` | Installe une recette ou exporte ses binaires avec `makedebpkg`. |
| `-L`, `-R` | Lit l’état dpkg, liste les groupes et simule leur retrait ou leur restauration. |
| `-M` | Utilise le marquage `hold` ou `unhold` d’APT. |
| `-Lu`, `-Up` | Détecte les candidats ou applique les mises à niveau. |
| `-U` | Met à jour une installation issue du script. Les paquets de distribution se mettent à niveau via APT. |

## 2. Détection en lecture seule et recherche commune

- [x] Pour `-Lu`, comparer les recettes compatibles du catalogue à l’état
  dpkg avec les règles de version Debian. Présenter les mises à niveau APT
  à partir d’une simulation. La commande ne construit aucun paquet.
  [Détection des mises à niveau](apps/debstall/scripts/upgrade.sh)
- [x] Générer les versions natives dans `.SRCINFO` à partir du
  `debian/changelog` patché. Le générateur du catalogue délègue à
  `makedebpkg --srcinfo`. Le `.pacscript` conserve le descripteur
  `.dsc` et les patches. La génération a été vérifiée sur Mesa sans
  compilation. La génération automatique est intégrée à partir de
  `v7.4.1`. [Sources Debian](docs/debstall-builds.md)
- [ ] Relier les noms de recettes, de sources Debian et de binaires dans
  les résultats de recherche. Afficher les candidats APT et les recettes
  avec leur version, leur origine, leur suite et leur architecture.
- [ ] Mesurer la couverture des métadonnées des catalogues utilisés,
  dont le catalogue Pacstall pour les recettes réutilisées. Distinguer une
  donnée absente, une source indisponible et un candidat incompatible.
- [ ] Fournir un résultat exploitable sans terminal. Distinguer un binaire
  prêt à installer, une recette à construire et une vérification qui a échoué.

**Validation attendue.** Une recherche montre séparément le binaire APT
disponible et la recette qui peut produire une autre version du même
paquet. Le résultat identifie aussi les variantes amd64 et i386.

## 3. Sélection des fournisseurs et transactions

- [x] Avec `-Up`, traiter les recettes de dépôt en premier, rafraîchir
  les index APT, puis mettre à niveau les autres recettes et enfin les
  paquets natifs. Vérifier la version produite et l’état installé.
  Les parcours `.dsc` et `-repo` ont été testés sur Debian 13.
- [x] Consulter les versions et les origines avec `python3-apt` pour la
  sélection des paquets de dépôt et la restauration Debian. Les
  transactions actuelles passent par `apt-get`. [Sélection des dépôts](apps/debstall/scripts/apt-repo.sh) · [Restauration](apps/debstall/scripts/package-groups.sh)
- [ ] Choisir entre un binaire APT et une recette en tenant compte de la
  provenance et des préférences. Gérer les candidats concurrents en mode
  non interactif avec des règles explicites.
- [ ] Décrire dans un même plan les changements de provenance, les
  rétrogradations, les suppressions et les constructions nécessaires.
  Simuler avec APT dès que tous les binaires sont disponibles et vérifier
  les versions coinstallées pour chaque paquet `Multi-Arch: same`.
- [ ] Réduire les dépendances APT du moteur. Examiner en priorité les
  usages restants d’`aptitude` pour les fournisseurs et les contraintes de
  version. Vérifier les équivalences avec les interfaces d’APT avant de
  supprimer ces appels. [Contraintes de version](apps/makedebpkg/scripts/version-constraints.sh)

**Validation attendue.** Un candidat qui casserait une variante coinstallée
est écarté avant application. Le plan indique le fournisseur retenu et les
changements qu’APT ferait sur la machine.

## 4. Réutilisation des binaires et dépôt local

- [x] Valider le constructeur seul sur Debian 13 avec MangoHud, une petite
  recette `.dsc` et une recette scindée. Les artefacts peuvent déjà être
  exportés et transmis directement à APT.
- [ ] Définir comment retrouver un binaire déjà construit pour une recette,
  une version, une suite et une architecture données.
- [ ] Publier les binaires réutilisables dans un dépôt APT local signé,
  accessible à `_apt`. Séparer la construction de la publication et
  prévoir la rétention des versions, la rotation des clés et le nettoyage.
- [ ] Vérifier la réinstallation à partir du dépôt et la reprise d’une
  publication interrompue.

**Validation attendue.** La recette témoin peut être réinstallée à partir
de ses binaires publiés sans relancer le constructeur.

## 5. Backports, Fast Forward et profils

- [ ] Intégrer Backports et Fast Forward par composant, avec des règles APT
  ciblées et des préférences persistantes. L’activation de Backports dans
  un chroot `.dsc` existe déjà pour le build et son contrôle de dépendances.
  [Configuration des builds Debian](docs/debstall-builds.md)
- [ ] Vérifier les changements de suite et les cas où un fournisseur est
  absent, vide ou temporairement indisponible.
- [ ] Valider la cohérence du groupe Mesa et le retour aux paquets Debian
  sur amd64, puis avec i386. Réutiliser les métadonnées et les binaires
  disponibles pour ces essais. Réserver les builds de régression à
  MangoHud ou à une petite recette.
- [ ] Pour les profils noyau, vérifier l’origine des en-têtes et la
  signature du noyau quand elle est exigée.

**Validation attendue.** Un changement de fournisseur conserve les
bibliothèques 32 bits installées et laisse APT utilisable lorsqu’une
source est indisponible.

## 6. PackageKit

- [ ] Après les étapes précédentes, brancher `RefreshCache` et
  `GetUpdates` sur la détection. Vérifier dans une VM qu’une mise à jour
  de recette apparaît dans Discover avant la production de ses binaires.
- [ ] Réutiliser la préparation et l’application des transactions de la
  CLI. Vérifier la progression, les refus et les annulations dans Discover
  et GNOME Software.
- [ ] Tester les mises à niveau hors ligne après préparation des binaires
  et le retour au backend APT standard.

**Validation attendue.** Le bureau présente les mises à jour APT et les
recettes à reconstruire. Tous les binaires d’une mise à niveau hors ligne
sont disponibles avant le redémarrage.
