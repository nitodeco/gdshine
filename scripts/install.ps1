# Installs the latest gdshine release, or the one in $env:GDSHINE_VERSION (such as v0.1.0), into
# $env:GDSHINE_INSTALL_DIR (default %LOCALAPPDATA%\gdshine\bin), and adds that directory to the user's PATH.
#
# Usage: powershell -ExecutionPolicy Bypass -c "irm https://github.com/nitodeco/gdshine/releases/latest/download/install.ps1 | iex"
$ErrorActionPreference = 'Stop'

$repository = 'nitodeco/gdshine'
$installDir = if ($env:GDSHINE_INSTALL_DIR) { $env:GDSHINE_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'gdshine\bin' }
$architecture = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'aarch64' } else { 'x86_64' }
$archive = "gdshine-$architecture-pc-windows-msvc.zip"
$baseUrl = if ($env:GDSHINE_VERSION) {
	"https://github.com/$repository/releases/download/$env:GDSHINE_VERSION"
} else {
	"https://github.com/$repository/releases/latest/download"
}

$temporaryDir = Join-Path ([System.IO.Path]::GetTempPath()) ([System.Guid]::NewGuid())
New-Item -ItemType Directory -Path $temporaryDir | Out-Null
try {
	Write-Host "Downloading $archive"
	$archivePath = Join-Path $temporaryDir $archive
	Invoke-WebRequest -Uri "$baseUrl/$archive" -OutFile $archivePath -UseBasicParsing
	$expectedChecksum = (Invoke-WebRequest -Uri "$baseUrl/$archive.sha256" -UseBasicParsing).Content.Split(' ')[0].Trim()
	$actualChecksum = (Get-FileHash -Algorithm SHA256 $archivePath).Hash
	if ($expectedChecksum -ne $actualChecksum) {
		throw "checksum mismatch for $archive"
	}

	Expand-Archive -Path $archivePath -DestinationPath $temporaryDir
	New-Item -ItemType Directory -Force -Path $installDir | Out-Null
	Copy-Item (Join-Path $temporaryDir 'gdshine.exe') $installDir -Force
	Write-Host "Installed $(& (Join-Path $installDir 'gdshine.exe') --version) to $installDir"

	$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
	if (-not ($userPath -split ';' -contains $installDir)) {
		[Environment]::SetEnvironmentVariable('Path', "$userPath;$installDir", 'User')
		Write-Host "Added $installDir to your PATH. Restart your terminal to use gdshine."
	}
} finally {
	Remove-Item -Recurse -Force $temporaryDir
}
