$ErrorActionPreference = 'Stop'

$repo = 'Morpic-Design-Development/MinNixIDE'
$asset = 'minnix-windows-x64.exe'
$base = "https://github.com/$repo/releases/latest/download"
$dir = if ($env:MINNIX_INSTALL_DIR) { $env:MINNIX_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\minnix' }
$tmp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString())
New-Item -ItemType Directory -Force -Path $tmp | Out-Null

try {
  Write-Host "Downloading $asset ..."
  Invoke-WebRequest -UseBasicParsing "$base/$asset" -OutFile (Join-Path $tmp 'minnix.exe')
  Invoke-WebRequest -UseBasicParsing "$base/SHA256SUMS" -OutFile (Join-Path $tmp 'SHA256SUMS')

  $line = Get-Content (Join-Path $tmp 'SHA256SUMS') | Where-Object { $_ -match " $([regex]::Escape($asset))$" }
  $expected = if ($line) { ($line -split ' ')[0].ToLower() } else { '' }
  $actual = (Get-FileHash (Join-Path $tmp 'minnix.exe') -Algorithm SHA256).Hash.ToLower()
  if (-not $expected -or $expected -ne $actual) { throw 'Checksum mismatch, install cancelled' }

  New-Item -ItemType Directory -Force -Path $dir | Out-Null
  Copy-Item (Join-Path $tmp 'minnix.exe') (Join-Path $dir 'minnix.exe') -Force

  $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
  if (-not (($userPath -split ';') -contains $dir)) {
    [Environment]::SetEnvironmentVariable('Path', ($userPath.TrimEnd(';') + ";$dir"), 'User')
    $env:Path += ";$dir"
    Write-Host "Added $dir to your PATH (open a new terminal if minnix is not found)"
  }
  Write-Host "Installed: $dir\minnix.exe"
  Write-Host 'Next: minnix login'
} finally {
  Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
