#!/bin/sh
# Installs the latest gdshine release, or the one in GDSHINE_VERSION (such as v0.1.0), into GDSHINE_INSTALL_DIR
# (default ~/.local/bin).
#
# Usage: curl -LsSf https://github.com/nitodeco/gdshine/releases/latest/download/install.sh | sh
set -eu

repository="nitodeco/gdshine"
install_dir="${GDSHINE_INSTALL_DIR:-$HOME/.local/bin}"

case "$(uname -s)" in
	Darwin) os="apple-darwin" ;;
	Linux) os="unknown-linux-musl" ;;
	*)
		echo "error: unsupported system $(uname -s); on Windows, use install.ps1" >&2
		exit 1
		;;
esac

case "$(uname -m)" in
	x86_64 | amd64) architecture="x86_64" ;;
	arm64 | aarch64) architecture="aarch64" ;;
	*)
		echo "error: unsupported architecture $(uname -m)" >&2
		exit 1
		;;
esac

# Rosetta reports x86_64 on Apple silicon; the native binary is faster.
if [ "$os" = "apple-darwin" ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" = "1" ]; then
	architecture="aarch64"
fi

archive="gdshine-$architecture-$os.tar.gz"
if [ -n "${GDSHINE_VERSION:-}" ]; then
	base_url="https://github.com/$repository/releases/download/$GDSHINE_VERSION"
else
	base_url="https://github.com/$repository/releases/latest/download"
fi

download() {
	if command -v curl > /dev/null; then
		curl --proto '=https' --tlsv1.2 -fsSL "$1" -o "$2"
	else
		wget -q "$1" -O "$2"
	fi
}

temporary_dir="$(mktemp -d)"
trap 'rm -rf "$temporary_dir"' EXIT

echo "Downloading $archive"
download "$base_url/$archive" "$temporary_dir/$archive"
download "$base_url/$archive.sha256" "$temporary_dir/$archive.sha256"

expected_checksum="$(cut -d ' ' -f 1 < "$temporary_dir/$archive.sha256")"
if command -v sha256sum > /dev/null; then
	actual_checksum="$(sha256sum "$temporary_dir/$archive" | cut -d ' ' -f 1)"
else
	actual_checksum="$(shasum -a 256 "$temporary_dir/$archive" | cut -d ' ' -f 1)"
fi
if [ "$expected_checksum" != "$actual_checksum" ]; then
	echo "error: checksum mismatch for $archive" >&2
	exit 1
fi

tar -xzf "$temporary_dir/$archive" -C "$temporary_dir"
mkdir -p "$install_dir"
install -m 755 "$temporary_dir/gdshine" "$install_dir/gdshine"
echo "Installed $("$install_dir/gdshine" --version) to $install_dir"

case ":$PATH:" in
	*":$install_dir:"*) ;;
	*) echo "Add $install_dir to your PATH to run gdshine." ;;
esac
