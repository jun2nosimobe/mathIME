# mathIME (試作) を登録する。取り消すときは -Remove を付ける。
#   powershell -ExecutionPolicy Bypass -File tools\install.ps1
#   powershell -ExecutionPolicy Bypass -File tools\install.ps1 -Remove
#
# すること (管理者の確認が 1 回出る)
#   Program Files\mathIME                       DLL を置く (ストアアプリからも読めるように、ここに置く)。入力方式のアイコン (数) は DLL が登録のときに隣に作る
#   HKLM の CLSID・CTF\TIP・Software\mathIME    Windows への登録 (DLL が自分で書く)
#   %LOCALAPPDATA%\mathIME                      変換する側の exe を置く。辞書と設定は、このフォルダのものを使う
#                                                (配った形では、辞書と設定も exe の隣に置く。自分の語と、直した設定は上書きしない)
#   入力方式の一覧                                日本語に 1 つ足す。既定の入力方式は変えない
#   スタートメニュー                              「mathIME の設定」を足す
#   HKCU\Software\mathIME                       今のモード (数学・日常)。exe が書き、DLL が読む。-Remove で消す
# 前の名前 (mathkeyboard) で入れたものがあれば、自分の語と設定を移して、残りは片付ける。
param([switch]$Remove, [switch]$Elevated, [string]$Server)
$ErrorActionPreference = 'Stop'

$system = Join-Path $env:ProgramFiles 'mathIME'
$dll = Join-Path $system 'mathime_tip.dll'
$user = Join-Path $env:LOCALAPPDATA 'mathIME'
$exe = Join-Path $user 'mathime.exe'
# 配った形 (tools/package.ps1 で作る) では、作ったものがこのスクリプトの隣にある
$packaged = Test-Path (Join-Path $PSScriptRoot 'mathime.exe')
$built = if ($packaged) { $PSScriptRoot } else { Join-Path $PSScriptRoot '..\target\release' }
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'mathIME の設定.lnk'
$tip = '0x0411:{F6038CD2-4739-4A9C-9CE9-F96B69A5C8F0}{F2C84B94-359E-449E-84CF-7EDA93F5ABEB}'

# 前の名前で入れたもの
$oldSystem = Join-Path $env:ProgramFiles 'mathkeyboard'
$oldUser = Join-Path $env:LOCALAPPDATA 'mathkeyboard'
$oldExe = Join-Path $oldUser 'mathkeyboard.exe'
$oldShortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'mathkeyboard の設定.lnk'

