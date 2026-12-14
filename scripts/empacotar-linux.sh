#!/bin/sh
# Empacota o binário já compilado em feathercad-linux-amd64.deb e feathercad-linux-x86_64.tar.gz
# (o .tar.gz é o que o FeatherWorks Launcher baixa: "<app>-<versão>/instalar.sh", instala em ~/.local).
# Uso: scripts/empacotar-linux.sh [pasta-de-saída]   (depois de compilar crates/feathercad em release)
set -e
raiz=$(cd "$(dirname "$0")/.." && pwd)
crate="$raiz/crates/feathercad"
bin="${CARGO_TARGET_DIR:-$crate/target}/release/feathercad"
saida=$(mkdir -p "${1:-.}" && cd "${1:-.}" && pwd)
versao=$(sed -n 's/^version = "\(.*\)"/\1/p' "$crate/Cargo.toml" | head -1)
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT

d="$tmp/deb"
install -Dm755 "$bin" "$d/usr/bin/feathercad"
for t in 32 64 128 256 512; do
  install -Dm644 "$crate/icones/feathercad-$t.png" "$d/usr/share/icons/hicolor/${t}x${t}/apps/feathercad.png"
done
mkdir -p "$d/usr/share/applications" "$d/DEBIAN"
cat > "$d/usr/share/applications/feathercad.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=FeatherCAD
Comment=CAD 2D com DXF e formato próprio eficiente
Exec=feathercad %F
Icon=feathercad
StartupWMClass=feathercad
Terminal=false
Categories=Graphics;
MimeType=application/x-feathercad;image/vnd.dxf;
EOF
# A janela (winit/wgpu) carrega teclado, Wayland/X11 e GPU em tempo de execução; sem GPU pinta por software.
cat > "$d/DEBIAN/control" <<EOF
Package: feather-cad
Version: $versao
Architecture: amd64
Maintainer: FeatherCAD
Priority: optional
Section: graphics
Installed-Size: $(du -sk "$d/usr" | cut -f1)
Depends: libc6 (>= 2.35), libxkbcommon0, libxkbcommon-x11-0
Recommends: libvulkan1 | libegl1, libwayland-client0 | libx11-xcb1
Description: CAD 2D com DXF e formato próprio eficiente
 FeatherCAD — CAD 2D em Rust, lê e grava DXF, formato próprio .fcdz. Sem conta e sem telemetria.
EOF
dpkg-deb --root-owner-group -b "$d" "$saida/feathercad-linux-amd64.deb" >/dev/null

p="$tmp/feathercad-$versao"; mkdir -p "$p/icones"
cp "$bin" "$p/feathercad"
for t in 32 64 128 256 512; do cp "$crate/icones/feathercad-$t.png" "$p/icones/"; done
cp "$d/usr/share/applications/feathercad.desktop" "$raiz/LICENSE" "$p/"
cat > "$p/instalar.sh" <<'EOF'
#!/bin/sh
# Instala o FeatherCAD só para este usuário (~/.local), sem administrador.
set -e
cd "$(dirname "$0")"
mkdir -p ~/.local/bin ~/.local/share/applications
install -m755 feathercad ~/.local/bin/feathercad
sed "s#^Exec=feathercad#Exec=$HOME/.local/bin/feathercad#" feathercad.desktop > ~/.local/share/applications/feathercad.desktop
for t in 32 64 128 256 512; do
  mkdir -p ~/.local/share/icons/hicolor/${t}x${t}/apps
  cp icones/feathercad-$t.png ~/.local/share/icons/hicolor/${t}x${t}/apps/feathercad.png
done
update-desktop-database ~/.local/share/applications 2>/dev/null || true
echo "FeatherCAD instalado. Procure por \"FeatherCAD\" no menu de aplicativos."
EOF
chmod 755 "$p/instalar.sh"
tar -czf "$saida/feathercad-linux-x86_64.tar.gz" -C "$tmp" "feathercad-$versao"
ls "$saida"/feathercad-linux-*
