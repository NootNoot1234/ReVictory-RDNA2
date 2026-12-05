# ReVictory-RDNA2: conservative RX 6000 presets, not benchmark claims.
# Close the game/launcher. Play into the world once before applying.
# -Undo restores first-run backups, including launcher/overlay settings.
[CmdletBinding()]
param(
    [switch] $Undo,
    [ValidateSet(8, 12, 16)][int] $VramTier,
    [string] $DataDir = (Join-Path $env:LOCALAPPDATA 'revictory\data'),
    [string] $LauncherDir = (Join-Path $env:LOCALAPPDATA 'revictory')
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -match '^victory' }) {
    throw 'Close the game and ReVictory-RDNA2 launcher first.'
}

function Save-Original([string] $File) {
    $backup = "$File.before-rx6000"
    if ((Test-Path -LiteralPath $backup) -or (Test-Path -LiteralPath "$backup.absent")) { return }
    if (Test-Path -LiteralPath $File) { Copy-Item -LiteralPath $File -Destination $backup }
    else { [IO.File]::WriteAllText("$backup.absent", '') }
}
function Restore-Original([string] $File) {
    $backup = "$File.before-rx6000"
    if (Test-Path -LiteralPath $backup) { Copy-Item -LiteralPath $backup -Destination $File -Force }
    elseif (Test-Path -LiteralPath "$backup.absent") { Remove-Item -LiteralPath $File -ErrorAction SilentlyContinue }
    else { Write-Warning "No RX 6000 backup for $File; left unchanged." }
}
function Set-Line([string] $Text, [string] $Key, [string] $Value) {
    # Match only the line contents, not CR from an existing CRLF terminator.
    $pattern = '(?m)^' + [regex]::Escape($Key) + '=[^\r\n]*'
    $line = "$Key=$Value"
    if ([regex]::IsMatch($Text, $pattern)) {
        return [regex]::Replace($Text, $pattern, [System.Text.RegularExpressions.MatchEvaluator]{ param($m) $line })
    }
    return $Text.TrimEnd("`r", "`n") + "`r`n$line`r`n"
}
function Write-Settings([string] $File, [string] $Text) {
    $encoding = New-Object Text.UTF8Encoding $false
    $bytes = $encoding.GetBytes($Text)
    if (Test-Path -LiteralPath $File) {
        $before = [Convert]::ToBase64String([IO.File]::ReadAllBytes($File))
        if ($before -ceq [Convert]::ToBase64String($bytes)) { return }
    }
    [IO.File]::WriteAllBytes($File, $bytes)
}

$files = @(Get-ChildItem -Path (Join-Path $DataDir '*\storage\settings\settings.xml') -ErrorAction SilentlyContinue)
$launcher = Join-Path $LauncherDir 'launcher.txt'
$overlay = Join-Path $LauncherDir 'overlay.txt'
if ($Undo) {
    foreach ($f in $files) { Restore-Original $f.FullName }
    Restore-Original $launcher
    Restore-Original $overlay
    Write-Host 'RX 6000 first-run settings restored (backups retained).'
    return
}
if ($files.Count -eq 0) { throw "No settings.xml under $DataDir. Play into the world once, quit, then retry." }
if (-not $VramTier) {
    # AdapterRAM is a 32-bit WMI field: it truncates on modern 8+ GB cards.
    # Identify known desktop models instead; never silently choose an iGPU or
    # guess on multi-RX systems, a generic driver name, or the 10 GB RX 6700.
    $cards = @(Get-CimInstance Win32_VideoController | Where-Object {
        $_.PNPDeviceID -match 'VEN_1002' -and $_.Name -match 'RX\s+6\d{3}'
    })
    if ($cards.Count -ne 1) { throw 'Cannot select one RX 6000 adapter. Pass -VramTier 8, 12, or 16 explicitly.' }
    $name = $cards[0].Name
    if ($name -match 'RX\s+(6600|6650)\b') { $VramTier = 8 }
    elseif ($name -match 'RX\s+(6700|6750)\s*XT\b') { $VramTier = 12 }
    elseif ($name -match 'RX\s+(6800|6900|6950)\b') { $VramTier = 16 }
    else { throw "Unknown VRAM tier for $name. Pass -VramTier explicitly (mobile/OEM boards may differ)." }
}

