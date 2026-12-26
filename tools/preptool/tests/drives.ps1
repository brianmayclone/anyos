# drives.ps1 TESTS.exe: writes virtual drives that are divided in the ways
# that sticks are. Needs administrator rights. Touches only its own files.
param([string]$tests)
$scripts = [ordered]@{
  "one volume" = "create partition primary", "format fs=fat32 quick", "assign"
  "without a letter" = "create partition primary", "format fs=fat32 quick", "assign", "remove"
  "two volumes, one without a letter" = "create partition primary size=100", "format fs=fat32 quick", "assign", "create partition primary", "format fs=ntfs quick", "assign", "remove"
  "start stick with GPT" = "convert gpt", "create partition efi size=100", "format fs=fat32 quick", "create partition primary", "format fs=exfat quick", "assign"
  "empty" = @()
}
$bad = 0
foreach ($name in $scripts.Keys) {
  $vhd = "$env:RUNNER_TEMP\drive-$([guid]::NewGuid()).vhdx"
  @("create vdisk file=$vhd maximum=300", "attach vdisk") + $scripts[$name] | Set-Content "$env:RUNNER_TEMP\d.txt"
  $out = diskpart /s "$env:RUNNER_TEMP\d.txt"
  if ($LASTEXITCODE) { $out; exit 1 }
  Start-Sleep 2
  $n = (Get-DiskImage $vhd).Number
  Get-Partition -DiskNumber $n -ErrorAction SilentlyContinue | Format-Table PartitionNumber, DriveLetter, Size, Type | Out-String | Write-Host
  $env:ANYOS_PREP_TEST_DRIVE = "$n,$((Get-Disk $n).Size)"
  & $tests writes_a_virtual_drive --nocapture 2>&1 | Out-String | Write-Host
  if ($LASTEXITCODE) { $bad++; Write-Host "FAILED: $name" } else { Write-Host "WRITTEN: $name" }
  Dismount-DiskImage $vhd | Out-Null
  Remove-Item $vhd
}
exit $bad
