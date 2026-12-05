# Deprecated compatibility entry point. No RX 7000 preset is applied.
# For an old settings.xml.before-rx7000 backup, restore it manually first;
# -Undo here only restores the new RX 6000 backups.
[CmdletBinding()]
param(
    [switch] $Undo,
    [ValidateSet(8, 12, 16)][int] $VramTier,
    [string] $DataDir = (Join-Path $env:LOCALAPPDATA 'revictory\data'),
    [string] $LauncherDir = (Join-Path $env:LOCALAPPDATA 'revictory')
)
$ErrorActionPreference = 'Stop'
Write-Warning 'rx7000-settings.ps1 is deprecated. Use rx6000-settings.ps1 for Radeon RX 6000 (RDNA 2).'
& (Join-Path $PSScriptRoot 'rx6000-settings.ps1') @PSBoundParameters
