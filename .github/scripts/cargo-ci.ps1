# Keep Cargo's output/exit status, and expose bounded check annotations when
# Actions log archives cannot be downloaded. Report mode also works after a
# step timeout: failed/interrupted logs remain in the runner's temp directory.
[CmdletBinding(DefaultParameterSetName = 'Run')]
param(
    [Parameter(Mandatory = $true, ParameterSetName = 'Run')][string[]]$CargoArguments,
    [Parameter(Mandatory = $true, ParameterSetName = 'Report')][switch]$Report
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$job = if ($env:GITHUB_JOB) { $env:GITHUB_JOB } else { 'local' }
$log = Join-Path ([System.IO.Path]::GetTempPath()) ("victory-cargo-{0}.log" -f $job)

function Write-CargoDiagnostic {
    if (!(Test-Path -LiteralPath $log)) { return }
    $tail = (Get-Content -LiteralPath $log -Tail 180) -join "`n"
    $tail = $tail -replace '\x1b\[[0-9;]*m', ''
    if ($tail.Length -gt 24000) { $tail = $tail.Substring($tail.Length - 24000) }
    # GitHub truncates annotation messages at 4096 characters. Publish the
    # last chunk first so the actual failure survives annotation limits.
    for ($end = $tail.Length; $end -gt 0; $end -= 3000) {
        $start = [Math]::Max(0, $end - 3000)
        $chunk = $tail.Substring($start, $end - $start)
        $chunk = $chunk.Replace('%', '%25').Replace("`r", '%0D').Replace("`n", '%0A')
        Write-Output "::error title=Cargo diagnostic excerpt ending at ${end}::$chunk"
    }
}

if ($Report) {
    Write-CargoDiagnostic
    exit 0
}

$code = $null
try {
    & cargo @CargoArguments 2>&1 | Tee-Object -FilePath $log
    $code = $LASTEXITCODE
    if ($code -ne 0) {
        Write-CargoDiagnostic
    } else {
        Select-String -LiteralPath $log -Pattern 'test shader_cache::tests::(external_pack_append_is_a_hit_without_a_local_write|lookup_imports_complete_records_but_does_not_truncate_a_partial_tail) \.\.\. ok' |
            ForEach-Object { Write-Output ("::notice title=Shader cache regression passed::{0}" -f $_.Line.Trim()) }
    }
    exit $code
} finally {
    if ($null -ne $code -and $code -eq 0) {
        Remove-Item -LiteralPath $log -Force -ErrorAction SilentlyContinue
    }
}
