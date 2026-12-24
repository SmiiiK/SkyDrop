//! Pare-feu de Windows. L'installateur relance SkyDrop en administrateur avec
//! l'un de ces mots : Windows demande alors de confirmer pour SkyDrop lui-même.
use windows::Win32::Foundation::VARIANT_TRUE;
use windows::Win32::NetworkManagement::WindowsFirewall::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoInitialize, IDispatch};
use windows::Win32::System::Ole::IEnumVARIANT;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, Interface, Result};

/// Fait ce que l'installateur demande et rend le code de sortie. Rien sinon.
pub fn asked() -> Option<i32> {
    let allow = match std::env::args().nth(1)?.as_str() {
        "--allow-network" => true,
        "--forget-network" => false,
        _ => return None,
    };
    Some(if set(allow).is_ok() { 0 } else { 1 })
}

fn set(allow: bool) -> Result<()> {
    let exe = std::env::current_exe()?;
    let path = exe.to_string_lossy();
    // SAFETY: des objets de Windows, créés et utilisés dans ce seul fil.
    unsafe {
        let _ = CoInitialize(None);
        let policy: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?;
        let rules = policy.Rules()?;
        // Un ancien refus d'abord : un blocage l'emporte sur une autorisation.
        for rule in ours(&rules, &path)? {
            // On n'efface que par le nom, et d'autres règles peuvent porter le même.
            let name = BSTR::from(format!("SkyDrop {}", std::process::id()));
            rule.SetName(&name)?;
            rules.Remove(&name)?;
        }
        if !allow {
            return Ok(());
        }
        let rule: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
        // Le même nom que dans windows.nsh. Un PC peut avoir plusieurs comptes.
        let folder = exe.parent().unwrap_or(&exe).to_string_lossy();
        rule.SetName(&BSTR::from(format!("SkyDrop - {folder}")))?;
        rule.SetApplicationName(&BSTR::from(&*path))?;
        rule.SetDirection(NET_FW_RULE_DIR_IN)?;
        // Windows 11 classe d'office un nouveau Wi-Fi en « public » : tous les
        // profils, mais seulement les appareils du même réseau.
        rule.SetProfiles(NET_FW_PROFILE2_ALL.0)?;
        rule.SetRemoteAddresses(&BSTR::from("LocalSubnet"))?;
        rule.SetAction(NET_FW_ACTION_ALLOW)?;
        rule.SetEnabled(VARIANT_TRUE)?;
        rules.Add(&rule)
    }
}

/// Les règles d'entrée qui visent ce programme.
unsafe fn ours(rules: &INetFwRules, path: &str) -> Result<Vec<INetFwRule>> {
    let mut found = Vec::new();
    unsafe {
        let all: IEnumVARIANT = rules._NewEnum()?.cast()?;
        loop {
            let (mut next, mut got) = ([VARIANT::default()], 0);
            if all.Next(&mut next, &mut got).is_err() || got == 0 {
                return Ok(found);
            }
            let Ok(rule) = IDispatch::try_from(&next[0]).and_then(|d| d.cast::<INetFwRule>()) else { continue };
            let same = rule.ApplicationName().is_ok_and(|p| p.to_string().to_lowercase() == path.to_lowercase());
            if same && rule.Direction() == Ok(NET_FW_RULE_DIR_IN) {
                found.push(rule);
            }
        }
    }
}
