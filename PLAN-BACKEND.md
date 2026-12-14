# Plan du backend Debstall

`debstall` devient le wrapper commun pour les paquets APT et les recettes.
`libdebstall` orchestre les recettes et leurs builds. APT résout les
dépendances et applique les transactions. Dpkg fournit l’état installé,
y compris après une opération APT directe. L’intégration graphique vient
en dernier.

La séparation du moteur et de la CLI suit le plan de migration
[Debstall et libdebstall](PLAN-LIBDEBSTALL.md).

## 1. Cartographier et stabiliser le moteur actuel

- [x] Suivre les parcours `-S`, `-I`, `-IB`, `-L`, `-R` et de mise à jour des paquets depuis `debstall`. Repérer où le code lit l’état installé, résout une version, compile et appelle APT. Distinguer la mise à jour du client dans `misc/scripts/update.sh` de la mise à jour des paquets.
- [x] Relever les écarts utiles avec Pacstall et identifier les fonctions à réutiliser. Partir de `srcinfo.sh` pour les métadonnées, `upgrade.sh` pour la détection existante, `package-groups.sh` pour les groupes et la simulation, et `clean-build.sh` / `source-install.sh` pour les constructions.
- [x] Rejouer les tests existants. Les huit scripts passent, dont le test du verrou exécuté avec UID 0 dans un espace utilisateur isolé.
- [x] Construire, installer, lister puis retirer `tests/fixtures/zlib-probe/` sur Debian 13. Le scénario Trixie amd64 a validé la compilation en chroot, l’installation de `1.0-pacstall1`, le binaire, les deux modes de listage et le retrait précédé d’une simulation.
- [x] Vérifier l’accès de `_apt` aux artefacts locaux en conservant la sandbox APT et les permissions du home. Avec un home en `0700` et un `umask 077`, les artefacts temporaires transmis à APT sont désormais lisibles par `_apt`. Le scénario complet passe sans avertissement de téléchargement hors sandbox.

**Validation.** Les parcours existants sont documentés et une recette témoin peut être construite, installée, listée puis retirée dans un environnement de test.

### Cartographie de départ

| Parcours | Code à réutiliser et écart constaté |
|---|---|
| `-S` | [search.sh](misc/scripts/search.sh) interroge les listes des dépôts de recettes. La recherche APT reste à intégrer. |
| `-I` et `-IB` | [source-install.sh](misc/scripts/source-install.sh) route les recettes vers [clean-build.sh](misc/scripts/clean-build.sh) par défaut. Les recettes qui désactivent le chroot passent par [package-base.sh](misc/scripts/package-base.sh). Le mode `-B` exporte les binaires. Le mode installation les donne à APT, puis vérifie l’état dpkg. |
| `-L` et `-R` | `-L` rapproche le suivi Debstall de l’état dpkg en sortie plate et groupée. [package-groups.sh](misc/scripts/package-groups.sh) prépare la simulation APT et conserve le suivi tant que la transaction n’a pas réussi. |
| `-Lu` et `-Up` | [upgrade.sh](misc/scripts/upgrade.sh) compare les versions installées aux `.SRCINFO` distants avec [srcinfo.sh](misc/scripts/srcinfo.sh) et les règles de dpkg. Le parcours actuel requiert le réseau, dépend du terminal et exclut les groupes marqués `_debian_source_group`. |
| `-U` | Met à jour le client via [update.sh](misc/scripts/update.sh) et [install.sh](install.sh). Un client installé par paquet se met à jour via APT. |

Le relevé s’appuie sur la base historique Pacstall 7.0.0 du dépôt (`96eec21`). Debstall isole son installation et ses métadonnées, construit par défaut en chroot Debian, prend en charge les sources `.dsc` et le multiarch, et gère le retrait des groupes avec simulation APT. Pour les reprises amont, comparer d’abord le changement à cette base et conserver les adaptations Debian dans les points d’entrée ci-dessus. La détection des mises à jour pourra reprendre le parseur `.SRCINFO` et la comparaison des versions en isolant les appels réseau et les sorties interactives.

