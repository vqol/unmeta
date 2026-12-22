# builds unmeta and installs it on windows: the app + the command, and everything those need. run it again to update
#   irm https://raw.githubusercontent.com/vqol/unmeta/main/install.ps1 | iex
# or with the code next to it: powershell -ExecutionPolicy Bypass -File install.ps1 [-Small]
# small = without java, jadx and ghidra (2 GB, they make the source code)
# whatever's here already gets used and not downloaded again, unmeta too when it's the newest
# has to run on powershell 5.1, that's the one windows comes with. only plain ascii in here, it reads anything else wrong
param([switch]$Small)

# all in one function: half a download never runs, and stopping doesn't close the window it was pasted in
function Install-Unmeta([bool]$small, [string]$here) {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue' # its own progress bar makes downloads 10x slower
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $home_ = Join-Path $env:LOCALAPPDATA 'unmeta'
    $tools = Join-Path $home_ 'tools'
    $tmp = Join-Path $home_ 'tmp'
    $tar = Join-Path $env:SystemRoot 'System32\tar.exe' # not git's, that one can't do zips
    $notes = @(); $there = @()

    function Say($s) { Write-Host "  $s" }
    function Get-File($url, $to) {
        # the one built into windows, it tries again by itself
        & "$env:SystemRoot\System32\curl.exe" -fsSL --retry 3 -o $to $url
        if ($LASTEXITCODE) { throw "couldn't download $url" }
    }
    # a download that has to be exactly the file we expect, into its own folder
    function Get-Tool($name, $version, $url, $sum) {
        $to = Join-Path $tools $name; $mark = Join-Path $to '.unmeta-version'
        if ((Test-Path $mark) -and (Get-Content $mark) -eq $version) { return }
        Say "getting $name"
        $new = Join-Path $tmp $name; $zip = Join-Path $tmp "$name.zip"
        if (Test-Path $new) { Remove-Item -Recurse -Force $new }
        New-Item -ItemType Directory -Force $new, $tools | Out-Null
        Get-File $url $zip
        $got = (Get-FileHash -Algorithm SHA256 $zip).Hash
        if (-not $sum -or $got -ne $sum) { throw "$name isn't the file it should be: $got instead of $sum" }
        & $tar -xf $zip -C $new
        if ($LASTEXITCODE) { throw "couldn't unpack $name" }
        Remove-Item $zip
        # most have one folder with everything in it
        $in = @(Get-ChildItem -Force $new); $top = if ($in.Count -eq 1 -and $in[0].PSIsContainer) { $in[0].FullName } else { $new }
        Set-Content (Join-Path $top '.unmeta-version') $version
        if (Test-Path $to) { Remove-Item -Recurse -Force $to }
        Move-Item $top $to
    }
    function Get-Asset($repo, $tag, $like) {
        $h = @{ 'User-Agent' = 'unmeta-install' }
        if ($env:GITHUB_TOKEN) { $h.Authorization = "Bearer $env:GITHUB_TOKEN" }
        $a = (Invoke-RestMethod -Headers $h "https://api.github.com/repos/$repo/releases/tags/$tag").assets | Where-Object { $_.name -match $like } | Select-Object -First 1
        if (-not $a) { throw "$repo $tag has no file like that" }
        @{ url = $a.browser_download_url; sum = "$($a.digest)" -replace '^sha256:', '' }
    }
    # is version $a at least $b?
    function Newer($a, $b) { $m = [regex]::Match("$a", '^\d+(\.\d+)?'); $m.Success -and [version]($m.Value + $(if ($m.Groups[1].Success) { '' } else { '.0' })) -ge [version]$b }
    # a java that's here already. it has to be a whole jdk, ghidra compiles our script with it
    function Find-Java {
        $on = Get-Command java -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        foreach ($h in @("$tools\java", $env:JAVA_HOME, $(if ($on) { Split-Path (Split-Path $on.Source) }))) {
            if ($h -and (Test-Path "$h\bin\javac.exe") -and (Test-Path "$h\release")) {
                $v = [regex]::Match((Get-Content -Raw "$h\release"), 'JAVA_VERSION="([^"]*)"').Groups[1].Value
                if (Newer $v '25.0') { return $true }
            }
        }
        $false
    }
    function Find-Adb {
        if (Get-Command adb -CommandType Application -ErrorAction SilentlyContinue) { return $true }
        foreach ($d in $env:ANDROID_HOME, $env:ANDROID_SDK_ROOT, "$env:LOCALAPPDATA\Android\Sdk") { if ($d -and (Test-Path "$d\platform-tools\adb.exe")) { return $true } }
        Test-Path "$tools\adb\adb.exe"
    }
    function Find-Ghidra { ($env:GHIDRA_INSTALL_DIR -and (Test-Path "$env:GHIDRA_INSTALL_DIR\support\analyzeHeadless.bat")) -or (Test-Path "$tools\ghidra\support\analyzeHeadless.bat") }
    function Find-Jadx { ($env:JADX -and (Test-Path $env:JADX)) -or (Test-Path "$tools\jadx\bin\jadx.bat") -or (Get-Command jadx.bat -CommandType Application -ErrorAction SilentlyContinue) }

    # microsoft's compiler, with the windows parts it needs. rust can't build without it
    function Find-Compiler {
        $w = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
        if (Test-Path $w) { & $w -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath }
    }

    Write-Host ''; Write-Host '  unmeta' -ForegroundColor Cyan; Write-Host ''
    if (-not [Environment]::Is64BitOperatingSystem -or $env:PROCESSOR_ARCHITECTURE -eq 'ARM64' -or $env:PROCESSOR_ARCHITEW6432 -eq 'ARM64') { throw 'only works on 64-bit intel and amd windows for now' }
    if (-not (Test-Path $tar)) { throw 'needs windows 10 from 2018 or newer' }
    if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
    New-Item -ItemType Directory -Force $tmp | Out-Null
    $old = @{ path = $env:Path; flags = $env:RUSTFLAGS; strip = $env:CARGO_PROFILE_RELEASE_STRIP; target = $env:CARGO_TARGET_DIR; clang = $env:LIBCLANG_PATH; rust = $env:RUSTUP_TOOLCHAIN; at = Get-Location }
    $bin = Join-Path $home_ 'bin'; $is = Join-Path $bin '.unmeta-is'; $commit = ''
    try {
        # which one is the newest? it's fine when github doesn't say, then it just builds again
        $local_ = $here -and (Test-Path (Join-Path $here 'desktop\Cargo.toml'))
        if (-not $local_) {
            $h = @{ 'User-Agent' = 'unmeta-install' }; if ($env:GITHUB_TOKEN) { $h.Authorization = "Bearer $env:GITHUB_TOKEN" }
            try { $commit = "$((Invoke-RestMethod -Headers $h 'https://api.github.com/repos/vqol/unmeta/commits/main').sha)" } catch { }
            if ($commit -notmatch '^[0-9a-f]{40}$') { $commit = '' }
        }
        $newest = $commit -and (Test-Path $is) -and (Get-Content $is) -eq $commit -and (Test-Path "$bin\unmeta.exe") -and (Test-Path "$bin\unmeta-app.exe")
        if ($newest) { $there += 'unmeta' }
        else {
            # what it needs
            if (Find-Compiler) { $there += "microsoft's build tools" }
            else {
                Say "getting microsoft's build tools. windows asks if that's ok, say yes. a few GB, so this takes a while"
                $vs = Join-Path $tmp 'vs_BuildTools.exe'
                Get-File 'https://aka.ms/vs/17/release/vs_BuildTools.exe' $vs
                $sig = Get-AuthenticodeSignature $vs
                if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') { throw "the build tools installer isn't signed by microsoft" }
                $p = Start-Process $vs -Verb RunAs -Wait -PassThru -ArgumentList '--quiet --wait --norestart --nocache --add Microsoft.VisualStudio.Component.VC.Tools.x86.x64 --add Microsoft.VisualStudio.Component.Windows11SDK.22621'
                # 3010 = worked, wants a restart some time
                if ($p.ExitCode -notin 0, 3010 -or -not (Find-Compiler)) { throw "microsoft's build tools didn't install (code $($p.ExitCode)). get them from https://visualstudio.microsoft.com/visual-cpp-build-tools and run this again" }
            }
            $env:Path = "$env:USERPROFILE\.cargo\bin;$tools\cmake\bin;$env:Path"
            if ((Get-Command cmake -ErrorAction SilentlyContinue)) { $there += 'cmake' }
            else {
                Get-Tool cmake '3.31.10' 'https://cmake.org/files/v3.31/cmake-3.31.10-windows-x86_64.zip' '13d1a463d7130df5339baedd63d8ae990aaf385062b2f42f372796143ae94086'
            }
            # the emulator's build wants these two. the smallest place that has them ready is python's package site
            if ((Get-Command ninja -ErrorAction SilentlyContinue)) { $there += 'ninja' }
            else {
                Get-Tool ninja '1.13.2' 'https://files.pythonhosted.org/packages/3f/dd/3766b5f4d32e8a9b97d195496b0b01fbbe2e1a41669dab0cd6492a6ce199/ninja-1.13.2-py3-none-win_amd64.whl' '1293f4078278b70d0ee4b6cc8f3a9e030656c9b2f59909970343c4fe76070118'
                $n = Get-ChildItem -Recurse (Join-Path $tools 'ninja') -Filter ninja.exe | Select-Object -First 1
                $env:Path = "$($n.DirectoryName);$env:Path"
            }
            if ($env:LIBCLANG_PATH) { }
            elseif (Test-Path "$env:ProgramFiles\LLVM\bin\libclang.dll") { $env:LIBCLANG_PATH = "$env:ProgramFiles\LLVM\bin"; $there += 'clang' }
            else {
                Get-Tool libclang '18.1.1' 'https://files.pythonhosted.org/packages/0b/2d/3f480b1e1d31eb3d6de5e3ef641954e5c67430d5ac93b7fa7e07589576c7/libclang-18.1.1-py2.py3-none-win_amd64.whl' '4dd2d3b82fab35e2bf9ca717d7b63ac990a3519c7e312f19fa8e86dcc712f7fb'
                $env:LIBCLANG_PATH = Join-Path $tools 'libclang\libclang-18.1.1.data\platlib\clang\native'
            }
            $v = if (Get-Command cargo -ErrorAction SilentlyContinue) { "$(& cargo --version)" -replace '^cargo ', '' } else { '' }
            if (Newer $v '1.90') { $there += 'rust' }
            elseif ($v -and (Get-Command rustup -ErrorAction SilentlyContinue)) {
                # theirs is too old. this one goes next to it, what they use stays how it is
                Say 'getting a newer rust'
                $p = Start-Process rustup -Wait -PassThru -NoNewWindow -ArgumentList 'toolchain install 1.97.0 --profile minimal'
                if ($p.ExitCode) { throw "couldn't get a newer rust" }
                $env:RUSTUP_TOOLCHAIN = '1.97.0'
            }
            else {
                $env:RUSTUP_INIT_SKIP_PATH_CHECK = 'yes'
                Say 'getting rust'
                $r = Join-Path $tmp 'rustup-init.exe'
                Get-File 'https://win.rustup.rs/x86_64' $r
                $p = Start-Process $r -Wait -PassThru -NoNewWindow -ArgumentList '-y -q --profile minimal --default-host x86_64-pc-windows-msvc'
                if ($p.ExitCode) { throw "couldn't install rust" }
            }

            # the code. not next to it? then the newest from github
            if ($there.Count) { Say "here already: $($there -join ', ')" }
            if ($local_) { $src = $here }
            else {
                Say 'getting the newest unmeta'
                Get-File "https://github.com/vqol/unmeta/archive/$(if ($commit) { $commit } else { 'refs/heads/main' }).zip" "$tmp\code.zip"
                & $tar -xf "$tmp\code.zip" -C $tmp
                if ($LASTEXITCODE) { throw "couldn't unpack the code" }
                $src = Join-Path $tmp "unmeta-$(if ($commit) { $commit } else { 'main' })"
                $env:CARGO_TARGET_DIR = Join-Path $home_ 'build' # stays, so an update only builds what changed
            }

            Say 'building, a few minutes the first time'
            Set-Location $src
            $env:RUSTFLAGS = '-C target-feature=+crt-static' # or it wants microsoft's runtime
            $env:CARGO_PROFILE_RELEASE_STRIP = 'symbols'
            # cargo talks on stderr, and powershell 5.1 takes that for a crash
            $ErrorActionPreference = 'Continue'
            & cargo build --release --locked -p unmeta -p unmeta-desktop
            $code = $LASTEXITCODE; $ErrorActionPreference = 'Stop'
            if ($code) { throw "couldn't build it, what went wrong is above this" }

            # putting it where it goes. windows can't replace a program that's open, but it can rename it
            $from = Join-Path $(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }) 'release'
            New-Item -ItemType Directory -Force $bin | Out-Null
            foreach ($f in 'unmeta.exe', 'unmeta-app.exe') {
                $to = Join-Path $bin $f
                Get-ChildItem $bin -Filter "$f.old*" | Remove-Item -Force -ErrorAction SilentlyContinue
                if (Test-Path $to) { Move-Item $to "$to.old$PID" }
                Copy-Item (Join-Path $from $f) $to
                Remove-Item "$to.old$PID" -Force -ErrorAction SilentlyContinue
            }
            $l = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'unmeta.lnk'))
            $l.TargetPath = Join-Path $bin 'unmeta-app.exe'; $l.Save()
            Set-Content $is $commit
        }

        # so plain `unmeta` works. read raw, or every %this% in there gets filled in for good
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
        $was = "$($key.GetValue('Path', '', 'DoNotExpandEnvironmentNames'))"
        if (($was -split ';') -notcontains $bin) {
            $key.SetValue('Path', (@($was.TrimEnd(';'), $bin) -ne '' -join ';'), 'ExpandString')
            # setting any variable the normal way tells windows to look again
            [Environment]::SetEnvironmentVariable('unmeta_tmp', '1', 'User'); [Environment]::SetEnvironmentVariable('unmeta_tmp', $null, 'User')
            $notes += "the command works in new terminals, this one doesn't know it yet"
        }
        $key.Close()

        $again = 'for now. run this again to try again'
        if (Find-Adb) { $there += 'adb' }
        else {
            try { Get-Tool adb '37.0.3' 'https://dl.google.com/android/repository/platform-tools_r37.0.3-win.zip' '89d108360a3bf2924d3bea837239edaccc22fd6ff5befd3787c4348a9fe4f09d' }
            catch { $notes += "no apps from a phone $again ($_)" }
        }

        # the big ones that turn code back into source code. unmeta works without them, so these don't stop anything
        if (-not $small) {
            try {
                if (Find-Java) { $there += 'java' } else {
                $j = @(Invoke-RestMethod 'https://api.adoptium.net/v3/assets/latest/25/hotspot?os=windows&architecture=x64&image_type=jdk')[0].binary.package
                Get-Tool java $j.name $j.link $j.checksum }
                if (Find-Jadx) { $there += 'jadx' } else { $a = Get-Asset 'skylot/jadx' 'v1.5.7' '^jadx-[0-9.]+\.zip$'; Get-Tool jadx 'v1.5.7' $a.url $a.sum }
                if (Find-Ghidra) { $there += 'ghidra' } else { $a = Get-Asset 'NationalSecurityAgency/ghidra' 'Ghidra_12.2_build' '^ghidra_.*_PUBLIC_.*\.zip$'; Get-Tool ghidra 'Ghidra_12.2_build' $a.url $a.sum }
            } catch { $notes += "no source code $again ($_)" }
        }
    } finally {
        Set-Location $old.at
        $env:Path = $old.path; $env:RUSTFLAGS = $old.flags; $env:CARGO_PROFILE_RELEASE_STRIP = $old.strip; $env:CARGO_TARGET_DIR = $old.target; $env:LIBCLANG_PATH = $old.clang; $env:RUSTUP_TOOLCHAIN = $old.rust
        Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
    }
    Write-Host ''; Write-Host '  unmeta is installed' -ForegroundColor Cyan; Write-Host ''
    Write-Host '  app       unmeta, in the start menu'
    Write-Host '  command   unmeta game.apk out'
    if ($there.Count) { Write-Host "  had it    $($there -join ', ')" }
    # adb was here already? then there can be phones it knows
    if ($there -contains 'adb') {
        $k = @(& "$bin\unmeta.exe" adb known | Select-Object -First 10)
        if ($k.Count) { Write-Host "  phones    $($k -join ', ')" }
    }
    foreach ($n in $notes) { Write-Host "  $n" -ForegroundColor DarkGray }
    Write-Host ''
}

try { Install-Unmeta $Small.IsPresent $PSScriptRoot }
catch {
    Write-Host ''; Write-Host "  x $_" -ForegroundColor Red; Write-Host ''
    if ($PSCommandPath) { exit 1 }
}
