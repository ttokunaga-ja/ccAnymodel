# Installs the latest cc-anymodel release into %USERPROFILE%\.local\bin and adds
# that folder to the user's PATH. In PowerShell:
#
#   irm https://raw.githubusercontent.com/ttokunaga-ja/ccAnymodel/main/install.ps1 | iex
#
# After this, `cc-anymodel update` keeps it up to date.
#
# Run through iex, so it never calls exit: that would close the user's window.
& {
  $ErrorActionPreference = 'Stop'
  $base = 'https://github.com/ttokunaga-ja/ccAnymodel/releases/latest/download'
  $asset = 'cc-anymodel-windows-x64.exe'
  $bin = Join-Path $env:USERPROFILE '.local\bin'
  $exe = Join-Path $bin 'cc-anymodel.exe'

  # Smart App Control blocks unsigned programs, the relay's among them. 1: on.
  $policy = Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy' -ErrorAction SilentlyContinue
  if ($policy -and $policy.VerifiedAndReputablePolicyState -eq 1) {
    throw 'スマート アプリ コントロールがオンなので、Windows では動かせません。WSL の中で install.sh を使ってください: https://github.com/ttokunaga-ja/ccAnymodel#windows-での使い方'
  }
  if (-not (Get-Command claude.exe -ErrorAction SilentlyContinue)) {
    throw '先に Claude Code を入れてください（npm 版ではなく、irm https://claude.ai/install.ps1 | iex で入るもの）: https://code.claude.com/docs/en/setup'
  }

  $tmp = Join-Path ([IO.Path]::GetTempPath()) "cc-anymodel.$PID"
  New-Item -ItemType Directory -Force $tmp, $bin | Out-Null
  try {
    foreach ($name in $asset, 'SHA256SUMS') {
      curl.exe -fsSL -o "$tmp\$name" "$base/$name"
      if ($LASTEXITCODE -ne 0) { throw "$name をダウンロードできませんでした" }
    }
    $sha = [Security.Cryptography.SHA256]::Create()
    $hash = [BitConverter]::ToString($sha.ComputeHash([IO.File]::ReadAllBytes("$tmp\$asset"))).Replace('-', '')
    $listed = [IO.File]::ReadAllLines("$tmp\SHA256SUMS") -match "^$hash \s*\*?$([regex]::Escape($asset))$"
    if (-not $listed) { throw 'ダウンロードしたファイルのハッシュが一致しません' }
    $version = & "$tmp\$asset" -V
    try { Move-Item -LiteralPath "$tmp\$asset" $exe -Force } catch {
      throw "$exe を置き換えられません。動いている cc-anymodel を終了してから、もう一度実行してください"
    }
  } finally { Remove-Item -LiteralPath $tmp -Recurse -Force }
  Write-Host "インストールしました: $exe（$version）"

  if (-not (($env:Path -split ';') | Where-Object { $_.TrimEnd('\') -ieq $bin })) {
    # Read and written raw, so entries such as %USERPROFILE%\... stay unexpanded.
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
    try {
      $path = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
      $present = $path -split ';' | Where-Object { [Environment]::ExpandEnvironmentVariables($_).TrimEnd('\') -ieq $bin }
      if (-not $present) {
        $key.SetValue('Path', ((@($path.TrimEnd(';')) + $bin) -join ';').TrimStart(';'), 'ExpandString')
        # Setting any variable through .NET makes Windows tell running programs,
        # so terminals opened from now on see the new PATH.
        [Environment]::SetEnvironmentVariable('CC_ANYMODEL_INSTALL', '1', 'User')
        [Environment]::SetEnvironmentVariable('CC_ANYMODEL_INSTALL', $null, 'User')
        Write-Host "PATH に $bin を追加しました"
      }
    } finally { $key.Close() }
    $env:Path += ";$bin"
  }
  Write-Host '次は cc-anymodel init を実行してください'
}
