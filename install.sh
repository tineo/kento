#!/bin/sh
# Instala la última versión de Kento en Mac o Linux:
#
#   curl -fsSL https://raw.githubusercontent.com/tineo/kento/main/install.sh | sh
#
# La deja en ~/.local/bin, o en la carpeta que diga KENTO_BIN. No necesita permisos de
# administrador.
set -eu

main() {
    folder=${KENTO_BIN:-$HOME/.local/bin}
    case "$(uname -s) $(uname -m)" in
        Darwin*) package=kento-macos.tar.gz ;;
        "Linux x86_64") package=kento-linux-x86_64.tar.gz ;;
        "Linux aarch64" | "Linux arm64") package=kento-linux-arm64.tar.gz ;;
        *)
            echo "No hay un paquete de Kento para $(uname -s) $(uname -m)." >&2
            exit 1
            ;;
    esac

    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    release=https://github.com/tineo/kento/releases/latest/download
    echo "Descargando $package…"
    curl -fsSL -o "$temporary/$package" "$release/$package"
    curl -fsSL -o "$temporary/SHA256SUMS" "$release/SHA256SUMS"
    (cd "$temporary" && grep " $package\$" SHA256SUMS | check) || {
        echo "Lo descargado no es lo que se publicó. No se ha instalado nada." >&2
        exit 1
    }

    tar -xzf "$temporary/$package" -C "$temporary"
    mkdir -p "$folder"
    # Mover en vez de copiar encima: así se puede actualizar con Kento en marcha.
    chmod 755 "$temporary/kento"
    mv -f "$temporary/kento" "$folder/kento"
    echo "Instalado $("$folder/kento" --version) en $folder/kento"

    case ":$PATH:" in
        *":$folder:"*) ;;
        *)
            echo
            echo "Para usarlo escribiendo solo «kento», añade su carpeta al PATH y abre otra terminal:"
            case "${SHELL:-}" in
                */zsh) echo "  echo 'export PATH=\"$folder:\$PATH\"' >> ~/.zshrc" ;;
                *) echo "  echo 'export PATH=\"$folder:\$PATH\"' >> ~/.bashrc" ;;
            esac
            ;;
    esac
    if ! command -v pdftotext > /dev/null; then
        echo
        echo "Falta Poppler, que es lo que lee los PDF:"
        case "$(uname -s)" in
            Darwin) echo "  brew install poppler" ;;
            *) echo "  sudo apt install poppler-utils   (o el paquete de tu distribución)" ;;
        esac
    fi
}

check() {
    if command -v sha256sum > /dev/null; then
        sha256sum -c - > /dev/null
    else
        shasum -a 256 -c - > /dev/null
    fi
}

# En la última línea: si la descarga del script se corta, no se ejecuta nada.
main
