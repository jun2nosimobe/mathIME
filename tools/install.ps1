# mathkeyboard (試作) を登録する。取り消すときは -Remove を付ける。
#   powershell -ExecutionPolicy Bypass -File tools\install.ps1
#   powershell -ExecutionPolicy Bypass -File tools\install.ps1 -Remove
#
# すること (管理者の確認が 1 回出る)
#   Program Files\mathkeyboard                  DLL を置く (ストアアプリからも読めるように、ここに置く)。入力方式のアイコン (数) は DLL が登録のときに隣に作る
#   HKLM の CLSID・CTF\TIP・Software\mathkeyboard   Windows への登録 (DLL が自分で書く)
#   %LOCALAPPDATA%\mathkeyboard                 変換する側の exe を置く。辞書と設定は、このフォルダのものを使う
#                                                (配った形では、辞書と設定も exe の隣に置く。自分の語と、直した設定は上書きしない)
#   入力方式の一覧                                日本語に 1 つ足す。既定の入力方式は変えない
#   スタートメニュー                              「mathkeyboard の設定」を足す
param([switch]$Remove, [switch]$Elevated, [string]$Server)
$ErrorActionPreference = 'Stop'

$system = Join-Path $env:ProgramFiles 'mathkeyboard'
$dll = Join-Path $system 'mathkeyboard_tip.dll'
$user = Join-Path $env:LOCALAPPDATA 'mathkeyboard'
$exe = Join-Path $user 'mathkeyboard.exe'
# 配った形 (tools/package.ps1 で作る) では、作ったものがこのスクリプトの隣にある
$packaged = Test-Path (Join-Path $PSScriptRoot 'mathkeyboard.exe')
$built = if ($packaged) { $PSScriptRoot } else { Join-Path $PSScriptRoot '..\target\release' }
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'mathkeyboard の設定.lnk'
$tip = '0x0411:{F6038CD2-4739-4A9C-9CE9-F96B69A5C8F0}{F2C84B94-359E-449E-84CF-7EDA93F5ABEB}'

function Invoke-Registration([string[]]$Options) {
    $process = Start-Process regsvr32 -ArgumentList (@('/s') + $Options + "`"$dll`"") -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "regsvr32: $($process.ExitCode)" }
}

# 使われている DLL は消せないが、名前は変えられる。前に変えたものは、もう使われていなければ消す
function Clear-Dll {
    if (Test-Path $dll) { Rename-Item $dll ("old-{0}.dll" -f (Get-Date).Ticks) }
    Get-ChildItem $system -Filter 'old-*.dll' -ErrorAction SilentlyContinue | ForEach-Object {
        try { Remove-Item $_.FullName -ErrorAction Stop } catch { }
    }
}

if ($Elevated) {
    try {
        if ($Remove) {
            if (Test-Path $dll) { Invoke-Registration '/u' }
            Clear-Dll
            if ((Test-Path $system) -and -not (Get-ChildItem $system)) { Remove-Item $system }
        } else {
            New-Item -ItemType Directory -Force $system | Out-Null
            Clear-Dll
            Copy-Item (Join-Path $built 'mathkeyboard_tip.dll') $dll
            New-Item 'HKLM:\Software\mathkeyboard' -Force | Out-Null
            Set-ItemProperty 'HKLM:\Software\mathkeyboard' Server $Server
            Invoke-Registration @()
        }
        exit 0
    } catch {
        Write-Host $_
        Start-Sleep 5
        exit 1
    }
}

Add-Type -Namespace Mk -Name Native -MemberDefinition '[DllImport("input.dll", CharSet = CharSet.Unicode)] public static extern bool InstallLayoutOrTip(string tip, uint flags);'

function Stop-Server {
    Get-Process mathkeyboard -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | Stop-Process -Force
    Start-Sleep -Milliseconds 300
}

function Invoke-Elevated([string]$Options) {
    $arguments = "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" -Elevated $Options"
    $process = Start-Process powershell -Verb RunAs -WindowStyle Hidden -ArgumentList $arguments -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "管理者での作業に失敗しました ($($process.ExitCode))" }
}

if ($Remove) {
    [void][Mk.Native]::InstallLayoutOrTip($tip, 1)
    Invoke-Elevated '-Remove'
    Stop-Server
    if (Test-Path $shortcut) { Remove-Item $shortcut }
    # 自分の語と設定は、入れ直したときのために残す
    $kept = @('data\words.tsv', 'settings') | ForEach-Object { Join-Path $user $_ } | Where-Object { Test-Path $_ }
    if (Test-Path $user) { Get-ChildItem $user -Recurse -File | Where-Object { $f = $_.FullName; -not ($kept | Where-Object { $f.StartsWith($_) }) } | Remove-Item -Force }
    Get-ChildItem $user -Recurse -Directory -ErrorAction SilentlyContinue | Sort-Object { $_.FullName.Length } -Descending | Where-Object { -not (Get-ChildItem $_.FullName) } | Remove-Item
    if ((Test-Path $user) -and -not (Get-ChildItem $user)) { Remove-Item $user }
    Write-Output '取り消しました。'
    if (Test-Path $user) { Write-Output "自分の語と設定は残しました: $user" }
} else {
    if (-not $packaged) {
        # テストの後の DLL は部品の組が少し違うので、いつも同じ作り方で作り直す
        & (Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe') build --release --quiet --manifest-path (Join-Path $PSScriptRoot '..\Cargo.toml')
        if ($LASTEXITCODE -ne 0) { throw 'ビルドに失敗しました' }
    }
    # DLL が同じなら、管理者の作業は要らない。アプリを開き直す必要もない
    $new = Join-Path $built 'mathkeyboard_tip.dll'
    $same = (Test-Path $dll) -and (Get-FileHash $dll).Hash -eq (Get-FileHash $new).Hash
    if (-not $same) { Invoke-Elevated "-Server `"$exe`"" }
    Stop-Server
    New-Item -ItemType Directory -Force $user | Out-Null
    Copy-Item (Join-Path $built 'mathkeyboard.exe') $exe
    if ($packaged) {
        New-Item -ItemType Directory -Force (Join-Path $user 'data'), (Join-Path $user 'settings') | Out-Null
        Copy-Item (Join-Path $built 'data\base.dict') (Join-Path $user 'data\base.dict')
        # 設定は、まだ無いものだけ置く (直したものを上書きしない)
        Get-ChildItem (Join-Path $built 'settings') -File | Where-Object { -not (Test-Path (Join-Path $user "settings\$($_.Name)")) } | Copy-Item -Destination (Join-Path $user 'settings')
    }
    if (-not [Mk.Native]::InstallLayoutOrTip($tip, 0)) { throw '入力方式の一覧に足せませんでした' }
    # スタートメニューから設定の窓を開けるように
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
    $link.TargetPath = $exe
    $link.Arguments = '--settings'
    $link.Save()
    Write-Output '登録しました。Win+Space で選べます。'
    $using = Get-Process | Where-Object { try { $_.Modules.FileName -like "$system\*" } catch { } } | ForEach-Object ProcessName | Sort-Object -Unique
    if ($using -and -not $same) { Write-Output "開き直すと新しくなるアプリ: $($using -join ', ')" }
}
