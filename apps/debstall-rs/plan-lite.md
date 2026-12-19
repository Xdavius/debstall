# Plan lite — futur client Rust de Debstall

Le nom de la commande reste à choisir ([propositions de noms](naming.md)). Le client sera le wrapper de
`makedebpkg` et d'APT, en remplacement de `debstall-sh`.

## Principes

- Privilégier les mécanismes natifs de Debian et la simplicité.
- Garder `makedebpkg` autonome pour la construction des paquets.
- Proposer une commande courte pour les opérations quotidiennes.

## Catalogue des recettes

- [ ] Concevoir un catalogue lisible, généré automatiquement par CI, pour
  remplacer `candidates.index` et les listes historiques du client Bash.
- [ ] Exploiter les index Debian `Sources` pour les recettes qui suivent une
  suite et Debian Snapshot pour les versions sources précises.
- [ ] Exploiter les index APT des dépôts tiers pour les versions disponibles
  et étudier les informations complémentaires propres à certaines recettes
  (branches NVIDIA, releases VSCodium, fichiers annexes).

## Gestion des versions

- [ ] Étudier le choix d'une version, le suivi d'une branche et le suivi de la
  dernière version disponible.
- [ ] Comparer en chroot les préférences APT, les paquets `.deb` dédiés au
  pinning et `apt-mark hold` avant de sélectionner un mécanisme.
- [ ] Étudier l'historique des versions, les archives officielles et la
  conservation facultative des paquets installés.

Voir la [note sur les versions et le catalogue](../makedebpkg/plan-debian-source-versions.md)
pour les recherches, les exemples NVIDIA et VSCodium et les pistes techniques.