$lod = @{8='0.300000'; 12='0.350000'; 16='0.450000'}[$VramTier]
$grass = @{8='0.350000'; 12='0.450000'; 16='0.500000'}[$VramTier]
$values = [ordered]@{
    lodScale = $lod
    smallCullThreshold = '2.500000'
    vehicleLodBias = '0.500000'
    grassLod = $grass
    shadowParticleShadows = 'false'
    shadowAlphaTintedShadows = 'false'
}
# Validate all title files before modifying any. No invented XML keys.
$pending = @{}
foreach ($f in $files) {
    $text = [IO.File]::ReadAllText($f.FullName)
    $xml = [xml]$text
    foreach ($key in $values.Keys) {
        $nodes = @($xml.SelectNodes("//${key}[@value]"))
        # Braces keep PowerShell from interpreting the following '[' as part of the variable.
        if ($nodes.Count -eq 0) { throw "Missing $key in $($f.FullName); no files changed." }
        $pattern = '(<' + [regex]::Escape($key) + '\s+value=")[^"]*("\s*/>)'
        if (-not [regex]::IsMatch($text, $pattern)) { throw "Unsupported XML layout for $key; no files changed." }
        $value = $values[$key]
        $text = [regex]::Replace($text, $pattern, "`${1}$value`${2}")
    }
    $pending[$f.FullName] = $text
}

New-Item -ItemType Directory -Path $LauncherDir -Force | Out-Null
foreach ($file in @($launcher, $overlay) + @($pending.Keys)) { Save-Original $file }
$own = if (Test-Path -LiteralPath $launcher) { [IO.File]::ReadAllText($launcher) } else { '' }
$menu = if (Test-Path -LiteralPath $overlay) { [IO.File]::ReadAllText($overlay) } else { '' }
# Merge launch overrides by name; preserve unrelated advanced settings. Only
# launcher files are changed: no machine/user-wide environment variables.
$overrides = [ordered]@{}
$match = [regex]::Match($own, '(?m)^extra=([^\r\n]*)')
foreach ($entry in ($match.Groups[1].Value -split ';')) {
    if ($entry -match '^\s*(VICTORY_[A-Za-z0-9_]+)\s*=(.*)$') { $overrides[$Matches[1].ToUpperInvariant()] = $Matches[2].Trim() }
}
$quality = 'directionalShadowQuality=1,localShadowQuality=1,volumetricsQuality=2,volumetricsRaymarchQuality=0,waterQuality=2,decalQuality=1,computeScratchQuality=1'
$rdna2 = [ordered]@{
    VICTORY_CARD_AWAKE='0'; VICTORY_TITLE_QUALITY=$quality
    VICTORY_LOD_SCALE=$lod; VICTORY_SMALL_CULL='2.5'
    VICTORY_TITLE_STREAM_RING=(@{8='24';12='32';16='32'}[$VramTier]); VICTORY_TITLE_TEX_JOB_CAPS='2'
    VICTORY_TITLE_TEX_POOL_MB=(@{8='3072';12='4096';16='5120'}[$VramTier])
    VICTORY_SOFT_PAGES='1'; VICTORY_RESIDENCY_LIMITED='1'; VICTORY_VRAM_RESERVE='1'
    VICTORY_WINDOWS_BAR_MB=(@{8='256';12='512';16='1024'}[$VramTier])
    VICTORY_ROOT_REACH_KB='1024'; VICTORY_FSR_VERSION='3'; VICTORY_FRAMEGEN_VERSION='3'
    VICTORY_FRAMEGEN_HUDLESS='1'; VICTORY_FSR_4K='balanced'; VICTORY_FSR_FRAMEGEN='1'
    VICTORY_DLSS5='0'; VICTORY_DLSS='0'; VICTORY_DLSS_FRAMEGEN='0'
}
foreach ($key in $rdna2.Keys) { $overrides[$key] = $rdna2[$key] }
$extra = ($overrides.Keys | ForEach-Object { "$_=$($overrides[$_])" }) -join ';'
$own = Set-Line $own 'extra' $extra
$own = Set-Line $own 'threads' 'auto'
$own = Set-Line $own 'framegen_3' '1'
$own = Set-Line $own 'stream' '1'
$own = Set-Line $own 'soft' '1'
$menu = Set-Line $menu 'fsr_profile' 'balanced'
$menu = Set-Line $menu 'fsr_version' '3'
$menu = Set-Line $menu 'fsr_framegen' '1'
$menu = Set-Line $menu 'dlss5_scale' '0'
foreach ($file in $pending.Keys) { Write-Settings $file $pending[$file] }
Write-Settings $launcher $own
Write-Settings $overlay $menu
Write-Host "RX 6000 settings written ($VramTier GB tier). Launcher overrides: $extra" -ForegroundColor Green
