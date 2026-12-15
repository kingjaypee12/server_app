<#
.SYNOPSIS
  Builds a signed ServerApp release and writes the update manifest the installed apps look for.

.EXAMPLE
  .\scripts\release.ps1 -Version 0.2.0 -Notes "Troubleshooting assistant, update checks"
  .\scripts\release.ps1 -Version 0.2.0 -Notes "..." -Publish      # also uploads to GitHub (needs the gh CLI, logged in)

  Output goes to .\release\ : the installer and latest.json. Upload both to a GitHub release tagged v<Version>.
  Installed apps read https://github.com/<repo>/releases/latest/download/latest.json
#>
param(
  [Parameter(Mandatory = $true)][string]$Version,
  [string]$Notes = "",
  [string]$Repo = "kingjaypee12/server_app",
  # Where the updater signing key lives. Never commit it: anyone holding it can sign updates for your users.
  [string]$KeyPath = (Join-Path $HOME ".tauri\serverapp-updater.key"),
  [switch]$SkipBuild,
  [switch]$Publish
)

$ErrorActionPreference = "Stop"
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version must look like 1.2.3 (got '$Version')." }
$app = Split-Path -Parent $PSScriptRoot
Set-Location $app

function Set-FirstMatch([string]$File, [string]$Pattern, [string]$Replacement) {
  $text = [IO.File]::ReadAllText($File)
  $re = [regex]::new($Pattern, [Text.RegularExpressions.RegexOptions]::Multiline)
  if (-not $re.IsMatch($text)) { throw "Could not find the version line in $File" }
  [IO.File]::WriteAllText($File, $re.Replace($text, $Replacement, 1), (New-Object Text.UTF8Encoding($false)))
}

# 1. One version number everywhere: the installer name, the About text and the update check all read it.
Set-FirstMatch "src-tauri\tauri.conf.json" '^(\s*"version":\s*")[^"]+(")' "`${1}$Version`${2}"
Set-FirstMatch "src-tauri\Cargo.toml" '^(version\s*=\s*")[^"]+(")' "`${1}$Version`${2}"
Set-FirstMatch "package.json" '^(\s*"version":\s*")[^"]+(")' "`${1}$Version`${2}"

# 2. Build and sign. The private key is read from disk into this process only.
$installer = "src-tauri\target\release\bundle\nsis\ServerApp_${Version}_x64-setup.exe"
if (-not $SkipBuild) {
  if (-not (Test-Path $KeyPath)) { throw "Signing key not found at $KeyPath. Without it the build cannot produce updates." }
  $env:TAURI_SIGNING_PRIVATE_KEY = [IO.File]::ReadAllText($KeyPath)
  if ($null -eq $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) { $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "" }
  try {
    # Tauri prints progress on stderr. Windows PowerShell 5.1 turns that into a terminating error under
    # "Stop", so judge the build by its exit code instead.
    $ErrorActionPreference = "Continue"
    npx tauri build --bundles nsis
    $code = $LASTEXITCODE
    $ErrorActionPreference = "Stop"
    if ($code -ne 0) { throw "tauri build failed (exit $code)." }
  } finally {
    $ErrorActionPreference = "Stop"
    Remove-Item Env:\TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue
  }
}
if (-not (Test-Path $installer)) { throw "Installer not found: $installer" }
if (-not (Test-Path "$installer.sig")) { throw "Signature not found: $installer.sig (is createUpdaterArtifacts on and the key set?)" }

# 3. The manifest installed apps download. `signature` is the CONTENT of the .sig file.
$out = Join-Path $app "release"
New-Item -ItemType Directory -Force -Path $out | Out-Null
Copy-Item $installer $out -Force
$name = Split-Path $installer -Leaf
$manifest = [ordered]@{
  version   = $Version
  notes     = $Notes
  pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
  platforms = [ordered]@{
    "windows-x86_64" = [ordered]@{
      signature = ([IO.File]::ReadAllText("$installer.sig")).Trim()
      url       = "https://github.com/$Repo/releases/download/v$Version/$name"
    }
  }
}
[IO.File]::WriteAllText((Join-Path $out "latest.json"), ($manifest | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding($false)))
Write-Host "Release files are in $out" -ForegroundColor Green

# 4. Publishing is a separate, explicit step: it makes the update visible to every user.
if ($Publish) {
  gh release create "v$Version" (Join-Path $out $name) (Join-Path $out "latest.json") --repo $Repo --title "ServerApp v$Version" --notes $Notes
  if ($LASTEXITCODE -ne 0) { throw "gh release create failed." }
  Write-Host "Published v$Version. Installed copies will offer it within a few hours (or on Check for updates)." -ForegroundColor Green
} else {
  Write-Host "Not published. Create a GitHub release tagged v$Version at https://github.com/$Repo/releases/new and attach both files, or re-run with -Publish." -ForegroundColor Yellow
}
