#!/usr/bin/env bash
# Installation de Genesis sur un VPS Ubuntu/Debian, en une commande :
#   curl -fsSL https://raw.githubusercontent.com/Tigrino22/simulateur_aldo/HEAD/deploy/install.sh | sudo bash
# Relancer la même commande met le jeu à jour (les mondes sont conservés).
set -euo pipefail

REPO="https://github.com/Tigrino22/simulateur_aldo.git"
# Par défaut : la branche principale du dépôt GitHub.
BRANCH="${BRANCH:-}"
DIR="${DIR:-/opt/genesis}"

if [ "$(id -u)" -ne 0 ]; then
  echo "Lance ce script avec sudo." >&2
  exit 1
fi

echo "==> Vérification de Docker"
if ! command -v docker >/dev/null 2>&1; then
  curl -fsSL https://get.docker.com | sh
fi
if ! docker compose version >/dev/null 2>&1; then
  apt-get update && apt-get install -y docker-compose-plugin
fi
command -v git >/dev/null 2>&1 || (apt-get update && apt-get install -y git)

echo "==> Récupération du code"
if [ ! -d "$DIR/.git" ]; then
  git clone "$REPO" "$DIR"
fi
git -C "$DIR" remote set-head origin --auto >/dev/null
if [ -z "$BRANCH" ]; then
  BRANCH="$(git -C "$DIR" symbolic-ref --short refs/remotes/origin/HEAD | sed 's|^origin/||')"
fi
git -C "$DIR" fetch origin "$BRANCH"
git -C "$DIR" checkout -B "$BRANCH" "origin/$BRANCH"
echo "    branche : $BRANCH ($(git -C "$DIR" log -1 --format=%h))"
cd "$DIR"

if [ ! -f .env ]; then
  cp .env.example .env
  if [ -n "${DOMAIN:-}" ]; then
    sed -i "s|^SITE_ADDRESS=.*|SITE_ADDRESS=$DOMAIN|; s|^COOKIE_SECURE=.*|COOKIE_SECURE=true|" .env
  fi
fi
mkdir -p data

# Petits VPS : un fichier d'échange évite que la compilation manque de mémoire.
if [ "$(free -m | awk '/Mem:/ {print $2}')" -lt 3000 ] && ! swapon --show | grep -q .; then
  echo "==> Ajout de 2 Go de swap (compilation)"
  fallocate -l 2G /swapfile && chmod 600 /swapfile && mkswap /swapfile && swapon /swapfile
  grep -q '/swapfile' /etc/fstab || echo '/swapfile none swap sw 0 0' >> /etc/fstab
fi

echo "==> Construction et démarrage (la première fois : 5 à 15 minutes)"
docker compose up -d --build

# Pare-feu : SSH, HTTP et HTTPS seulement.
if command -v ufw >/dev/null 2>&1 && ufw status | grep -q active; then
  ufw allow 80/tcp && ufw allow 443/tcp
fi

IP="$(curl -fsS https://api.ipify.org || hostname -I | awk '{print $1}')"
ADDR="$(grep '^SITE_ADDRESS=' .env | cut -d= -f2)"
echo
echo "Genesis tourne !"
if [ "$ADDR" = ":80" ]; then
  echo "Ouvre http://$IP dans ton navigateur et crée ton compte."
else
  echo "Ouvre https://$ADDR dans ton navigateur et crée ton compte."
fi
echo "Journaux : cd $DIR && docker compose logs -f genesis"
