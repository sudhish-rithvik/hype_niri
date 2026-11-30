#!/usr/bin/env bash
set -euo pipefail

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DRY_RUN=0
COMPONENTS="all"

usage() {
  cat <<'EOF'
Usage: ./scripts/deploy-pixel-niri.sh [--dry-run] [--components list]

Safely deploys Project Pixel Niri from the repository checkout into ~/.config
after creating a timestamped backup of any existing files.

Options:
  --dry-run             Show what would be backed up and installed without modifying ~/.config
  --components <list>   Comma-separated subset: bins,niri,waybar,gtk,mako,fontconfig,hypr,alacritty
  -h, --help            Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) DRY_RUN=1; shift ;;
    --components) COMPONENTS="${2:-all}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage; exit 2 ;;
  esac
done

want() {
  [[ "$COMPONENTS" == "all" ]] || [[ ",$COMPONENTS," == *",$1,"* ]]
}

BACKUP_DIR="$HOME/.config-backup-pixel-$(date +%Y%m%d-%H%M%S)"
echo "Repository: $REPO_DIR"
echo "Backup dir: $BACKUP_DIR"
echo "Components: $COMPONENTS (dry-run=$DRY_RUN)"

if [[ "$DRY_RUN" -eq 0 ]]; then
  read -r -p "Proceed with backup and deployment to ~/.config? [y/N] " reply
  if [[ ! "$reply" =~ ^[Yy]$ ]]; then
    echo "Cancelled. No files were modified."
    exit 0
  fi
fi

backup_and_copy() {
  local src="$1" dst="$2"
  if [[ "$DRY_RUN" -eq 1 ]]; then
    echo "[dry-run] install $src -> $dst"
    return
  fi
  if [[ -e "$dst" || -L "$dst" ]]; then
    local rel="${dst#"$HOME/"}"
    mkdir -p "$BACKUP_DIR/$(dirname "$rel")"
    cp -a "$dst" "$BACKUP_DIR/$rel"
  fi
  mkdir -p "$(dirname "$dst")"
  cp -a "$src" "$dst"
}

if want bins; then
  if [[ "$DRY_RUN" -eq 1 ]]; then
    echo "[dry-run] cargo build --release --workspace --bins"
    echo "[dry-run] install binaries to ~/.config/scripts/"
  else
    (cd "$REPO_DIR" && cargo build --release --workspace --bins)
    mkdir -p "$HOME/.config/scripts"
    for bin in hype-control hype-status hype-notch pixel-dock pixel-quick-settings pixel-widgets pixel-notifications pixel-style pixel-settings; do
      if [[ -x "$REPO_DIR/target/release/$bin" ]]; then
        install -m 755 "$REPO_DIR/target/release/$bin" "$HOME/.config/scripts/$bin"
      fi
    done
  fi
fi

want niri && backup_and_copy "$REPO_DIR/config/niri/config.kdl" "$HOME/.config/niri/config.kdl"
want waybar && backup_and_copy "$REPO_DIR/config/waybar/config.jsonc" "$HOME/.config/waybar/config.jsonc" && backup_and_copy "$REPO_DIR/config/waybar/style.css" "$HOME/.config/waybar/style.css"
want gtk && backup_and_copy "$REPO_DIR/config/gtk/gtk.css" "$HOME/.config/gtk-4.0/gtk.css" && backup_and_copy "$REPO_DIR/config/gtk/tokens.css" "$HOME/.config/gtk-4.0/tokens.css" && backup_and_copy "$REPO_DIR/config/gtk/pixel-components.css" "$HOME/.config/gtk-4.0/pixel-components.css" && backup_and_copy "$REPO_DIR/config/gtk/gtk.css" "$HOME/.config/gtk-3.0/gtk.css" && backup_and_copy "$REPO_DIR/config/gtk/tokens.css" "$HOME/.config/gtk-3.0/tokens.css" && backup_and_copy "$REPO_DIR/config/gtk/pixel-components.css" "$HOME/.config/gtk-3.0/pixel-components.css"
want mako && backup_and_copy "$REPO_DIR/config/mako/config" "$HOME/.config/mako/config"
want fontconfig && backup_and_copy "$REPO_DIR/config/fontconfig/60-hype-niri-fonts.conf" "$HOME/.config/fontconfig/conf.d/60-hype-niri-fonts.conf"
want hypr && backup_and_copy "$REPO_DIR/config/hypr/hyprlock.conf" "$HOME/.config/hypr/hyprlock.conf" && backup_and_copy "$REPO_DIR/config/hypr/hypridle.conf" "$HOME/.config/hypr/hypridle.conf"
want alacritty && backup_and_copy "$REPO_DIR/config/alacritty/alacritty.toml" "$HOME/.config/alacritty/alacritty.toml"

if [[ "$DRY_RUN" -eq 0 ]]; then
  echo "Done. Backup saved at: $BACKUP_DIR"
  echo "Run '$HOME/.config/scripts/hype-control theme apply' to generate initial tokens."
fi
