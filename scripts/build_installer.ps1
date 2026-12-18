# 编译 Din Windows 安装包（Inno Setup 6）并生成 SHA-256 校验文件
param(
    [string]$Version = "",
    [string]$ExePath = "dist/din.exe",
    [string]$OutDir = "dist"
)

$ErrorActionPreference = "Stop"

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path

if ([string]::IsNullOrWhiteSpace($Version)) {
    $cargoToml = Get-Content -LiteralPath (Join-Path $repoRoot "Cargo.toml") -Raw -Encoding utf8
    if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
        $Version = $Matches[1]
    } else {
        throw "无法从 Cargo.toml 解析版本号"
    }
}
$Version = $Version.Trim().TrimStart('v')

$resolvedExe = if ([System.IO.Path]::IsPathRooted($ExePath)) {
    $ExePath
} else {
    Join-Path $repoRoot $ExePath
}
if (-not (Test-Path -LiteralPath $resolvedExe)) {
    throw "未找到待打包的可执行文件: $resolvedExe"
}
$resolvedExe = (Resolve-Path -LiteralPath $resolvedExe).Path

$resolvedOutDir = if ([System.IO.Path]::IsPathRooted($OutDir)) {
    $OutDir
} else {
    Join-Path $repoRoot $OutDir
}
New-Item -ItemType Directory -Force -Path $resolvedOutDir | Out-Null

function Find-IsccExe {
    $cmd = Get-Command iscc -ErrorAction SilentlyContinue
    if ($cmd -and (Test-Path -LiteralPath $cmd.Source)) {
        return $cmd.Source
    }
    foreach ($candidate in @(
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "C:\Program Files\Inno Setup 6\ISCC.exe"
    )) {
        if (Test-Path -LiteralPath $candidate) {
            return $candidate
        }
    }
    return $null
}

$iscc = Find-IsccExe
if (-not $iscc) {
    throw "未找到 Inno Setup 6 编译器 (ISCC.exe)，请先安装 Inno Setup 6"
}

$isccDir = Split-Path -Parent $iscc
$chineseIsl = $null
foreach ($rel in @("Languages\ChineseSimplified.isl", "Languages\Unofficial\ChineseSimplified.isl")) {
    $cand = Join-Path $isccDir $rel
    if (Test-Path -LiteralPath $cand) {
        $chineseIsl = $cand
        break
    }
}

$issPath = Join-Path $repoRoot "installer\din.iss"
$baseName = "Din-Setup-v$Version-x64"
$args = @(
    "/DAppVersion=$Version",
    "/DSourceExe=$resolvedExe",
    "/DOutputDir=$resolvedOutDir",
    "/DOutputBaseFilename=$baseName"
)
if ($chineseIsl) {
    $args += "/DChineseIsl=$chineseIsl"
}
$args += $issPath

Write-Host "==> 编译 Windows 安装包 ($baseName.exe)..." -ForegroundColor Cyan
& $iscc @args
if ($LASTEXITCODE -ne 0) {
    throw "ISCC 编译安装包失败，退出码: $LASTEXITCODE"
}

$setupPath = Join-Path $resolvedOutDir "$baseName.exe"
if (-not (Test-Path -LiteralPath $setupPath)) {
    throw "未找到生成的安装包: $setupPath"
}

$hash = (Get-FileHash -LiteralPath $setupPath -Algorithm SHA256).Hash.ToLowerInvariant()
$shaPath = "$setupPath.sha256"
"$hash  $baseName.exe" | Set-Content -LiteralPath $shaPath -Encoding ascii

$sizeMb = [Math]::Round((Get-Item -LiteralPath $setupPath).Length / 1MB, 2)
Write-Host "安装包构建完成: $setupPath ($sizeMb MB)" -ForegroundColor Green
