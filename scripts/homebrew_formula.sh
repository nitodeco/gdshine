#!/usr/bin/env bash
# Prints the Homebrew formula for a release.
#
# Usage: scripts/homebrew_formula.sh <version> <directory with the release's .sha256 files>
set -euo pipefail

version="${1#v}"
checksums="$2"
base_url="https://github.com/nitodeco/gdshine/releases/download/v$version"

checksum() {
	cut -d ' ' -f 1 < "$checksums/gdshine-$1.tar.gz.sha256"
}

cat <<FORMULA
class Gdshine < Formula
  desc "Fast linter and formatter for Godot's shading language"
  homepage "https://github.com/nitodeco/gdshine"
  version "$version"
  license "MIT"

  on_macos do
    on_arm do
      url "$base_url/gdshine-aarch64-apple-darwin.tar.gz"
      sha256 "$(checksum aarch64-apple-darwin)"
    end
    on_intel do
      url "$base_url/gdshine-x86_64-apple-darwin.tar.gz"
      sha256 "$(checksum x86_64-apple-darwin)"
    end
  end

  on_linux do
    on_arm do
      url "$base_url/gdshine-aarch64-unknown-linux-musl.tar.gz"
      sha256 "$(checksum aarch64-unknown-linux-musl)"
    end
    on_intel do
      url "$base_url/gdshine-x86_64-unknown-linux-musl.tar.gz"
      sha256 "$(checksum x86_64-unknown-linux-musl)"
    end
  end

  def install
    bin.install "gdshine"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/gdshine --version")
  end
end
FORMULA
