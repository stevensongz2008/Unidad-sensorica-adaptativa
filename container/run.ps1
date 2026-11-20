# Construye y ejecuta SensorNode RS con Podman (preferido) o Docker en Windows.
$ErrorActionPreference = "Stop"
Set-Location (Resolve-Path (Join-Path $PSScriptRoot ".."))

$engine = $null
if (Get-Command podman -ErrorAction SilentlyContinue) { $engine = "podman" }
elseif (Get-Command docker -ErrorAction SilentlyContinue) { $engine = "docker" }
if (-not $engine) { throw "No se encontró Podman ni Docker. Instala Podman Desktop o Docker Desktop." }

Write-Host "==> Motor: $engine"
if ($engine -eq "podman") {
  & $engine build --format docker -t sensornode-web:0.2 -f container/Dockerfile .
} else {
  & $engine build -t sensornode-web:0.2 -f container/Dockerfile .
}

& $engine volume inspect sensornode-data *> $null
if ($LASTEXITCODE -ne 0) { & $engine volume create sensornode-data | Out-Null }

& $engine rm -f sensornode-web *> $null
& $engine run -d `
  --name sensornode-web `
  --restart=unless-stopped `
  -p 8080:8080 `
  -v sensornode-data:/data `
  -e SENSORNODE_DB=/data/sensornode.db `
  sensornode-web:0.2 | Out-Null

Write-Host "==> Listo: http://localhost:8080"
Start-Process "http://localhost:8080"
