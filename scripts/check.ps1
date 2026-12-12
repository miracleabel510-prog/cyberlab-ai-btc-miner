# Run every check CI runs. Usage: .\scripts\check.ps1
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot -Parent)

function Step($name, [scriptblock]$cmd) {
    Write-Host "`n== $name" -ForegroundColor Cyan
    & $cmd
    if ($LASTEXITCODE -ne 0) { throw "$name failed" }
}

Push-Location apps\windows
try {
    if (-not (Test-Path node_modules)) { Step "npm install" { npm install } }
    Step "UI type-check and build" { npm run build }
} finally { Pop-Location }

Step "Rust tests" { cargo test --workspace }
Step "Clippy" { cargo clippy --workspace --all-targets -- -D warnings }
Step "Schema tests" { python tests\database\test_schema.py }

if (Get-Command cargo-audit -ErrorAction SilentlyContinue) {
    Step "Dependency audit (RustSec)" { cargo audit }
} else {
    Write-Host "`n(skipping cargo audit: install it with 'cargo install cargo-audit')" -ForegroundColor Yellow
}

Write-Host "`nAll checks passed." -ForegroundColor Green
