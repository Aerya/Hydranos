# Synchronisation du fork

Le workflow `sync-upstream.yml` fusionne `Kheopsian/Hydranos:main` dans
`Aerya/Hydranos:main` tous les trois jours, à 03:17 UTC. La cadence est calculée
à partir du 2 décembre 2026 et reste régulière lors des changements de mois.
Un déclenchement quotidien vérifie la date ; les jours intermédiaires ne font
aucune synchronisation. **Run workflow** permet aussi un lancement immédiat.

La synchronisation utilise une fusion Git normale, sans reset ni push forcé.
Les changements du fork sont conservés. Si l’amont est déjà inclus, le workflow
termine sans commit ni construction d’image. Un conflit arrête le workflow et
laisse `main` intacte. Le workflow crée une branche `sync/conflict-<sha>` au
commit d'origine et ouvre une PR en brouillon vers le fork. Elle mentionne
@Aerya, liste les fichiers en conflit et renvoie à l'exécution en échec.
Les exécutions suivantes réutilisent la PR ouverte sans modifier sa branche
ni répéter la mention, même si le projet d'origine a avancé.

Pour résoudre le conflit, fusionnez la branche `main` du fork dans la branche
de la PR, corrigez les fichiers et poussez la résolution. Vérifiez les tests
avant de sortir la PR du mode brouillon. Une erreur Git sans fichier en
conflit ou un échec de tests ne déclenche aucune PR.

Le dépôt doit autoriser la création de PR par GitHub Actions dans "Settings"
→ "Actions" → "General" → "Workflow permissions". Le workflow demande
`pull-requests: write` et ne valide aucune PR automatiquement.

Avant de publier une fusion, le workflow exécute les tests Rust et JavaScript,
le contrôle de formatage et les gardes de versions, de fuites et de références
épinglées. Les tests disposent uniquement de droits de lecture. La publication
reproduit la fusion des mêmes commits et vérifie que son contenu correspond
à celui testé. Un échec laisse `main` intacte. Une mise à jour concurrente de `main`
fait refuser le push normal, au lieu de l’écraser.

Après publication, le workflow lance explicitement la CI et la construction de
l’image `ghcr.io/aerya/hydranos`. Le workflow utilise le jeton Actions standard ;
aucun secret personnel n’est inclus dans le dépôt. Les pushes de ce jeton ne
déclenchent pas seuls les workflows `push`, d’où ces deux déclenchements explicites.
Voir la [documentation GitHub](https://docs.github.com/en/actions/concepts/security/github_token).

Ce workflow met à jour GitHub et publie l’image. Il ne redéploie pas directement
une instance Docker ; le déploiement reste géré par le gestionnaire de conteneurs.
