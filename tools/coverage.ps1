#Requires -Version 7.0
# Instrumented suite for Windows. Use the same LLVM major version as rustc.
[CmdletBinding()]
param(
    [string]$OutputDirectory = (Join-Path $PSScriptRoot '..\target\coverage'),
    [string]$BuildDirectory = (Join-Path $PSScriptRoot '..\target\coverage-build')
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$previous = @{}
foreach ($name in 'CARGO_TARGET_DIR','RUSTFLAGS','LLVM_PROFILE_FILE','CARGO_PROFILE_TEST_DEBUG') {
    $previous[$name] = [Environment]::GetEnvironmentVariable($name)
}
$out = [IO.Path]::GetFullPath($OutputDirectory)
$build = [IO.Path]::GetFullPath($BuildDirectory)
Push-Location -LiteralPath $repo
try {
    $llvm = (rustc -vV | Select-String 'LLVM version: (\d+)').Matches.Groups[1].Value
    foreach ($tool in 'llvm-profdata','llvm-cov') {
        $version = & $tool --version | Out-String
        if (!$llvm -or $version -notmatch "LLVM version $llvm\.") { throw "Install LLVM $llvm for this Rust compiler." }
    }
    $run = Join-Path $build ([guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $run, $out | Out-Null
    $env:CARGO_TARGET_DIR = $build
    $env:RUSTFLAGS = '-C target-feature=+crt-static -C instrument-coverage'
    $env:CARGO_PROFILE_TEST_DEBUG = '0'
    $env:LLVM_PROFILE_FILE = Join-Path $run '%p-%m.profraw'
    $json = cargo test --locked --tests --no-run --message-format=json-render-diagnostics
    if ($LASTEXITCODE) { throw 'Instrumented build failed.' }
    $objects = @()
    $count = 0
    foreach ($line in $json) {
        $item = $line | ConvertFrom-Json
        if (!$item.executable -or $item.target.kind[0] -notin 'lib','bin','test') { continue }
        # CLI integration tests also execute the non-test application binary.
        if ($item.target.kind[0] -ne 'test') { $objects += @('-object',$item.executable) }
        if (!$item.profile.test) { continue }
        $count++
        $output = & $item.executable --test-threads=3 | Out-String
        if ($LASTEXITCODE -or $output -notmatch 'test result: ok') {
            Write-Host $output
            throw "Tests failed for $($item.target.name)."
        }
        Write-Host ($output.Trim().Split([char]10)[-1])
    }
    $raw = @(Get-ChildItem -LiteralPath $run -File -Filter '*.profraw' | Select-Object -ExpandProperty FullName)
    if (!$count -or $raw.Count -lt $count) { throw 'Missing test profiles.' }
    $profile = Join-Path $run 'tests.profdata'
    & llvm-profdata merge -sparse @raw -o $profile
    if ($LASTEXITCODE) { throw 'Could not merge the test profiles.' }
    $lcov = Join-Path $out 'tests.lcov'
    & llvm-cov export @objects -format=lcov "-instr-profile=$profile" -sources src > $lcov
    if ($LASTEXITCODE) { throw 'Could not export test coverage.' }

    # Production line counts only. Inline test modules in this project are
    # always the last item in their file. UI tests have a separate source file.
    $source = (Resolve-Path src).Path + '\'
    $rows = foreach ($record in [IO.File]::ReadLines($lcov)) {
        if ($record.StartsWith('SF:')) {
            $path = $record.Substring(3).Replace('/','\')
            if (!$path.StartsWith($source,[StringComparison]::OrdinalIgnoreCase) -or $path.EndsWith('\ui\tests.rs')) {
                $path = $null
                continue
            }
            $cutoff = [int]::MaxValue
            $lines = [IO.File]::ReadAllLines($path)
            for ($i=0; $i -lt $lines.Length-1; $i++) {
                if ($lines[$i].Trim() -eq '#[cfg(test)]' -and $lines[$i+1].Trim() -eq 'mod tests {') {
                    $cutoff = $i + 1
                    break
                }
            }
            $covered = $total = 0
        } elseif ($path -and $record -match '^DA:(\d+),(\d+)' -and [int]$Matches[1] -lt $cutoff) {
            $total++
            if ([long]$Matches[2] -gt 0) { $covered++ }
        } elseif ($path -and $record -eq 'end_of_record' -and $total) {
            [pscustomobject]@{Module=$path.Substring($source.Length);Covered=$covered;Lines=$total;Percent=[Math]::Round(100*$covered/$total,1)}
        }
    }
    if (!$rows -or $rows.Module -notcontains 'engine.rs' -or $rows.Module -notcontains 'main.rs') {
        throw 'Missing library or application coverage. Use a separate BuildDirectory for each checkout.'
    }
    $all = ($rows | Measure-Object Lines -Sum).Sum
    $hit = ($rows | Measure-Object Covered -Sum).Sum
    $rows += [pscustomobject]@{Module='TOTAL';Covered=$hit;Lines=$all;Percent=[Math]::Round(100*$hit/$all,1)}
    $rows | Export-Csv -LiteralPath (Join-Path $out 'summary.csv')
    $rows | Format-Table -AutoSize
    # Only retire the raw profiles from this invocation after successful export.
    foreach ($item in $raw) { Remove-Item -LiteralPath $item }
    Remove-Item -LiteralPath $profile
    [IO.Directory]::Delete($run, $false)
} finally {
    foreach ($name in $previous.Keys) { [Environment]::SetEnvironmentVariable($name, $previous[$name]) }
    Pop-Location
}
