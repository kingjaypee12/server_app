<#
.SYNOPSIS
  Sets a new version everywhere, commits it and tags it. Pushing the tag is what starts the release.

.EXAMPLE
  .\scripts\bump-version.ps1 -Version 0.1.1            # bump, commit, tag; prints the push commands
  .\scripts\bump-version.ps1 -Version 0.1.1 -Push      # ... and push, which makes GitHub build and publish v0.1.1
  .\scripts\bump-version.ps1 -Version 0.1.1 -DryRun    # show what would change, touch nothing

  GitHub Actions (.github/workflows/release.yml) then builds the signed installer and publishes the release.
  scripts/release.ps1 remains as a manual fallback that builds on this machine.
#>
param(
  [Parameter(Mandatory = $true)][string]$Version,
  [switch]$Push,
  [switch]$DryRun
)

$ErrorActionPreference = "Stop"
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version must look like 1.2.3 (got '$Version')." }
$app = Split-Path -Parent $PSScriptRoot
Set-Location $app

function Get-Git { $r = & git @args; if ($LASTEXITCODE -ne 0) { throw "git $($args -join ' ') failed." }; $r }

$branch = (Get-Git rev-parse --abbrev-ref HEAD).Trim()
if ($branch -ne "main") { throw "Releases are made from main (you are on '$branch')." }
if (Get-Git status --porcelain) {
  $msg = "There are uncommitted changes. Commit or stash them first, so the release contains exactly what you expect."
  if ($DryRun) { Write-Host "Note: $msg" -ForegroundColor Yellow } else { throw $msg }
}
if (Get-Git tag --list "v$Version") { throw "Tag v$Version already exists." }

$current = (Get-Content src-tauri\tauri.conf.json -Raw | ConvertFrom-Json).version
Write-Host "Version $current -> $Version"
if ($DryRun) { Write-Host "Dry run: nothing changed." -ForegroundColor Yellow; return }

function Set-FirstMatch([string]$File, [string]$Pattern, [string]$Replacement) {
  $text = [IO.File]::ReadAllText($File)
  $re = [regex]::new($Pattern, [Text.RegularExpressions.RegexOptions]::Multiline)
  if (-not $re.IsMatch($text)) { throw "Could not find the version line in $File" }
  [IO.File]::WriteAllText($File, $re.Replace($text, $Replacement, 1), (New-Object Text.UTF8Encoding($false)))
}
Set-FirstMatch "src-tauri\tauri.conf.json" '^(\s*"version":\s*")[^"]+(")' "`${1}$Version`${2}"
Set-FirstMatch "src-tauri\Cargo.toml" '^(version\s*=\s*")[^"]+(")' "`${1}$Version`${2}"
Set-FirstMatch "package.json" '^(\s*"version":\s*")[^"]+(")' "`${1}$Version`${2}"

# Cargo.lock records the app's own version too. Let cargo rewrite it now so the release commit is complete.
$ErrorActionPreference = "Continue"   # cargo prints progress on stderr, which PowerShell 5.1 would treat as an error
cargo check --manifest-path src-tauri\Cargo.toml --quiet 2>&1 | Out-Null
$code = $LASTEXITCODE
$ErrorActionPreference = "Stop"
if ($code -ne 0) { throw "cargo check failed: fix the build before releasing." }

Get-Git add src-tauri/tauri.conf.json src-tauri/Cargo.toml src-tauri/Cargo.lock package.json | Out-Null
Get-Git commit -m "Release v$Version" | Out-Null
Get-Git tag "v$Version" | Out-Null
Write-Host "Committed and tagged v$Version." -ForegroundColor Green

if ($Push) {
  Get-Git push origin main | Out-Null
  Get-Git push origin "v$Version" | Out-Null
  Write-Host "Pushed. GitHub is building v${Version}: https://github.com/kingjaypee12/server_app/actions" -ForegroundColor Green
} else {
  Write-Host "Not pushed yet. To release: git push origin main; git push origin v$Version" -ForegroundColor Yellow
}
