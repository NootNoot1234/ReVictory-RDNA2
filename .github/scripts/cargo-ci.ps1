# Keep the full Cargo output and exit status, and expose a bounded diagnostic
# through check annotations when downloading Actions log archives is unavailable.
param(
    [Parameter(Mandatory = $true)][string[]]$CargoArguments,
    [switch]$DiagnoseLongTests
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$log = Join-Path ([System.IO.Path]::GetTempPath()) ("victory-cargo-{0}.log" -f [guid]::NewGuid())
try {
    & cargo @CargoArguments 2>&1 | ForEach-Object {
        if ($DiagnoseLongTests -and "$_" -match '^test .+ has been running for over 60 seconds') {
            # Temporary investigation mode: fail visibly, never classify a
            # stalled test as passed. Normal CI leaves this switch disabled.
            Write-Host "::error title=Parallel test stall::$_"
            throw "Parallel test investigation: $_"
        }
        $_
    } | Tee-Object -FilePath $log
    $code = $LASTEXITCODE
    if ($code -ne 0) {
        $tail = (Get-Content -LiteralPath $log -Tail 180) -join "`n"
        # Remove terminal control sequences before creating a workflow command.
        $tail = $tail -replace '\x1b\[[0-9;]*m', ''
        if ($tail.Length -gt 24000) { $tail = $tail.Substring($tail.Length - 24000) }
        # Check annotations truncate messages at 4096 characters. Publish the
        # last chunk first so the actual failure survives annotation limits.
        for ($end = $tail.Length; $end -gt 0; $end -= 3000) {
            $start = [Math]::Max(0, $end - 3000)
            $chunk = $tail.Substring($start, $end - $start)
            $chunk = $chunk.Replace('%', '%25').Replace("`r", '%0D').Replace("`n", '%0A')
            Write-Output "::error title=Cargo diagnostic excerpt ending at ${end}::$chunk"
        }
    } else {
        Select-String -LiteralPath $log -Pattern 'test shader_cache::tests::(external_pack_append_is_a_hit_without_a_local_write|lookup_imports_complete_records_but_does_not_truncate_a_partial_tail) \.\.\. ok' |
            ForEach-Object { Write-Output ("::notice title=Shader cache regression passed::{0}" -f $_.Line.Trim()) }
    }
    exit $code
} finally {
    Remove-Item -LiteralPath $log -Force -ErrorAction SilentlyContinue
}
