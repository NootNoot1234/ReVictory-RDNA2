# No Pester/module dependencies. Runs on Windows PowerShell 5.1 or pwsh.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$script = Join-Path (Split-Path $PSScriptRoot -Parent) 'scripts\rx6000-settings.ps1'
$fixture = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
function Assert([bool] $Condition, [string] $Message) {
    if (-not $Condition) { throw $Message }
}
function global:Get-CimInstance {
    param([string] $ClassName)
    if ($ClassName -ne 'Win32_VideoController') { throw 'Wrong CIM class' }
    [pscustomobject]@{Name='AMD Radeon RX 6800 XT'; PNPDeviceID='PCI\VEN_1002&DEV_73BF'; AdapterRAM=[uint32]0}
}
try {
    foreach ($tier in @(8, 12, 16, 0)) {
        $root = Join-Path $fixture $tier
        $data = Join-Path $root 'data'
        $launcherHome = Join-Path $root 'launcher'
        $xmlDir = Join-Path $data 'test-title\storage\settings'
        New-Item -ItemType Directory -Path $xmlDir, $launcherHome -Force | Out-Null
        $xmlFile = Join-Path $xmlDir 'settings.xml'
        $original = '<settings><lodScale value="1.0"/><smallCullThreshold value="1.0"/><vehicleLodBias value="1.0"/><grassLod value="1.0"/><shadowParticleShadows value="true"/><shadowAlphaTintedShadows value="true"/></settings>'
        [IO.File]::WriteAllText($xmlFile, $original)
        $launcher = Join-Path $launcherHome 'launcher.txt'
        $overlay = Join-Path $launcherHome 'overlay.txt'
        # Auto fixture also checks undo of files that did not exist at apply.
        if ($tier -ne 0) {
            $newline = if ($tier -eq 12) { "`r`n" } else { "`n" }
            [IO.File]::WriteAllText($launcher, "exe=D:\my game\game.exe${newline}extra=VICTORY_KEEP=7;VICTORY_DLSS5=1;VICTORY_WINDOWS_BAR_MB=4096${newline}")
            [IO.File]::WriteAllText($overlay, "fsr_version=4`ndlss5_scale=0.5`ncheats=0`n")
        }
        $ownBefore = if (Test-Path $launcher) { [IO.File]::ReadAllText($launcher) } else { $null }
        $menuBefore = if (Test-Path $overlay) { [IO.File]::ReadAllText($overlay) } else { $null }
        $argsForScript = @{DataDir=$data; LauncherDir=$launcherHome}
        if ($tier -ne 0) { $argsForScript.VramTier = $tier }
        & $script @argsForScript
        $appliedXml = [IO.File]::ReadAllText($xmlFile)
        $appliedOwn = [IO.File]::ReadAllText($launcher)
        $appliedMenu = [IO.File]::ReadAllText($overlay)
        $effectiveTier = if ($tier -eq 0) { 16 } else { $tier }
        $lod = @{8='0.300000';12='0.350000';16='0.450000'}[$effectiveTier]
        $bar = @{8='256';12='512';16='1024'}[$effectiveTier]
        Assert ($appliedXml.Contains("lodScale value=`"$lod`"")) "Wrong LOD for tier $tier"
        Assert ($appliedOwn.Contains("VICTORY_WINDOWS_BAR_MB=$bar")) "Wrong BAR cap for tier $tier"
        Assert ($appliedOwn.Contains('VICTORY_DLSS5=0')) 'Neural rendering must be off'
        Assert ($appliedOwn.Contains('VICTORY_RESIDENCY_LIMITED=1')) 'Limited residency missing'
        Assert ($appliedMenu.Contains('fsr_version=3')) 'FSR 3.1 must be selected'
        Assert ($appliedMenu.Contains('fsr_framegen=1')) 'Frame generation missing'
        if ($tier -ne 0) { Assert ($appliedOwn.Contains('VICTORY_KEEP=7')) 'Unrelated override lost' }
        if ($tier -ne 0) { Assert ($appliedOwn.Contains('exe=D:\my game\game.exe')) 'Game path changed' }
        Assert ($appliedMenu.Contains('cheats=0') -or $tier -eq 0) 'Unrelated menu setting lost'
        Assert ([regex]::Matches($appliedOwn, '(?m)^extra=').Count -eq 1) 'Duplicate extra lines'
        $extraLine = [regex]::Match($appliedOwn, '(?m)^extra=([^\r\n]*)').Groups[1].Value
        $keys = @($extraLine -split ';' | ForEach-Object { ($_ -split '=', 2)[0].ToUpperInvariant() })
        Assert (@($keys | Select-Object -Unique).Count -eq $keys.Count) 'Duplicate launch override keys'
        # Compare actual bytes (including BOM/newlines), not just decoded text.
        # A fixed timestamp catches needless rewrites without scheduler sleeps.
        $appliedBytes = @{}
        $stamp = [DateTime]::SpecifyKind([DateTime]'2001-02-03T04:05:06', [DateTimeKind]::Utc)
        foreach ($file in @($xmlFile, $launcher, $overlay)) {
            $appliedBytes[$file] = [Convert]::ToBase64String([IO.File]::ReadAllBytes($file))
            [IO.File]::SetLastWriteTimeUtc($file, $stamp)
        }
        foreach ($again in 1..2) {
            & $script @argsForScript
            foreach ($file in @($xmlFile, $launcher, $overlay)) {
                Assert ([Convert]::ToBase64String([IO.File]::ReadAllBytes($file)) -ceq $appliedBytes[$file]) "Apply $again changed bytes: $file"
                Assert ([IO.File]::GetLastWriteTimeUtc($file) -eq $stamp) "Apply $again rewrote unchanged file: $file"
            }
        }
        & $script @argsForScript -Undo
        Assert ([IO.File]::ReadAllText($xmlFile) -eq $original) 'XML undo did not restore original bytes'
        if ($tier -eq 0) {
            Assert (-not (Test-Path $launcher)) 'Undo should remove newly created launcher file'
            Assert (-not (Test-Path $overlay)) 'Undo should remove newly created overlay file'
        } else {
            Assert ([IO.File]::ReadAllText($launcher) -eq $ownBefore) 'Launcher undo mismatch'
            Assert ([IO.File]::ReadAllText($overlay) -eq $menuBefore) 'Overlay undo mismatch'
        }
    }
    # Invalid XML must fail before any settings files or backups are written.
    [IO.File]::WriteAllText($xmlFile, '<settings/>')
    $failed = $false
    try { & $script -DataDir $data -LauncherDir $launcherHome -VramTier 8 } catch { $failed = $true }
    Assert $failed 'Unknown XML layout was accepted'
    Assert ([IO.File]::ReadAllText($xmlFile) -eq '<settings/>') 'Invalid fixture was modified'
    Write-Host 'RX 6000 fixture tests passed.'
} finally {
    Remove-Item Function:\Get-CimInstance -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $fixture -Recurse -Force -ErrorAction SilentlyContinue
}
