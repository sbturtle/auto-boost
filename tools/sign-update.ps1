#requires -Version 7
<#
새 버전 안내(update.txt)를 만들고 서명한다. 프로그램은 이 서명이 맞을 때만 새 버전을 받는다(src/signature.rs).
비밀 열쇠는 GitHub 에 두지 않으므로, 열쇠가 있는 PC 에서만 쓸 수 있다.

  pwsh tools/sign-update.ps1 -Version 1.4.0 -Exe AutoBoost.exe -Out update.txt
  pwsh tools/sign-update.ps1 -Version 1.4.0 -Exe AutoBoost.exe -Out update.txt -Spare D:\spare.pem

-Spare 는 평소 열쇠를 잃어버렸을 때 쓰는 예비 열쇠 파일이다. 암호는 물어보거나, -PasswordFile 로 준 파일에서 읽는다.
#>
param(
  [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
  [Parameter(Mandatory)][string]$Exe,
  [Parameter(Mandatory)][string]$Out,
  [string]$Key = 'AutoBoost update 1',
  [string]$Spare,
  [string]$PasswordFile
)
$ErrorActionPreference = 'Stop'

if ($Spare) {
  $password = $PasswordFile ? [IO.File]::ReadAllText($PasswordFile).TrimEnd("`r", "`n") : (Read-Host '예비 열쇠의 암호' -MaskInput)
  $signer = [Security.Cryptography.ECDsa]::Create()
  $signer.ImportFromEncryptedPem((Get-Content -Raw $Spare), $password)
} else {
  $signer = [Security.Cryptography.ECDsaCng]::new([Security.Cryptography.CngKey]::Open($Key))
}

$sha256 = (Get-FileHash -Algorithm SHA256 $Exe).Hash.ToLower()
# src/signature.rs 의 message 와 글자 하나까지 같아야 한다
$message = [Text.Encoding]::UTF8.GetBytes("AutoBoost update`nversion=$Version`nsha256=$sha256`n")
$signature = [Convert]::ToHexString($signer.SignData($message, [Security.Cryptography.HashAlgorithmName]::SHA256)).ToLower()
$signer.Dispose()

[IO.File]::WriteAllText($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out),
  "version=$Version`nsha256=$sha256`nsignature=$signature`n")