function Invoke-Registration([string[]]$Options) {
    $process = Start-Process regsvr32 -ArgumentList (@('/s') + $Options + "`"$dll`"") -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "regsvr32: $($process.ExitCode)" }
}

# 使われている DLL は消せないが、名前は変えられる。前に変えたものは、もう使われていなければ消す
function Clear-Dll([string]$Folder, [string]$Name) {
    $file = Join-Path $Folder $Name
    if (Test-Path $file) { Rename-Item $file ("old-{0}.dll" -f (Get-Date).Ticks) }
    Get-ChildItem $Folder -Filter 'old-*.dll' -ErrorAction SilentlyContinue | ForEach-Object {
        try { Remove-Item $_.FullName -ErrorAction Stop } catch { }
    }
}

# 前の名前の DLL とアイコンと登録の控え。使われている DLL は、アプリを閉じた後の次の実行で消える
function Clear-OldSystem {
    if (Test-Path $oldSystem) {
        Clear-Dll $oldSystem 'mathkeyboard_tip.dll'
        Remove-Item (Join-Path $oldSystem 'mathkeyboard.ico') -ErrorAction SilentlyContinue
        if (-not (Get-ChildItem $oldSystem)) { Remove-Item $oldSystem }
    }
    if (Test-Path 'HKLM:\Software\mathkeyboard') { Remove-Item 'HKLM:\Software\mathkeyboard' -Recurse }
}

if ($Elevated) {
    try {
        if ($Remove) {
            if (Test-Path $dll) { Invoke-Registration '/u' }
            Clear-Dll $system 'mathime_tip.dll'
            if ((Test-Path $system) -and -not (Get-ChildItem $system)) { Remove-Item $system }
        } else {
            New-Item -ItemType Directory -Force $system | Out-Null
            Clear-Dll $system 'mathime_tip.dll'
            Copy-Item (Join-Path $built 'mathime_tip.dll') $dll
            New-Item 'HKLM:\Software\mathIME' -Force | Out-Null
            Set-ItemProperty 'HKLM:\Software\mathIME' Server $Server
            Invoke-Registration @()
        }
        Clear-OldSystem
        exit 0
    } catch {
        Write-Host $_
        Start-Sleep 5
        exit 1
    }
}

Add-Type -Namespace Mk -Name Native -MemberDefinition '[DllImport("input.dll", CharSet = CharSet.Unicode)] public static extern bool InstallLayoutOrTip(string tip, uint flags);'

function Stop-Server {
    Get-Process mathime, mathkeyboard -ErrorAction SilentlyContinue | Where-Object { $_.Path -in @($exe, $oldExe) } | Stop-Process -Force
    Start-Sleep -Milliseconds 300
}

function Invoke-Elevated([string]$Options) {
    $arguments = "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" -Elevated $Options"
    $process = Start-Process powershell -Verb RunAs -WindowStyle Hidden -ArgumentList $arguments -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "管理者での作業に失敗しました ($($process.ExitCode))" }
}

# 前の名前のフォルダから、自分の語と設定を移す (新しい方にあるものは上書きしない)。残りは消す
function Move-OldUser {
    if (Test-Path $oldShortcut) { Remove-Item $oldShortcut }
    if (-not (Test-Path $oldUser)) { return }
    foreach ($part in 'data\words.tsv', 'settings') {
        $from = Join-Path $oldUser $part
        if (-not (Test-Path $from)) { continue }
        Get-ChildItem $from -Recurse -File | ForEach-Object {
            $to = Join-Path $user $_.FullName.Substring($oldUser.Length + 1)
            if (-not (Test-Path $to)) {
                New-Item -ItemType Directory -Force (Split-Path $to) | Out-Null
                Copy-Item $_.FullName $to
            }
        }
    }
    try { Remove-Item $oldUser -Recurse -Force } catch { Write-Output "前のフォルダの一部を消せませんでした (後で手で消せます): $oldUser" }
    Write-Output "前の名前 (mathkeyboard) のフォルダから、自分の語と設定を移しました: $user"
}

# 0.1.5 から: モードを替えるキーの無い、前からのキーの割り当てに、かな キーを足す (かな に別の働きがあれば足さない)
function Add-NewKeys {
    $keys = Join-Path $user 'settings\keys.tsv'
    if (-not (Test-Path $keys)) { return }
    # 後から足した働き。働きもキーもまだ使っていなければ足す
    foreach ($pair in @(@('かな', 'モードを替える'), @('Tab', '予測'))) {
        $text = [IO.File]::ReadAllText($keys)
        $key, $action = $pair
        if ($text -match "(?m)\t$action\s*$" -or $text -match "(?m)^$key\t") { continue }
        if (-not $text.EndsWith("`n")) { $text += "`n" }
        [IO.File]::WriteAllText($keys, $text + "$key`t$action`n", (New-Object Text.UTF8Encoding $false))
        Write-Output "キーの割り当てに「$key → $action」を足しました"
    }
}

# 自分の語と設定は、入れ直したときのために残す
function Clear-User([string]$Folder) {
    if (-not (Test-Path $Folder)) { return }
    $kept = @('data\words.tsv', 'settings') | ForEach-Object { Join-Path $Folder $_ } | Where-Object { Test-Path $_ }
    Get-ChildItem $Folder -Recurse -File | Where-Object { $f = $_.FullName; -not ($kept | Where-Object { $f.StartsWith($_) }) } | Remove-Item -Force
    Get-ChildItem $Folder -Recurse -Directory -ErrorAction SilentlyContinue | Sort-Object { $_.FullName.Length } -Descending | Where-Object { -not (Get-ChildItem $_.FullName) } | Remove-Item
    if (-not (Get-ChildItem $Folder)) { Remove-Item $Folder }
}

if ($Remove) {
    [void][Mk.Native]::InstallLayoutOrTip($tip, 1)
    Invoke-Elevated '-Remove'
    Stop-Server
    foreach ($link in $shortcut, $oldShortcut) { if (Test-Path $link) { Remove-Item $link } }
    Clear-User $user
    Clear-User $oldUser
    # exe が覚えたモード
    if (Test-Path 'HKCU:\Software\mathIME') { Remove-Item 'HKCU:\Software\mathIME' -Recurse }
    Write-Output '取り消しました。'
    foreach ($folder in $user, $oldUser) { if (Test-Path $folder) { Write-Output "自分の語と設定は残しました: $folder" } }
} else {
    if (-not $packaged) {
        # テストの後の DLL は部品の組が少し違うので、いつも同じ作り方で作り直す
        & (Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe') build --release --quiet --manifest-path (Join-Path $PSScriptRoot '..\Cargo.toml')
        if ($LASTEXITCODE -ne 0) { throw 'ビルドに失敗しました' }
    }
    # DLL が同じなら、管理者の作業は要らない。アプリを開き直す必要もない
    $new = Join-Path $built 'mathime_tip.dll'
    $same = (Test-Path $dll) -and (Get-FileHash $dll).Hash -eq (Get-FileHash $new).Hash
    if (-not $same) { Invoke-Elevated "-Server `"$exe`"" }
    Stop-Server
    New-Item -ItemType Directory -Force $user | Out-Null
    Move-OldUser
    Copy-Item (Join-Path $built 'mathime.exe') $exe
    if ($packaged) {
        New-Item -ItemType Directory -Force (Join-Path $user 'data'), (Join-Path $user 'settings') | Out-Null
        Copy-Item (Join-Path $built 'data\base.dict'), (Join-Path $built 'data\daily.dict') (Join-Path $user 'data')
        # 0.2.0 までの修飾付きの語の表を、直さずに使っていれば、新しいものに替える (打つだけで修飾が付く + の印は 0.3.0 から)
        $accents = Join-Path $user 'settings\accents.tsv'
        if ((Test-Path $accents) -and (Get-FileHash $accents).Hash -eq '547E9E5B827A7E00C4F2C7DEAB78CF83413772ED3E1C8918E6F0878E8BF07269') { Remove-Item $accents }
        # 設定は、まだ無いものだけ置く (直したものを上書きしない)
        Get-ChildItem (Join-Path $built 'settings') -File | Where-Object { -not (Test-Path (Join-Path $user "settings\$($_.Name)")) } | Copy-Item -Destination (Join-Path $user 'settings')
    }
    Add-NewKeys
    if (-not [Mk.Native]::InstallLayoutOrTip($tip, 0)) { throw '入力方式の一覧に足せませんでした' }
    # スタートメニューから設定の窓を開けるように
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
    $link.TargetPath = $exe
    $link.Arguments = '--settings'
    $link.Save()
    Write-Output '登録しました。Win+Space で選べます。'
    $using = Get-Process | Where-Object { try { $_.Modules.FileName -like "$system\*" -or $_.Modules.FileName -like "$oldSystem\*" } catch { } } | ForEach-Object ProcessName | Sort-Object -Unique
    if ($using -and -not $same) { Write-Output "開き直すと新しくなるアプリ: $($using -join ', ')" }
}
