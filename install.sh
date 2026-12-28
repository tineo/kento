#!/bin/sh
# Instala la última versión de Kento en Linux, o en un Mac con Apple Silicon:
#
#   curl -fsSL https://raw.githubusercontent.com/tineo/kento/main/install.sh | sh
#
# La deja en ~/.local/bin, o en la carpeta que diga KENTO_BIN. No necesita permisos de
# administrador.
set -eu

repository=tineo/kento

main() {
    folder=${KENTO_BIN:-$HOME/.local/bin}
    sums=SHA256SUMS
    poppler="sudo apt install poppler-utils     (en Ubuntu y Debian)"
    case "$(uname -s) $(uname -m)" in
        "Darwin arm64")
            package=kento-macos-arm64.tar.gz
            # El paquete para Mac se añade aparte, y trae su propia suma.
            sums=$package.sha256
            poppler="brew install poppler"
            ;;
        Darwin*) compile "No hay un paquete para Mac con Intel." ;;
        "Linux x86_64") package=kento-linux-x86_64.tar.gz ;;
        "Linux aarch64" | "Linux arm64") package=kento-linux-arm64.tar.gz ;;
        *)
            echo "No hay un paquete de Kento para $(uname -s) $(uname -m)." >&2
            exit 1
            ;;
    esac

    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    release=https://github.com/$repository/releases/latest/download
    # Con llaves: el sh de macOS tomaría los puntos suspensivos por parte del nombre.
    echo "Descargando ${package}…"
    curl -fsSL -o "$temporary/$package" "$release/$package" || {
        failure=$?
        # Con 22, GitHub contestó que no existe. Lo demás son problemas de conexión.
        [ "$failure $(uname -s)" = "22 Darwin" ] || exit "$failure"
        compile "El paquete para Mac de la última versión todavía no está."
    }
    curl -fsSL -o "$temporary/$sums" "$release/$sums"
    expected=$(grep " $package\$" "$temporary/$sums" | cut -d ' ' -f 1)
    if [ -z "$expected" ] || [ "$(digest "$temporary/$package")" != "$expected" ]; then
        echo "Lo descargado no es lo que se publicó. No se ha instalado nada." >&2
        exit 1
    fi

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
                */zsh) startup=~/.zshrc ;;
                *) startup=~/.bashrc ;;
            esac
            echo "  echo 'export PATH=\"$folder:\$PATH\"' >> $startup"
            ;;
    esac
    # Quien lo compiló antes con cargo tiene otro, que puede ir delante.
    other=$(command -v kento || true)
    if [ -n "$other" ] && [ "$other" != "$folder/kento" ]; then
        echo
        echo "Ojo: ya tenías otro Kento, y al escribir «kento» se usa ese: $other"
        case "$other" in
            */.cargo/bin/kento) echo "Para quitarlo: cargo uninstall kento" ;;
        esac
    fi
    if ! command -v pdftotext > /dev/null; then
        echo
        echo "Falta Poppler, que es lo que lee los PDF:"
        echo "  $poppler"
    fi
}

digest() {
    # macOS no siempre trae sha256sum.
    if command -v sha256sum > /dev/null; then
        sha256sum "$1"
    else
        shasum -a 256 "$1"
    fi | cut -d ' ' -f 1
}

# Dice por qué no hay paquete y cómo compilarlo, y termina.
compile() {
    echo "$1 Con Rust instalado (https://rustup.rs), esto lo compila en un par de minutos:" >&2
    echo "  cargo install --locked --git https://github.com/$repository kento" >&2
    exit 1
}

# En la última línea: si la descarga del script se corta, no se ejecuta nada.
main
