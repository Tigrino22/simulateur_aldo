# Genesis — simulateur de vie bac à sable

Un monde vivant qui tourne **24 h/24 sur un serveur**, que l'on observe et influence depuis un navigateur (ordinateur ou iPhone). On fait apparaître une poignée d'humains : ils fondent des familles, des villages, inventent leurs langues, leurs cultures et leurs religions, découvrent des technologies, pendant que les espèces animales mutent et se séparent en nouvelles espèces.

Jeu original du genre « god game » : on reprend des mécaniques du genre, jamais le nom, les images ou le contenu d'un jeu existant.

## Ce qui marche déjà (MVP)

- **Comptes** : inscription, connexion, chaque joueur a ses propres mondes (3 par défaut).
- **Génération de carte réaliste** : plaques tectoniques, relief fractal, érosion par gouttes de pluie, lacs et rivières qui suivent la pente, températures (latitude, altitude, saisons), humidité portée par les vents avec ombre pluviométrique, 15 biomes.
- **Humains** : génome de 16 gènes hérité des deux parents avec mutations (et rares mutations fortes), besoins (faim, climat, santé), couples, grossesses, naissances, vieillesse, maladies, familles et noms de famille, généalogie.
- **Villages** : les groupes nomades cherchent un bon site (eau, nourriture, climat) et s'y installent ; chef le plus influent ; réserves de nourriture ; essaimage de colons qui fondent de nouveaux villages.
- **Langues procédurales** : chaque peuple a ses sons et ses règles ; les colonies font dériver la langue.
- **Cultures** : valeurs (esprit guerrier, ouverture, piété, tradition, collectif, nomadisme, filiation) qui s'adaptent au milieu de vie (fleuves, mer, steppe, désert, montagne, froid, jungle, forêt) et dérivent avec le temps.
- **Religions** : naissent d'un prophète charismatique, d'une famine ou d'un miracle du joueur ; divinité et dogmes tirés au hasard ; prédication, conversions, schismes.
- **Technologies sur 9 âges** (de l'âge de pierre à la conquête spatiale) : découvertes selon la population, le savoir accumulé et le besoin, diffusion entre voisins.
- **Faune qui évolue** : herbivores et prédateurs avec génome, chaîne alimentaire, spéciation et extinctions.
- **Pouvoirs** : Peupler, Herbivores, Prédateurs, Pluie bénie, Météorite (cratère, morts, peur religieuse).
- **Chronique** automatique de l'histoire, fiches détaillées (humain, village, sol), courbes d'évolution.
- **Sauvegardes** : automatique toutes les 5 min et à chaque arrêt du serveur, sauvegardes nommées, retour dans le temps (restaurer), téléchargement d'une copie.

## Architecture

```
server/   Serveur Rust : simulation, API HTTP, WebSocket, SQLite, sauvegardes
  src/sim/      worldgen (carte), humans, villages, society (cultures, religions),
                language, genome, fauna, tech, view (ce qu'on envoie au client)
  src/manager.rs  un thread par monde, publication des images, sauvegardes atomiques
  src/web.rs      comptes, mondes, sauvegardes, WebSocket
client/   Client web TypeScript + PixiJS (rendu WebGL), aucune simulation côté navigateur
deploy/   Caddyfile (HTTPS automatique) et script d'installation VPS
```

Un tick vaut environ une semaine de jeu (48 ticks par an). Vitesse ×1 = 8 ticks/s, jusqu'à ×25.

## Lancer sur un VPS (Ubuntu ou Debian)

Une seule commande, en SSH (Termius sur iPhone fonctionne très bien) :

```bash
curl -fsSL https://raw.githubusercontent.com/Tigrino22/simulateur_aldo/main/deploy/install.sh | sudo bash
```

Avec un nom de domaine pointant vers le VPS (HTTPS automatique) :

```bash
curl -fsSL https://raw.githubusercontent.com/Tigrino22/simulateur_aldo/main/deploy/install.sh | sudo DOMAIN=genesis.mondomaine.fr bash
```

Le script installe Docker si besoin, récupère le code dans `/opt/genesis`, construit et démarre le jeu. Relancer la même commande **met à jour** le jeu sans perdre les mondes (ils sont dans `/opt/genesis/data`).

Commandes utiles (dans `/opt/genesis`) :

| Action | Commande |
| --- | --- |
| Voir les journaux | `docker compose logs -f genesis` |
| Redémarrer | `docker compose restart genesis` |
| Arrêter (sauvegarde tout) | `docker compose down` |
| Fermer les inscriptions | mettre `ALLOW_REGISTRATION=false` dans `.env`, puis `docker compose up -d` |
| Sauvegarder les données ailleurs | copier le dossier `data/` |

## Développement local

```bash
# Serveur (port 8080)
cd server && cargo run --release
# Client avec rechargement à chaud (port 5173, relaie l'API vers 8080)
cd client && npm install && npm run dev
```

Tests : `cd server && cargo test --release`. Run accéléré sans rendu pour l'équilibrage :
`YEARS=300 cargo test --release long_run -- --ignored --nocapture`.

## Prochaines étapes (roadmap)

1. Clans, royaumes et rois (dynasties, frontières, guerres, diplomatie).
2. Langues et religions plus riches (emprunts entre langues, guerres de religion).
3. Évolution plus fine : spéciation par isolement géographique, maladies qui mutent.
4. Technologies visibles sur la carte (routes, ports, villes, usines, pollution).
5. Rendu : cycle jour/nuit, eau animée par shader, bâtiments selon la culture.
