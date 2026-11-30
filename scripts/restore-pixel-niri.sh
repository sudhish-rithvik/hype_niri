#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 1 ]]; then
  echo "Usage: ./scripts/restore-pixel-niri.sh <backup-directory> [--dry-run]"
  echo "Available backups:"
  ls -d "$HOME"/.config-backup-pixel-* 2>/dev/null || echo "  (none found)"
  exit 1
fi

BACKUP_DIR="$1"
DRY_RUN=0
if [[ "${2:-}" == "--dry-run" ]]; then
  DRY_RUN=1
fi

if [[ ! -d "$BACKUP_DIR" ]]; then
  echo "Backup directory not found: $BACKUP_DIR" >&2
  exit 1
fi

echo "Restoring from: $BACKUP_DIR (dry-run=$DRY_RUN)"
if [[ "$DRY_RUN" -eq 0 ]]; then
  read -r -p "Restore backed-up files into $HOME? [y/N] " reply
  if [[ ! "$reply" =~ ^[Yy]$ ]]; then
    echo "Cancelled."
    exit 0
  fi
fi

while IFS= read -r -d '' file; do
  rel="${file#"$BACKUP_DIR/"}"
  dst="$HOME/$rel"
  if [[ "$DRY_RUN" -eq 1 ]]; then
    echo "[dry-run] restore $file -> $dst"
  else
    mkdir -p "$(dirname "$dst")"
    cp -a "$file" "$dst"
  fi
done < <(find "$BACKUP_DIR" -type f -print0)

echo "Restore complete."
