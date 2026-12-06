param(
    [int]$DurationSeconds = 10,
    [int]$Concurrency = 100
)

$ErrorActionPreference = "Stop"
$BenchRoot = Split-Path -Parent $MyInvocation.MyCommand.Path

function Wait-ForServer {
    param([string]$Url, [int]$TimeoutSeconds = 20)
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        try {
            $resp = Invoke-WebRequest -Uri $Url -UseBasicParsing -TimeoutSec 2
            if ($resp.StatusCode -eq 200) { return $true }
        } catch {
            Start-Sleep -Milliseconds 250
        }
    }
    throw "Timeout esperando a $Url"
}

function Run-OhaJson {
    param([string[]]$OhaArgs)
    $raw = & oha @OhaArgs
    return ($raw | Out-String | ConvertFrom-Json)
}

function Measure-Framework {
    param(
        [string]$Name,
        [string]$WorkDir,
        [string]$ExePath,
        [string[]]$ArgList,
        [int]$Port
    )

    Write-Host "`n=== Benchmarking $Name (puerto $Port) ===" -ForegroundColor Cyan
    if ($ArgList -and $ArgList.Count -gt 0) {
        $proc = Start-Process -FilePath $ExePath -ArgumentList $ArgList -WorkingDirectory $WorkDir -PassThru -WindowStyle Hidden
    } else {
        $proc = Start-Process -FilePath $ExePath -WorkingDirectory $WorkDir -PassThru -WindowStyle Hidden
    }
    try {
        $pingUrl = "http://127.0.0.1:$Port/api/v1/bench/ping"
        $itemsUrl = "http://127.0.0.1:$Port/api/v1/bench/items"
        Wait-ForServer -Url $pingUrl | Out-Null

        # Validación funcional rápida (201 + 422)
        $validResp = Invoke-WebRequest -Uri $itemsUrl -Method Post -ContentType "application/json" -Body '{"title":"Bench Item","price_cents":2999}' -UseBasicParsing
        if ($validResp.StatusCode -ne 201) { throw "$Name devolvió $($validResp.StatusCode) en POST válido" }

        # Warmup
        & oha -z 2s -c 25 --no-tui $pingUrl | Out-Null

        # 1. GET /ping
        $pingRes = Run-OhaJson @("-z", "${DurationSeconds}s", "-c", "$Concurrency", "--output-format", "json", "--no-tui", $pingUrl)

        # 2. POST /items (JSON + Validación + SQLite INSERT)
        $postRes = Run-OhaJson @("-z", "${DurationSeconds}s", "-c", "$Concurrency", "-m", "POST", "-H", "Content-Type: application/json", "-d", '{"title":"Bench Item","price_cents":2999}', "--output-format", "json", "--no-tui", $itemsUrl)

        $proc.Refresh()
        $ramMb = [math]::Round($proc.WorkingSet64 / 1MB, 2)

        return [PSCustomObject]@{
            framework   = $Name
            ram_mb      = $ramMb
            ping_rps    = [math]::Round($pingRes.summary.requestsPerSec, 1)
            ping_p99_ms = [math]::Round($pingRes.latencyPercentiles.p99 * 1000, 2)
            post_rps    = [math]::Round($postRes.summary.requestsPerSec, 1)
            post_p99_ms = [math]::Round($postRes.latencyPercentiles.p99 * 1000, 2)
        }
    } finally {
        if ($proc -and !$proc.HasExited) {
            Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
        }
    }
}

$flowrustExe = Join-Path $BenchRoot "flowrust_app\.flowrust\generated\target\release\flowrust-app-generated.exe"
$dotnetExe = Join-Path $BenchRoot "dotnet_app\publish\BenchDotnet.exe"
$goExe = Join-Path $BenchRoot "go_app\bench_go.exe"
$fastapiPy = Join-Path $BenchRoot "fastapi_app\.venv\Scripts\python.exe"
$nodeExe = (Get-Command node).Source

$results = @()
$results += Measure-Framework -Name "FlowRust (Axum + SeaORM)" -WorkDir (Join-Path $BenchRoot "flowrust_app") -ExePath $flowrustExe -ArgList @() -Port 3101
if (Test-Path $dotnetExe) {
    $results += Measure-Framework -Name "C# (.NET 10 + EF Core)" -WorkDir (Join-Path $BenchRoot "dotnet_app\publish") -ExePath $dotnetExe -ArgList @() -Port 3104
}
if (Test-Path $goExe) {
    $results += Measure-Framework -Name "Go (Gin + GORM)" -WorkDir (Join-Path $BenchRoot "go_app") -ExePath $goExe -ArgList @() -Port 3105
}
$results += Measure-Framework -Name "Express + Zod (Node.js)" -WorkDir (Join-Path $BenchRoot "node_app") -ExePath $nodeExe -ArgList @("server.js") -Port 3103
$results += Measure-Framework -Name "FastAPI + Pydantic (Python)" -WorkDir (Join-Path $BenchRoot "fastapi_app") -ExePath $fastapiPy -ArgList @("-m", "uvicorn", "app:app", "--host", "127.0.0.1", "--port", "3102", "--log-level", "warning") -Port 3102

$outJson = Join-Path $BenchRoot "results.json"
$results | ConvertTo-Json -Depth 4 | Set-Content -Path $outJson -Encoding UTF8
$results | Format-Table -AutoSize
Write-Host "`nResultados guardados en $outJson" -ForegroundColor Green
