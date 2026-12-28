# 配る形にまとめる。target\package\mathIME-版\ と、その zip を作る。
#   powershell -ExecutionPolicy Bypass -File tools\package.ps1
# 中身: exe・DLL・辞書 (数学と日常)・打つときに読む設定 (キー・修飾付きの語。つづりの癖は無しで始める)・install.ps1・説明。
# 自分の語 (data\words.tsv) と評価の文 (tests\) は入れない。
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..')
$version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$out = Join-Path $root "target\package\mathIME-$version"

& (Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe') build --release --quiet --manifest-path (Join-Path $root 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'ビルドに失敗しました' }
# 辞書に個人情報が残っていないか (data\src\private.tsv の規則で見る。その表が無い PC では何もしない)
& python -X utf8 (Join-Path $root 'tools\scrub_private.py') --check (Join-Path $root 'data\base.dict') (Join-Path $root 'data\daily.dict') (Join-Path $root 'settings\keys.tsv') (Join-Path $root 'settings\accents.tsv') (Join-Path $root 'settings\names.tsv') (Join-Path $root 'settings\kana.tsv')
if ($LASTEXITCODE -ne 0) { throw '辞書に個人情報が残っています。tools\scrub_private.py を回して辞書を作り直してください' }

if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force (Join-Path $out 'data'), (Join-Path $out 'settings') | Out-Null
$release = Join-Path $root 'target\release'
Copy-Item (Join-Path $release 'mathime.exe'), (Join-Path $release 'mathime_tip.dll') $out
Copy-Item (Join-Path $root 'data\base.dict'), (Join-Path $root 'data\daily.dict') (Join-Path $out 'data')
foreach ($name in 'keys.tsv', 'accents.tsv', 'names.tsv', 'kana.tsv') { Copy-Item (Join-Path $root "settings\$name") (Join-Path $out 'settings') }
# つづりの癖は人によるので、配る形では癖なしで始める (設定の画面で選ぶ)
$habits = "# つづりの癖。つづり <TAB> コスト。0 なら普段使うつづり、大きいほど「日本語ではなさそう」と見る (読めなくはならない)。`n# 設定の画面 (トレイの「数」→ 設定) で選べる`n"
[IO.File]::WriteAllText((Join-Path $out 'settings\habits.tsv'), $habits, (New-Object Text.UTF8Encoding $false))
Copy-Item (Join-Path $root 'tools\install.ps1'), (Join-Path $root 'THIRD-PARTY.md') $out
Copy-Item -Recurse (Join-Path $root 'notices') $out
foreach ($name in 'LICENSE', 'docs\使い方.md') {
    $file = Join-Path $root $name
    if (Test-Path $file) { Copy-Item $file $out } else { Write-Warning "$name がまだありません" }
}
$zip = "$out.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path $out -DestinationPath $zip -CompressionLevel Optimal
'{0} ({1:N1} MB)' -f $zip, ((Get-Item $zip).Length / 1MB)
# リリースの説明に載せる (落とした zip が本物か、利用者が確かめられるように)
'SHA-256: {0}' -f (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLower()