## 2. Détecter les candidats en lecture seule

- [ ] Indexer les métadonnées déclarées dans les `.SRCINFO` et comparer les résultats aux métadonnées locales et à l’état dpkg. Mesurer la couverture du catalogue Pacstall et signaler les données manquantes ou périmées.
- [ ] Lire les candidats binaires et leurs origines depuis APT. Représenter les recettes avec leur version, leur provenance, leurs contraintes de suite et d’architecture, et la liste des binaires attendus.
- [ ] Produire une liste exploitable sans terminal. Distinguer une mise à jour binaire, une recette à reconstruire et une vérification impossible. Conserver les variantes distinctes et comparer les versions Debian avec les règles de dpkg.

**Validation.** Une recette témoin installée en version 1 est signalée comme actualisable lorsque l’index annonce une version 2. La détection fonctionne sans exécuter la recette ni compiler.

## 3. Résoudre les fournisseurs et simuler une transaction

- [ ] Sélectionner le candidat compatible unique. Respecter les préférences mémorisées et exposer les ambiguïtés au client, y compris en mode non interactif.
- [ ] Garder ensemble les binaires issus d’une même recette. Vérifier la suite, les dépendances et la cohérence des versions pour chaque paquet `Multi-Arch: same` coinstallé.
- [ ] Construire un plan commun pour l’installation, la mise à jour et la suppression. Faire apparaître les changements de provenance, rétrogradations et suppressions. Simuler avec APT dès que les binaires requis sont disponibles.

**Validation.** Le moteur explique son choix. Un candidat Mesa sans i386 est écarté si son installation casserait les variantes déjà installées.

## 4. Construire, publier et appliquer

- [ ] Après accord, réutiliser la construction en chroot et vérifier les artefacts produits pour chaque architecture. Conserver les parcours historiques `-I` et `-IB`.
- [x] Publier les binaires installés dans le dépôt local signé et lisible
  par `_apt`. Séparer les privilèges de compilation et de publication,
  puis actualiser l’index local pour les réinstallations APT.
- [ ] Faire appliquer la transaction par APT et enregistrer les versions et la provenance après vérification de l’état dpkg. Traiter les échecs et les reprises sans inscrire un paquet absent comme installé.

**Validation.** La version 2 de la recette témoin apparaît dans l’index APT
du dépôt local et peut être réinstallée sans recompilation. Un retrait
via APT se reflète dans l’inventaire Debstall. Un échec de construction
ou de transaction laisse un état explicable et permet une nouvelle tentative.

## 5. Étendre les fournisseurs et valider le multiarch

- [ ] Ajouter Backports et Fast Forward par composant, avec des règles APT ciblées et vérifiables. Conserver les préférences si un dépôt manque temporairement ou après un changement de suite.
- [ ] Tester en amd64 seul, puis avec i386, à l’aide d’une recette témoin
  ou de MangoHud. Couvrir les groupes de binaires, les mises à jour non
  interactives et le retour vers les paquets Debian. Pour les profils
  noyau, vérifier l’origine des en-têtes et la signature du noyau si elle
  est exigée.

**Validation.** Une mise à jour ou un changement de fournisseur conserve
la cohérence des groupes et les bibliothèques 32 bits installées.
APT reste utilisable quand une source demandée est indisponible.

## Chantier ultérieur — PackageKit

Lancer ce chantier après la restructuration et la livraison de Debstall.

- [ ] Brancher `RefreshCache` et `GetUpdates` sur la détection existante. En VM, vérifier qu’une mise à jour de la recette témoin apparaît dans Discover alors que son binaire n’a pas encore été produit.
- [ ] Brancher la préparation puis l’installation sur les mêmes opérations que le terminal. Vérifier la progression, les refus, les annulations et les erreurs dans Discover et GNOME Software. Tester ensuite la préparation hors ligne et le retour au backend APT standard.

**Validation.** La mise à jour est visible avant compilation. Une transaction préparée pour le redémarrage dispose déjà de tous ses binaires.
