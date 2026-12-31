param([switch]$Json)
$ErrorActionPreference = 'Stop'
function State($v) { if ($null -eq $v) { 'unknown' } elseif ([bool]$v) { 'yes' } else { 'no' } }
function Read-Cim($className) { try { Get-CimInstance -ClassName $className -ErrorAction Stop } catch { $null } }
function Read-Feature($name) {
    try { [string](Get-WindowsOptionalFeature -Online -FeatureName $name -ErrorAction Stop).State }
    catch { 'unknown (elevation required or unsupported Windows SKU)' }
}
function Parse-WslConfig($path) {
    $result = @{ processors = $null; memory = $null; swap = $null }
    if (-not (Test-Path -LiteralPath $path)) { return $result }
    $section = ''
    foreach ($line in Get-Content -LiteralPath $path -Encoding utf8) {
        $t = $line.Trim()
        if ($t -match '^\[(.+)\]$') { $section = $Matches[1].ToLowerInvariant(); continue }
        if ($section -eq 'wsl2' -and $t -match '^(processors|memory|swap)\s*=\s*(.+?)\s*$') { $result[$Matches[1].ToLowerInvariant()] = $Matches[2] }
    }
    return $result
}
$cpu = Read-Cim 'Win32_Processor' | Select-Object -First 1
$computer = Read-Cim 'Win32_ComputerSystem'
$os = Read-Cim 'Win32_OperatingSystem'
$physicalMb = if ($computer) { [math]::Round([double]$computer.TotalPhysicalMemory / 1MB) } else { $null }
$freeMb = if ($os) { [math]::Round([double]$os.FreePhysicalMemory / 1024) } else { $null }
$userProfile = [Environment]::GetFolderPath('UserProfile')
$configPath = Join-Path $userProfile '.wslconfig'
$wslConfig = Parse-WslConfig $configPath
$wslCommand = Get-Command wsl.exe -ErrorAction SilentlyContinue
$wslList = ''
if ($wslCommand) { try { $wslList = ((& wsl.exe --list --verbose 2>$null | Out-String) -replace "`0",'') } catch {} }
$wsl2 = $wslList -match '(?m)^\s*\*?\s*\S.+\s+2\s*$'
$hypervisor = if ($computer) { [bool]$computer.HypervisorPresent } else { $null }
$firmware = if ($cpu) { [bool]$cpu.VirtualizationFirmwareEnabled } else { $null }
$vmx = if ($cpu) { [bool]$cpu.VMMonitorModeExtensions } else { $null }
$slat = if ($cpu) { [bool]$cpu.SecondLevelAddressTranslationExtensions } else { $null }
$extensions = if ($vmx -eq $true -and $slat -eq $true) { 'available' } elseif ($hypervisor -and ($vmx -eq $false -or $slat -eq $false)) { 'not exposed to this Windows environment (nested virtualization may be unavailable)' } elseif ($vmx -eq $false -or $slat -eq $false) { 'reported unavailable' } else { 'unknown' }
$edition = try { [string](Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' -ErrorAction Stop).EditionID } catch { 'unknown' }
$sandboxExe = Test-Path (Join-Path $env:WINDIR 'System32\WindowsSandbox.exe')
$sandboxSupported = if ($edition -eq 'unknown') { $null } else { $edition -notin @('Core','CoreSingleLanguage','CoreCountrySpecific') }
$sandboxFeature = if ($sandboxExe) { 'installed' } elseif ($sandboxSupported -eq $false) { 'unsupported-edition' } else { Read-Feature 'Containers-DisposableClientVM' }
$recommendations = [System.Collections.Generic.List[string]]::new()
if ($firmware -eq $false) { $recommendations.Add('Enable AMD SVM/AMD-V or Intel VT-x in UEFI/BIOS, save, and restart Windows. Menu names depend on the PC vendor.') }
if ($firmware -eq $null) { $recommendations.Add('CPU firmware virtualization status could not be read. Check Task Manager > Performance > CPU > Virtualization or the PC vendor UEFI/BIOS.') }
if ($sandboxSupported -eq $false) { $recommendations.Add('Windows Sandbox is not supported on this Windows edition. WSL 2 can provide a Linux development environment. Check nested KVM inside WSL before relying on VM execution.') }
elseif (-not $sandboxExe -and $sandboxSupported -eq $true -and $sandboxFeature -like 'Disabled*') { $recommendations.Add('Windows Sandbox is supported by this edition but disabled. An administrator can enable the Windows Sandbox optional feature and restart Windows.') }
elseif (-not $sandboxExe -and $sandboxSupported -eq $true) { $recommendations.Add('Windows Sandbox may be supported by this edition, but its installed state could not be confirmed without an elevated optional-feature query.') }
if ($extensions -like 'not exposed*') { $recommendations.Add('If Windows is a VM, ask the parent Hyper-V administrator to power it off and run: Set-VMProcessor -VMName <VMName> -ExposeVirtualizationExtensions $true, then start it again. This command belongs on the parent host.') }
if ($wslCommand -and -not $wsl2) { $recommendations.Add('WSL is installed but no WSL 2 distro was detected. Check wsl --list --verbose; convert a chosen distro with wsl --set-version <DistroName> 2 after confirming prerequisites.') }
if ($physicalMb -and $physicalMb -lt 8192) { $recommendations.Add('Physical memory is below 8192 MB. Keep VM memory conservative and close memory-heavy apps before running multiple sessions.') }
if ($wslConfig.processors -or $wslConfig.memory) { $recommendations.Add('WSL CPU/memory values below are configured limits, not measured live allocations. Changes require WSL to stop and restart; this diagnostic never applies them.') }
if ($recommendations.Count -eq 0) { $recommendations.Add('Firmware virtualization and the Windows hypervisor are available. WSL 2 can be used; nested VM support is only confirmed if VM-monitor and SLAT extensions are exposed.') }
$report = [ordered]@{
    schema = 'open-sandbox.virtualization-diagnostic'; platform = 'windows'; observedAtUtc = [DateTime]::UtcNow.ToString('o')
    host = [ordered]@{ os = 'Windows'; cpu = if ($cpu) { $cpu.Name.Trim() } else { $null }; logicalProcessors = if ($cpu) { $cpu.NumberOfLogicalProcessors } else { $null }; physicalMemoryMB = $physicalMb; availableMemoryMB = $freeMb }
    virtualization = [ordered]@{ firmwareEnabled = (State $firmware); vmMonitorExtensions = (State $vmx); secondLevelAddressTranslation = (State $slat); hypervisorPresent = (State $hypervisor); nestedVirtualizationAssessment = $extensions }
    wsl = [ordered]@{ installed = [bool]$wslCommand; wsl2DistroDetected = [bool]$wsl2; configuredProcessors = $wslConfig.processors; configuredMemory = $wslConfig.memory; configuredSwap = $wslConfig.swap; configPath = $configPath; configFilePresent = (Test-Path -LiteralPath $configPath) }
    windowsFeatures = [ordered]@{ VirtualMachinePlatform = (Read-Feature 'VirtualMachinePlatform'); MicrosoftWindowsSubsystemForLinux = (Read-Feature 'Microsoft-Windows-Subsystem-Linux'); HyperV = (Read-Feature 'Microsoft-Hyper-V-All') }
    windowsSandbox = [ordered]@{ edition = $edition; supportedByEdition = $sandboxSupported; executablePresent = $sandboxExe; featureState = $sandboxFeature }
    recommendations = @($recommendations); changesMade = $false
}
if ($Json) { $report | ConvertTo-Json -Depth 6 } else {
    Write-Output 'open-sandbox virtualization diagnostic (read-only)'
    Write-Output ("CPU: {0}; logical processors: {1}; RAM: {2} MB total, {3} MB available" -f $report.host.cpu,$report.host.logicalProcessors,$report.host.physicalMemoryMB,$report.host.availableMemoryMB)
    Write-Output ("Firmware virtualization: {0}; VM monitor: {1}; SLAT: {2}; hypervisor: {3}" -f $report.virtualization.firmwareEnabled,$report.virtualization.vmMonitorExtensions,$report.virtualization.secondLevelAddressTranslation,$report.virtualization.hypervisorPresent)
    Write-Output ("Nested virtualization: {0}" -f $report.virtualization.nestedVirtualizationAssessment)
    Write-Output ("WSL installed: {0}; WSL 2 distro: {1}; configured processors: {2}; memory: {3}; swap: {4}" -f $report.wsl.installed,$report.wsl.wsl2DistroDetected,$report.wsl.configuredProcessors,$report.wsl.configuredMemory,$report.wsl.configuredSwap)
    Write-Output ("Windows Sandbox: {0} (edition {1})" -f $report.windowsSandbox.featureState,$report.windowsSandbox.edition)
    Write-Output 'Windows optional features:'
    $report.windowsFeatures.GetEnumerator() | ForEach-Object { Write-Output ("  {0}: {1}" -f $_.Key,$_.Value) }
    Write-Output 'Guidance:'
    $report.recommendations | ForEach-Object { Write-Output ("  - {0}" -f $_) }
    Write-Output 'No settings were changed.'
}