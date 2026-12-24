# Essaie l'installateur Windows : autorisation du pare-feu, mise à jour, désinstallation.
$ErrorActionPreference = 'Stop'
$setup = (Get-Item target/release/bundle/nsis/*.exe).FullName
$dir = "$env:LOCALAPPDATA\SkyDrop"; $exe = "$dir\skydrop.exe"; $name = "SkyDrop - $dir"
New-Item -ItemType Directory -Force screens | Out-Null
$script:bad = 0
function Check($ok, $what) { if ($ok) { "ok : $what" } else { $script:bad++; "ÉCHEC : $what" } }
function Rule { @(Get-NetFirewallRule -DisplayName $name -ErrorAction SilentlyContinue) }
function For-Exe { @(Get-NetFirewallApplicationFilter -Program $exe -ErrorAction SilentlyContinue | Get-NetFirewallRule) }
function Until($test, $seconds = 40) { for ($i = 0; $i -lt $seconds * 4; $i++) { if (& $test) { return $true }; Start-Sleep -Milliseconds 250 }; $false }
function Install { $p = Start-Process $setup '/S' -PassThru; Check ($p.WaitForExit(90000)) 'installation terminée'; Check (Test-Path $exe) 'SkyDrop est installé' }
function Remove-App { Start-Process "$dir\uninstall.exe" '/S' -Wait; Check (Until { -not (Test-Path $exe) }) 'SkyDrop est retiré' }

'--- Un ancien refus, puis une installation'
# Annuler le message de Windows crée deux blocages du même nom. Une autre app
# peut porter ce nom aussi : on n'y touche pas.
foreach ($p in 'TCP', 'UDP') { New-NetFirewallRule -DisplayName skydrop -Direction Inbound -Action Block -Protocol $p -Program $exe | Out-Null }
$other = New-NetFirewallRule -DisplayName skydrop -Direction Inbound -Action Block -Program C:\autre\skydrop.exe
Install
Check (@(Get-NetFirewallRule -DisplayName skydrop).Name -eq $other.Name) "la règle d'une autre app est intacte"
$other | Remove-NetFirewallRule
Check ((Get-Item $exe).VersionInfo.FileDescription -eq 'SkyDrop') 'le programme se présente comme SkyDrop'
$r = Rule; Check ($r.Count -eq 1) 'une autorisation'
Check ((For-Exe).Count -eq 1) "l'ancien refus est effacé"
Check ("$($r[0].Action) $($r[0].Direction) $($r[0].Profile) $($r[0].Enabled)" -eq 'Allow Inbound Any True') 'entrée autorisée, tous les profils'
Check (($r[0] | Get-NetFirewallAddressFilter).RemoteAddress -eq 'LocalSubnet') 'réseau local seulement'
Check (($r[0] | Get-NetFirewallApplicationFilter).Program -eq $exe) 'pour SkyDrop seulement'

'--- Mise à jour'
$id = $r[0].Name; Install
Check ((Rule).Count -eq 1 -and (Rule)[0].Name -eq $id) "l'autorisation n'a pas été refaite"
Start-Process "$dir\uninstall.exe" "/S _?=$dir" -Wait
Check ((Rule).Count -eq 1) "retiré par une mise à jour, l'autorisation reste"
Install

'--- Désinstallation'
Remove-App
Check (Until { (Rule).Count -eq 0 }) "l'autorisation est retirée"

'--- Compte sans droits administrateur'
$word = [guid]::NewGuid().ToString() + 'aA1!'
New-LocalUser essai -Password (ConvertTo-SecureString $word -AsPlainText -Force) | Out-Null
Add-LocalGroupMember -SID S-1-5-32-545 -Member essai -ErrorAction SilentlyContinue
$cred = [pscredential]::new('essai', (ConvertTo-SecureString $word -AsPlainText -Force))
New-Item -ItemType Directory -Force C:\essai | Out-Null; Copy-Item $setup C:\essai\setup.exe
$p = Start-Process C:\essai\setup.exe '/S' -Credential $cred -LoadUserProfile -UseNewEnvironment -WorkingDirectory C:\essai -PassThru
Check ($p.WaitForExit(90000)) 'installation terminée sans rien demander'
$found = Get-ChildItem C:\Users\essai*\AppData\Local\SkyDrop\skydrop.exe -Force -ErrorAction SilentlyContinue
"code de sortie $($p.ExitCode), trouvé : $found"
Check ($found) 'installé quand même'

'--- À la main, en acceptant puis en refusant'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
function Shot($n) { $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $i = [System.Drawing.Bitmap]::new($b.Width, $b.Height); [System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0, 0, 0, 0, $i.Size); $i.Save("$PWD\screens\$n.png") }
$shell = New-Object -ComObject WScript.Shell
foreach ($answer in 'ok', 'annuler') {
  $p = Start-Process $setup -PassThru; Start-Sleep 3
  # Entrée passe chaque page, jusqu'à la question du pare-feu.
  for ($i = 0; $i -lt 8 -and -not (Test-Path $exe); $i++) { $shell.AppActivate($p.Id) | Out-Null; $shell.SendKeys('{ENTER}'); Start-Sleep 2 }
  Start-Sleep 4; Shot "$answer-question"
  Check ((Rule).Count -eq 0) "rien n'est autorisé avant la réponse"
  $shell.AppActivate($p.Id) | Out-Null
  if ($answer -eq 'ok') {
    $shell.SendKeys('{ENTER}'); Check (Until { (Rule).Count -eq 1 }) 'autorisé après OK'
  } else {
    $shell.SendKeys('{ESC}'); Start-Sleep 5; Check ((For-Exe).Count -eq 0) 'rien après Annuler, ni autorisé ni bloqué'
    Check (Test-Path $exe) 'installé quand même'
  }
  Start-Sleep 2; Shot "$answer-fin"
  Stop-Process -Id $p.Id -Force; Start-Sleep 1; Remove-App; Check (Until { (Rule).Count -eq 0 }) 'retiré'
}
if ($script:bad) { throw "$script:bad échec(s)" }
'TOUT EST BON'
