#requires -Version 7.1
<#
새 버전 안내(update.txt)를 만들고 서명한다. 프로그램은 이 서명이 맞을 때만 새 버전을 받는다(src/signature.rs).
비밀 열쇠는 GitHub 에 두지 않으므로, 열쇠가 있는 PC 에서만 쓸 수 있다.

  pwsh tools/sign-update.ps1 -Version 1.4.0 -Exe AutoBoost.exe -Sha256 <빌드 기록의 값> -Out update.txt
  pwsh tools/sign-update.ps1 -Version 1.4.0 -Exe AutoBoost.exe -Sha256 <빌드 기록의 값> -Out update.txt -Spare D:\spare.pem

-Sha256 은 태그 빌드 기록의 「릴리스 파일 모으기」에 나온 AutoBoost.exe 의 값이다. 초안에 올라온 파일은 GitHub 계정을
빼앗은 사람이 바꿔 둘 수 있으므로, 끝난 뒤에는 고칠 수 없는 빌드 기록과 맞는 파일에만 서명한다.
태그한 커밋이 검토한 그 커밋인지도 먼저 확인한다.
-Spare 는 평소 열쇠를 잃어버렸을 때 쓰는 예비 열쇠 파일이다. 암호는 물어보거나, -PasswordFile 로 준 파일에서 읽는다.
#>
param(
  [Parameter(Mandatory)][ValidatePattern('^(0|[1-9]\d{0,8})(\.(0|[1-9]\d{0,8})){2}\z')][string]$Version,
  [Parameter(Mandatory)][string]$Exe,
  [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$Sha256,
  [Parameter(Mandatory)][string]$Out,
  [string]$Key = 'AutoBoost update 1',
  [string]$Spare,
  [string]$PasswordFile
)
$ErrorActionPreference = 'Stop'

$actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $Exe).Hash
if ($actual -ne $Sha256) { throw "빌드 기록과 다른 파일이라 서명하지 않습니다: $actual" }

if ($Spare) {
  $password = $PasswordFile ? [IO.File]::ReadAllText($PasswordFile).TrimEnd("`r", "`n") : (Read-Host '예비 열쇠의 암호' -MaskInput)
  $signer = [Security.Cryptography.ECDsa]::Create()
  $signer.ImportFromEncryptedPem((Get-Content -Raw -LiteralPath $Spare), $password)
} else {
  $signer = [Security.Cryptography.ECDsaCng]::new([Security.Cryptography.CngKey]::Open($Key))
}

$hash = $actual.ToLower()
# src/signature.rs 의 message 와 글자 하나까지 같아야 한다
$message = [Text.Encoding]::UTF8.GetBytes("AutoBoost update`nversion=$Version`nsha256=$hash`n")
$signature = [Convert]::ToHexString($signer.SignData($message, [Security.Cryptography.HashAlgorithmName]::SHA256)).ToLower()
$signer.Dispose()

[IO.File]::WriteAllText($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out),
  "version=$Version`nsha256=$hash`nsignature=$signature`n")
